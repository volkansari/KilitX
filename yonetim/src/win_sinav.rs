//! Okul Bilgileri → Sınav Saatleri: sınavları planlama (tarih ve saat ya da haftalık tekrar, sınıf ve
//! bilgisayar seçimi) ve elle yönetme (başlat, durdur, devam ettir, bitir).
//!
//! Değişiklikler hemen kaydedilir ve bilgisayarlara gönderilir; telefonlar en geç birkaç saniye içinde görür.

use std::collections::BTreeSet;

use chrono::{Duration, Local, NaiveDate, NaiveDateTime};
use eframe::egui::{self, Color32, RichText};
use egui_extras::DatePickerButton;
use kilitx_common::sinav::{remaining_text, Exam, Phase};
use kilitx_common::tr;
use kilitx_common::util::{hm, GUNLER};

use crate::state::{lock, SharedRef};
use crate::widgets::{groups_text, section, target_checkboxes, time_edit};

/// Düzenlenen sınav.
struct Form {
    /// Var olan sınavın kimliği (yeni sınavda yeni kimlik)
    id: u64,
    title: String,
    repeat: bool,
    date: NaiveDate,
    days: [bool; 7],
    has_until: bool,
    until: NaiveDate,
    start_min: u32,
    end_min: u32,
    groups: BTreeSet<String>,
    /// Var olan sınavın elle yönetilen oturumu korunur.
    run: Option<kilitx_common::sinav::ExamRun>,
}

impl Form {
    fn new(id: u64) -> Form {
        let now = Local::now().naive_local();
        let start = ((now.time() - chrono::NaiveTime::MIN).num_minutes() as u32 / 5 * 5 + 10).min(22 * 60);
        Form {
            id,
            title: String::new(),
            repeat: false,
            date: now.date(),
            days: [false; 7],
            has_until: false,
            until: now.date() + Duration::days(90),
            start_min: start,
            end_min: start + 40,
            groups: BTreeSet::new(),
            run: None,
        }
    }

    fn from(e: &Exam) -> Form {
        let today = Local::now().date_naive();
        let mut days = [false; 7];
        for d in &e.days {
            if (1..=7).contains(d) {
                days[*d as usize - 1] = true;
            }
        }
        Form {
            id: e.id,
            title: e.title.clone(),
            repeat: e.repeats(),
            date: e.date.unwrap_or(today),
            days,
            has_until: e.until.is_some(),
            until: e.until.unwrap_or(today + Duration::days(90)),
            start_min: e.start_min,
            end_min: e.end_min,
            groups: e.groups.iter().cloned().collect(),
            run: e.run.clone(),
        }
    }

    fn exam(&self) -> Exam {
        let mut e = Exam {
            id: self.id,
            title: self.title.clone(),
            groups: self.groups.iter().cloned().collect(),
            date: Some(self.date),
            days: if self.repeat { (1..=7u8).filter(|d| self.days[*d as usize - 1]).collect() } else { Vec::new() },
            until: (self.repeat && self.has_until).then_some(self.until),
            start_min: self.start_min,
            end_min: self.end_min,
            run: self.run.clone(),
        };
        e.normalize();
        e
    }
}

#[derive(Default)]
pub struct ExamsTab {
    form: Option<Form>,
    msg: Option<(bool, String)>,
}

/// Sınavın planı: "05.01.2027 · 10:00 – 10:40" ya da "Her Salı, Çarşamba · 10:00 – 10:40 · 05.01.2027 – 30.06.2027".
pub fn plan_text(e: &Exam) -> String {
    let hours = format!("{} – {}", hm(e.start_min), hm(e.end_min));
    let date = |d: NaiveDate| d.format("%d.%m.%Y").to_string();
    if !e.repeats() {
        return format!("{} · {hours}", e.date.map(date).unwrap_or_default());
    }
    let days: Vec<&str> = e.days.iter().filter_map(|d| GUNLER.get(*d as usize - 1)).map(|g| kilitx_common::i18n::t(g)).collect();
    let mut s = format!("{} · {hours}", tr!("Her {gunler}", gunler = days.join(", ")));
    match (e.date, e.until) {
        (Some(a), Some(b)) => s += &format!(" · {} – {}", date(a), date(b)),
        (Some(a), None) => s += &format!(" · {}", tr!("{tarih} tarihinden itibaren", tarih = date(a))),
        (None, Some(b)) => s += &format!(" · {}", tr!("{tarih} tarihine kadar", tarih = date(b))),
        (None, None) => {}
    }
    s
}

/// Sınavın şu anki durumu (metin, renk).
pub fn status_text(e: &Exam, now: NaiveDateTime) -> (String, Color32) {
    let today = now.date();
    match (e.phase(now), e.active(now)) {
        (Phase::Running, Some(a)) => (tr!("▶ Sürüyor · kalan {sure}", sure = remaining_text(a.remaining)), Color32::from_rgb(30, 130, 60)),
        (Phase::Paused, Some(a)) => (tr!("⏸ Durduruldu · kalan {sure}", sure = remaining_text(a.remaining)), Color32::from_rgb(200, 120, 0)),
        (Phase::Finished, _) => (tr!("✔ Bugünkü sınav bitti").into(), Color32::GRAY),
        _ => match e.next_date(today) {
            Some(d) if d == today => (tr!("Bugün {saat}", saat = hm(e.start_min)), Color32::from_rgb(40, 90, 170)),
            Some(d) => (tr!("Sonraki: {tarih}", tarih = d.format("%d.%m.%Y").to_string()), Color32::GRAY),
            None if e.is_over(today) => (tr!("Geçti").into(), Color32::GRAY),
            None => (tr!("Planlanmış gün yok").into(), Color32::GRAY),
        },
    }
}

enum Action {
    Start(u64),
    Pause(u64),
    Resume(u64),
    Finish(u64),
    Edit(u64),
    Delete(u64),
}

impl ExamsTab {
    pub fn show(&mut self, ui: &mut egui::Ui, sh: &SharedRef) {
        if self.form.is_some() {
            self.form_ui(ui, sh);
            return;
        }
        ui.weak(tr!(
            "Sınav süresince o günün ders saatleri yerine sınav saatleri geçerlidir. Bilgisayarlar kilitlenir ve kilit ekranının ortasında büyük harflerle \"Sınav Saati\" yazar; resim, video ve duyurular gösterilmez."
        ));
        ui.add_space(6.0);
        let now = Local::now().naive_local();
        let mut exams = lock(sh).data.exams.clone();
        exams.sort_by_key(|e| (e.is_over(now.date()), e.next_date(now.date()), e.start_min));
        let mut action = None;
        if exams.is_empty() {
            ui.label(tr!("Henüz sınav yok."));
        }
        egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
            for e in &exams {
                egui::Frame::group(ui.style()).inner_margin(8.0).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(&e.title).strong().size(15.0));
                        let (st, color) = status_text(e, now);
                        ui.colored_label(color, st);
                    });
                    ui.label(plan_text(e));
                    ui.weak(groups_text(&e.groups));
                    ui.horizontal_wrapped(|ui| {
                        match e.phase(now) {
                            Phase::Running => {
                                if ui.button(tr!("⏸ Durdur")).clicked() {
                                    action = Some(Action::Pause(e.id));
                                }
                                if ui.button(tr!("⏹ Bitir")).clicked() {
                                    action = Some(Action::Finish(e.id));
                                }
                            }
                            Phase::Paused => {
                                if ui.button(tr!("⏵ Devam ettir")).clicked() {
                                    action = Some(Action::Resume(e.id));
                                }
                                if ui.button(tr!("⏹ Bitir")).clicked() {
                                    action = Some(Action::Finish(e.id));
                                }
                            }
                            Phase::Waiting | Phase::Finished => {
                                if ui.button(tr!("▶ Şimdi başlat")).on_hover_text(tr!("Planlanan saat içindeyse planlanan bitişte, değilse sınav süresi sonunda biter")).clicked() {
                                    action = Some(Action::Start(e.id));
                                }
                            }
                        }
                        ui.separator();
                        if ui.button(tr!("✏ Düzenle")).clicked() {
                            action = Some(Action::Edit(e.id));
                        }
                        if ui.button(tr!("🗑 Sil")).clicked() {
                            action = Some(Action::Delete(e.id));
                        }
                    });
                });
                ui.add_space(4.0);
            }
        });
        if ui.button(tr!("➕ Sınav Ekle")).clicked() {
            let id = lock(sh).next_id();
            self.form = Some(Form::new(id));
            self.msg = None;
        }
        if let Some(a) = action {
            self.apply(sh, a);
        }
        crate::widgets::status_line(ui, &self.msg);
        ui.ctx().request_repaint_after(std::time::Duration::from_secs(1));
    }

    fn apply(&mut self, sh: &SharedRef, a: Action) {
        let now = now_secs();
        let mut s = lock(sh);
        let (id, what): (u64, fn(&mut Exam, NaiveDateTime)) = match a {
            Action::Edit(id) => {
                if let Some(e) = s.data.exams.iter().find(|e| e.id == id) {
                    self.form = Some(Form::from(e));
                    self.msg = None;
                }
                return;
            }
            Action::Delete(id) => {
                let title = s.data.exams.iter().find(|e| e.id == id).map(|e| e.title.clone()).unwrap_or_default();
                s.data.exams.retain(|e| e.id != id);
                s.save();
                s.push_bundles();
                s.log(tr!("Sınav silindi: {sinav}", sinav = title));
                self.msg = Some((true, tr!("Sınav silindi.").into()));
                return;
            }
            Action::Start(id) => (id, Exam::start),
            Action::Pause(id) => (id, Exam::pause),
            Action::Resume(id) => (id, Exam::resume),
            Action::Finish(id) => (id, Exam::finish),
        };
        let Some(e) = s.data.exams.iter_mut().find(|e| e.id == id) else { return };
        what(e, now);
        let line = match e.phase(now) {
            Phase::Running => tr!("Sınav başladı: {sinav}", sinav = e.title),
            Phase::Paused => tr!("Sınav durduruldu: {sinav}", sinav = e.title),
            _ => tr!("Sınav bitirildi: {sinav}", sinav = e.title),
        };
        s.save();
        s.push_bundles();
        s.log(line.clone());
        self.msg = Some((true, line));
    }

    fn form_ui(&mut self, ui: &mut egui::Ui, sh: &SharedRef) {
        let (groups, computers) = {
            let s = lock(sh);
            let pcs: Vec<(String, String, String)> = s.clients.values().map(|c| (c.id.clone(), c.hostname.clone(), c.group.clone())).collect();
            (s.all_groups(), pcs)
        };
        let Some(f) = &mut self.form else { return };
        let mut save = None;
        let mut cancel = false;
        egui::ScrollArea::vertical().max_height(440.0).show(ui, |ui| {
            egui::Grid::new("exam_form").num_columns(2).spacing([10.0, 8.0]).show(ui, |ui| {
                ui.label(tr!("Sınav adı:"));
                ui.add(egui::TextEdit::singleline(&mut f.title).hint_text(tr!("ör. 10. sınıflar matematik sınavı")).desired_width(380.0));
                ui.end_row();
                ui.label(tr!("Tekrar:"));
                ui.horizontal(|ui| {
                    ui.radio_value(&mut f.repeat, false, tr!("Tek seferlik"));
                    ui.radio_value(&mut f.repeat, true, tr!("Her hafta"));
                });
                ui.end_row();
                ui.label(if f.repeat { tr!("İlk gün:") } else { tr!("Tarih:") });
                ui.add(DatePickerButton::new(&mut f.date).id_salt("exam_date"));
                ui.end_row();
                if f.repeat {
                    ui.label(tr!("Günler:"));
                    ui.horizontal_wrapped(|ui| {
                        for (i, g) in GUNLER.iter().enumerate() {
                            ui.checkbox(&mut f.days[i], kilitx_common::i18n::t(g));
                        }
                    });
                    ui.end_row();
                    ui.label(tr!("Son gün:"));
                    ui.horizontal(|ui| {
                        ui.checkbox(&mut f.has_until, "");
                        if f.has_until {
                            ui.add(DatePickerButton::new(&mut f.until).id_salt("exam_until"));
                        } else {
                            ui.weak(tr!("süresiz"));
                        }
                    });
                    ui.end_row();
                }
                ui.label(tr!("Saat:"));
                ui.horizontal(|ui| {
                    time_edit(ui, &mut f.start_min);
                    ui.label("–");
                    time_edit(ui, &mut f.end_min);
                    if f.end_min > f.start_min {
                        ui.weak(tr!("{n} dk", n = f.end_min - f.start_min));
                    } else {
                        ui.colored_label(Color32::RED, tr!("Hatalı"));
                    }
                });
                ui.end_row();
            });
            ui.add_space(6.0);
            section(ui, &tr!("Hedef: {hedef}", hedef = groups_text(&f.groups.iter().cloned().collect::<Vec<_>>())), |ui| {
                ui.weak(tr!("Hiçbiri seçilmezse tüm bilgisayarlar."));
                target_checkboxes(ui, &groups, &computers, &mut f.groups);
            });
        });
        ui.horizontal(|ui| {
            if ui.button(tr!("💾 Kaydet")).clicked() {
                save = Some(false);
            }
            if ui.button(tr!("💾 Kaydet ve şimdi başlat")).clicked() {
                save = Some(true);
            }
            if ui.button(tr!("Vazgeç")).clicked() {
                cancel = true;
            }
        });
        crate::widgets::status_line(ui, &self.msg);
        if cancel {
            self.form = None;
            self.msg = None;
            return;
        }
        let Some(start_now) = save else { return };
        let mut e = f.exam();
        if let Err(err) = e.check() {
            self.msg = Some((false, err));
            return;
        }
        if e.repeats() && e.days.is_empty() {
            self.msg = Some((false, tr!("Tekrar günlerinden en az birini seçin.").into()));
            return;
        }
        let now = now_secs();
        if start_now {
            e.start(now);
        }
        let mut s = lock(sh);
        let title = e.title.clone();
        match s.data.exams.iter_mut().find(|x| x.id == e.id) {
            Some(x) => *x = e,
            None => s.data.exams.push(e),
        }
        s.save();
        s.push_bundles();
        let line = if start_now { tr!("Sınav başladı: {sinav}", sinav = title) } else { tr!("Sınav kaydedildi: {sinav}", sinav = title) };
        s.log(line.clone());
        self.msg = Some((true, line));
        self.form = None;
    }
}

/// Şimdiki zaman, saniyeye yuvarlanmış (telefonun yazdığı biçimle aynı).
fn now_secs() -> NaiveDateTime {
    use chrono::Timelike;
    let now = Local::now().naive_local();
    now.with_nanosecond(0).unwrap_or(now)
}
