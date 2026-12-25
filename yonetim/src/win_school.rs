use eframe::egui::{self, Align, Color32, Layout, RichText};
use kilitx_common::models::{day_key, default_lessons, generate_lessons, DayLessons, Lesson, SchoolInfo};
use kilitx_common::tr;
use kilitx_common::util::{hm, GUNLER};

use crate::state::{lock, SharedRef};
use crate::widgets::{dialog, section, status_line, tab_bar, time_edit};

pub struct SchoolWin {
    pub open: bool,
    tab: usize,
    school: SchoolInfo,
    lessons: Vec<Lesson>,
    day_lessons: DayLessons,
    /// Düzenlenen gün: 0 genel, 1 Pazartesi … 7 Pazar
    day: u8,
    gen_start: u32,
    gen_len: u32,
    gen_break: u32,
    gen_count: u32,
    gen_lunch_after: u32,
    gen_lunch_len: u32,
    msg: Option<(bool, String)>,
    exams: crate::win_sinav::ExamsTab,
}

impl Default for SchoolWin {
    fn default() -> Self {
        Self {
            open: false,
            tab: 0,
            school: SchoolInfo::default(),
            lessons: Vec::new(),
            day_lessons: DayLessons::new(),
            day: 0,
            gen_start: 8 * 60 + 30,
            gen_len: 40,
            gen_break: 10,
            gen_count: 8,
            gen_lunch_after: 4,
            gen_lunch_len: 40,
            msg: None,
            exams: Default::default(),
        }
    }
}

impl SchoolWin {
    pub fn open_win(&mut self, sh: &SharedRef) {
        let s = lock(sh);
        self.school = s.data.school.clone();
        self.lessons = s.data.lessons.clone();
        self.day_lessons = s.data.day_lessons.clone();
        self.msg = None;
        self.open = true;
    }

    pub fn show(&mut self, ctx: &egui::Context, sh: &SharedRef) {
        if !self.open {
            return;
        }
        let mut open = self.open;
        dialog(ctx, tr!("Okul Bilgileri"), &mut open, [640.0, 600.0]).show(ctx, |ui| {
            tab_bar(ui, &mut self.tab, &[tr!("🏫 Okul Bilgileri"), tr!("🔔 Ders Saatleri"), tr!("📝 Sınav Saatleri")]);
            match self.tab {
                0 => self.school_tab(ui),
                1 => self.lessons_tab(ui),
                _ => {
                    // Sınavlar hemen kaydedilir; alttaki Kaydet / Temizle düğmeleri onlar için değildir.
                    self.exams.show(ui, sh);
                    return;
                }
            }
            ui.add_space(6.0);
            status_line(ui, &self.msg);
            ui.separator();
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.button(tr!("💾 Kaydet")).clicked() {
                    self.save(sh);
                }
                if ui.button(tr!("Temizle")).clicked() {
                    if self.tab == 0 {
                        self.school = SchoolInfo::default();
                    } else if let Some(list) = self.current() {
                        list.clear();
                    }
                }
            });
        });
        self.open = open && self.open;
    }

    fn school_tab(&mut self, ui: &mut egui::Ui) {
        egui::Grid::new("school").num_columns(2).spacing([10.0, 8.0]).show(ui, |ui| {
            let fields: [(&str, &mut String); 6] = [
                (tr!("Okul Adı:"), &mut self.school.name),
                (tr!("İl:"), &mut self.school.il),
                (tr!("İlçe:"), &mut self.school.ilce),
                (tr!("Adres:"), &mut self.school.adres),
                (tr!("Telefon:"), &mut self.school.telefon),
                (tr!("Faks:"), &mut self.school.faks),
            ];
            for (label, value) in fields {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| ui.label(label));
                ui.add(egui::TextEdit::singleline(value).desired_width(480.0));
                ui.end_row();
            }
        });
        ui.add_space(6.0);
        ui.weak(tr!("Okul adı ve il/ilçe bilgisi öğrenci bilgisayarlarının kilit ekranında gösterilir."));
    }

    /// Düzenlenen gündeki liste: genel ya da o güne özel. Gün genel programı kullanıyorsa `None`.
    fn current(&mut self) -> Option<&mut Vec<Lesson>> {
        match self.day {
            0 => Some(&mut self.lessons),
            d => self.day_lessons.get_mut(&day_key(d)),
        }
    }

    fn lessons_tab(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(&mut self.day, 0, tr!("📅 Genel (tüm günler)"));
            ui.separator();
            for (i, ad) in GUNLER.iter().enumerate() {
                let d = i as u8 + 1;
                let ad = kilitx_common::i18n::t(ad);
                let text = if self.day_lessons.contains_key(&day_key(d)) { RichText::new(format!("{ad} ●")).strong() } else { RichText::new(ad) };
                ui.selectable_value(&mut self.day, d, text)
                    .on_hover_text(if self.day_lessons.contains_key(&day_key(d)) { tr!("Bu güne özel ders saatleri var") } else { tr!("Genel ders saatleri kullanılıyor") });
            }
        });
        ui.add_space(4.0);
        if self.day == 0 {
            ui.weak(tr!("Genel ders saatleri, kendine özel ders saati olmayan bütün günlerde geçerlidir."));
        } else {
            let ad = kilitx_common::i18n::t(GUNLER[self.day as usize - 1]);
            let mut own = self.day_lessons.contains_key(&day_key(self.day));
            if ui.checkbox(&mut own, tr!("{gun} günü için ayrı ders saatleri kullan", gun = ad)).changed() {
                if own {
                    self.day_lessons.insert(day_key(self.day), self.lessons.clone());
                } else {
                    self.day_lessons.remove(&day_key(self.day));
                }
            }
            if !own {
                ui.weak(tr!("{gun} günü genel ders saatlerini kullanıyor.", gun = ad));
                return;
            }
            ui.horizontal_wrapped(|ui| {
                ui.weak(tr!("Liste boş bırakılırsa o gün ders yok sayılır (zil çalmaz, ders bitiminde kilitlenmez)."));
                ui.menu_button(tr!("📋 Diğer günlere kopyala"), |ui| {
                    let list = self.day_lessons.get(&day_key(self.day)).cloned().unwrap_or_default();
                    for (i, gun) in GUNLER.iter().enumerate() {
                        let d = i as u8 + 1;
                        if d != self.day && ui.button(kilitx_common::i18n::t(gun)).clicked() {
                            self.day_lessons.insert(day_key(d), list.clone());
                        }
                    }
                    ui.separator();
                    if ui.button(tr!("Hafta içi tüm günlere")).clicked() {
                        for d in 1..=5 {
                            self.day_lessons.insert(day_key(d), list.clone());
                        }
                        ui.close_menu();
                    }
                });
            });
        }
        ui.add_space(4.0);
        let Some(list) = self.current() else { return };
        let mut list = std::mem::take(list);
        self.lesson_list(ui, &mut list);
        if let Some(cur) = self.current() {
            *cur = list;
        }
    }

    fn lesson_list(&mut self, ui: &mut egui::Ui, lessons: &mut Vec<Lesson>) {
        section(ui, tr!("Otomatik oluştur"), |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(tr!("İlk ders:"));
                time_edit(ui, &mut self.gen_start);
                ui.label(tr!("Ders süresi:"));
                ui.add(egui::DragValue::new(&mut self.gen_len).range(10..=120).suffix(tr!(" dk")));
                ui.label(tr!("Teneffüs:"));
                ui.add(egui::DragValue::new(&mut self.gen_break).range(0..=60).suffix(tr!(" dk")));
                ui.label(tr!("Ders sayısı:"));
                ui.add(egui::DragValue::new(&mut self.gen_count).range(1..=14));
            });
            ui.horizontal_wrapped(|ui| {
                ui.label(tr!("Öğle arası:"));
                ui.add(egui::DragValue::new(&mut self.gen_lunch_after).range(0..=14).suffix(tr!(". dersten sonra")));
                ui.add(egui::DragValue::new(&mut self.gen_lunch_len).range(0..=120).suffix(tr!(" dk")));
                ui.weak(tr!("(0 = yok)"));
                if ui.button(tr!("Oluştur")).clicked() {
                    *lessons = generate_lessons(
                        self.gen_start,
                        self.gen_len,
                        self.gen_break,
                        self.gen_count,
                        (self.gen_lunch_after > 0).then_some(self.gen_lunch_after),
                        self.gen_lunch_len,
                    );
                }
                if ui.button(tr!("Varsayılan")).clicked() {
                    *lessons = default_lessons();
                }
            });
        });
        ui.add_space(6.0);
        let mut remove = None;
        egui::ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
            egui::Grid::new("lessons").striped(true).num_columns(5).spacing([16.0, 6.0]).show(ui, |ui| {
                for h in [tr!("Ders"), tr!("Başlangıç"), tr!("Bitiş"), tr!("Süre"), ""] {
                    ui.label(RichText::new(h).strong());
                }
                ui.end_row();
                for (i, l) in lessons.iter_mut().enumerate() {
                    ui.label(tr!("{n}. Ders", n = i + 1));
                    time_edit(ui, &mut l.start_min);
                    time_edit(ui, &mut l.end_min);
                    if l.end_min > l.start_min {
                        ui.label(tr!("{n} dk", n = l.end_min - l.start_min));
                    } else {
                        ui.colored_label(Color32::RED, tr!("Hatalı"));
                    }
                    if ui.small_button("✖").clicked() {
                        remove = Some(i);
                    }
                    ui.end_row();
                }
            });
        });
        if let Some(i) = remove {
            lessons.remove(i);
        }
        if ui.button(tr!("➕ Ders Ekle")).clicked() {
            let start = lessons.last().map(|l| l.end_min + 10).unwrap_or(8 * 60 + 30).min(23 * 60);
            lessons.push(Lesson::new(start, (start + 40).min(24 * 60 - 1)));
        }
        if let (Some(f), Some(l)) = (lessons.first(), lessons.last()) {
            ui.weak(tr!("Okul günü: {baslangic} - {bitis}", baslangic = hm(f.start_min), bitis = hm(l.end_min)));
        }
    }

    fn save(&mut self, sh: &SharedRef) {
        if self.lessons.iter().chain(self.day_lessons.values().flatten()).any(|l| l.end_min <= l.start_min) {
            self.msg = Some((false, tr!("Bitiş saati başlangıçtan önce olan dersler var.").into()));
            return;
        }
        self.lessons.sort_by_key(|l| l.start_min);
        for v in self.day_lessons.values_mut() {
            v.sort_by_key(|l| l.start_min);
        }
        let mut s = lock(sh);
        s.data.school = self.school.clone();
        s.data.lessons = self.lessons.clone();
        s.data.day_lessons = self.day_lessons.clone();
        s.save();
        s.push_bundles();
        s.log(tr!("Okul bilgileri güncellendi"));
        self.msg = Some((true, tr!("Kaydedildi ve bilgisayarlara gönderildi.").into()));
    }
}
