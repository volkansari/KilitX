use std::collections::BTreeSet;
use std::path::PathBuf;

use eframe::egui::{self, Color32, RichText};
use kilitx_common::oynat::*;
use kilitx_common::tr;
use kilitx_common::util::human_size;

use crate::oynat;
use crate::state::{lock, SharedRef};
use crate::widgets::{dialog, resolve, section, status_line, target_picker, Target};

/// "🎵 Oynat" penceresi: seçilen bilgisayarlarda müzik / video.
#[derive(Default)]
pub struct PlayWin {
    pub open: bool,
    pub target: Target,
    /// Listede seçili dosyanın numarası
    pub selected: Option<u64>,
    /// Herkes dosyayı indirene kadar beklenmesin
    no_wait: bool,
    msg: Option<(bool, String)>,
}

fn clock(secs: u32) -> String {
    if secs >= 3600 {
        format!("{}:{:02}:{:02}", secs / 3600, secs / 60 % 60, secs % 60)
    } else {
        format!("{:02}:{:02}", secs / 60, secs % 60)
    }
}

impl PlayWin {
    pub fn show(&mut self, ctx: &egui::Context, sh: &SharedRef, selected: &BTreeSet<String>) {
        if !self.open {
            return;
        }
        // Pencereye sürüklenip bırakılan dosyalar
        let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().filter_map(|f| f.path.clone()).collect());
        if !dropped.is_empty() {
            self.add(sh, &dropped);
        }
        let mut open = self.open;
        dialog(ctx, tr!("Müzik ve Video Oynat"), &mut open, [680.0, 660.0]).show(ctx, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                let (groups, ids, locked) = {
                    let s = lock(sh);
                    let ids = resolve(&s, &self.target, selected);
                    let locked = ids.iter().filter(|id| s.clients.get(*id).is_some_and(|c| c.locked)).count();
                    (s.all_groups(), ids, locked)
                };
                target_picker(ui, "oynat", &mut self.target, &groups, selected.len());
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(tr!("{n} çevrimiçi bilgisayar", n = ids.len())).strong());
                    if locked > 0 {
                        ui.colored_label(
                            Color32::from_rgb(180, 100, 0),
                            tr!("{n} tanesi kilitli; yalnızca kilidi açık bilgisayarlarda oynatılır.", n = locked),
                        );
                    }
                });
                self.files(ui, sh);
                self.settings(ui, sh, &ids);
                status_line(ui, &self.msg);
                self.playing(ui, sh);
            });
        });
        self.open = open && self.open;
    }

    fn add(&mut self, sh: &SharedRef, paths: &[PathBuf]) {
        let (n, errors) = oynat::add(sh, paths);
        if n > 0 {
            self.selected = lock(sh).data.oynatma.last().map(|d| d.oge.no);
        }
        self.msg = (!errors.is_empty()).then(|| (false, errors.join("\n")));
    }

    fn files(&mut self, ui: &mut egui::Ui, sh: &SharedRef) {
        section(ui, tr!("Oynatma listesi"), |ui| {
            let list = lock(sh).data.oynatma.clone();
            if list.is_empty() {
                ui.weak(tr!("Müzik ya da video eklemek için \"Dosya Ekle\"ye basın veya dosyaları bu pencereye sürükleyin."));
            }
            let mut remove = None;
            egui::ScrollArea::vertical().id_salt("oynat_liste").max_height(150.0).show(ui, |ui| {
                for d in &list {
                    ui.horizontal(|ui| {
                        if ui.small_button("✖").on_hover_text(tr!("Listeden çıkar (dosya silinmez)")).clicked() {
                            remove = Some(d.oge.no);
                        }
                        let icon = if is_audio(&d.oge.ad) { "🎵" } else { "🎬" };
                        let size = if d.oge.boyut == 0 { tr!("dosya bulunamadı").to_string() } else { human_size(d.oge.boyut) };
                        if ui
                            .selectable_label(self.selected == Some(d.oge.no), format!("{icon} {}  ({size})", d.oge.ad))
                            .on_hover_text(d.yol.display().to_string())
                            .clicked()
                        {
                            self.selected = Some(d.oge.no);
                        }
                    });
                }
            });
            if let Some(no) = remove {
                let mut s = lock(sh);
                s.data.oynatma.retain(|d| d.oge.no != no);
                s.save();
            }
            if ui.button(tr!("📂 Dosya Ekle")).clicked() {
                let picked = rfd::FileDialog::new()
                    .set_title(tr!("Oynatılacak müzik ya da videoları seçin"))
                    .add_filter(tr!("Müzik ve video"), &[AUDIO_EXT, VIDEO_EXT].concat())
                    .pick_files();
                if let Some(paths) = picked {
                    self.add(sh, &paths);
                }
            }
            ui.weak(tr!("Dosyalar kopyalanmaz; yerinden taşınırsa oynatılamaz. Yönetici telefonlarında da bu liste görünür."));
        });
    }

    fn settings(&mut self, ui: &mut egui::Ui, sh: &SharedRef, ids: &[String]) {
        section(ui, tr!("Ayarlar"), |ui| {
            let before = lock(sh).data.oynatma_ayar.clone();
            let mut a = before.clone();
            let mut live = None;
            ui.horizontal_wrapped(|ui| {
                if ui.checkbox(&mut a.tam_ekran, tr!("Video tam ekran")).changed() {
                    live = Some(OynaticiKomutu::TamEkran { acik: a.tam_ekran });
                }
                ui.checkbox(&mut a.tekrar, tr!("Bitince baştan başlasın"));
                ui.checkbox(&mut a.kapatilabilir, tr!("Öğrenci kapatabilsin"));
                let mut together = !self.no_wait;
                ui.checkbox(&mut together, tr!("Hep birlikte başlasın"))
                    .on_hover_text(tr!("Dosya bütün bilgisayarlara inince aynı anda başlar"));
                self.no_wait = !together;
            });
            ui.horizontal(|ui| {
                ui.label(tr!("Ses:"));
                let r = ui.add(egui::Slider::new(&mut a.ses, 0..=100).suffix(" %"));
                if r.drag_stopped() || (r.changed() && !r.dragged()) {
                    live = Some(OynaticiKomutu::Ses { duzey: a.ses });
                }
            });
            if a != before || live.is_some() {
                let mut s = lock(sh);
                s.data.oynatma_ayar = a.clone();
                // Ses ve tam ekran, oynamakta olan bilgisayarlarda da hemen değişir.
                if let Some(k) = live {
                    s.save();
                    oynat::command(&mut s, None, k);
                }
            }
            let ready = !ids.is_empty() && self.selected.is_some();
            if ui.add_enabled(ready, egui::Button::new(RichText::new(tr!("▶ Oynat")).strong())).clicked() {
                let res = oynat::play(sh, ids, self.selected.unwrap_or_default(), a, !self.no_wait);
                self.msg = Some(match res {
                    Ok(r) => report_text(&r),
                    Err(e) => (false, e),
                });
            }
        });
    }

    fn playing(&mut self, ui: &mut egui::Ui, sh: &SharedRef) {
        section(ui, tr!("Oynatılan bilgisayarlar"), |ui| {
            let (rows, waiting, active) = {
                let s = lock(sh);
                let rows: Vec<_> = s
                    .clients
                    .values()
                    .filter(|c| c.online)
                    .filter_map(|c| Some((c.id.clone(), c.hostname.clone(), c.ext.oynatma.clone()?)))
                    .collect();
                (rows, oynat::waiting(&s), s.clients.values().any(oynat::active))
            };
            if rows.is_empty() {
                ui.weak(tr!("Henüz oynatılan bir şey yok."));
                return;
            }
            let mut cmd: Option<(Option<String>, OynaticiKomutu)> = None;
            ui.horizontal_wrapped(|ui| {
                ui.add_enabled_ui(active, |ui| {
                    let mut b = |ui: &mut egui::Ui, text: &str, k: OynaticiKomutu| {
                        if ui.button(text).clicked() {
                            cmd = Some((None, k));
                        }
                    };
                    b(ui, tr!("⏸ Duraklat"), OynaticiKomutu::Duraklat);
                    b(ui, tr!("▶ Sürdür"), OynaticiKomutu::Surdur);
                    b(ui, tr!("⏹ Durdur"), OynaticiKomutu::Durdur);
                    ui.separator();
                    b(ui, tr!("⏮ Başa Dön"), OynaticiKomutu::Sar { saniye: -1_000_000 });
                    b(ui, tr!("⏪ 10 sn"), OynaticiKomutu::Sar { saniye: -10 });
                    b(ui, tr!("⏩ 10 sn"), OynaticiKomutu::Sar { saniye: 10 });
                });
            });
            if let Some(n) = waiting {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(tr!("{n} bilgisayarın dosyayı indirmesi bekleniyor…", n = n));
                    if ui.button(tr!("Beklemeden başlat")).clicked() {
                        oynat::advance(&mut lock(sh), true);
                    }
                });
            }
            egui::ScrollArea::vertical().id_salt("oynat_durum").max_height(170.0).show(ui, |ui| {
                egui::Grid::new("oynat_durum").striped(true).num_columns(5).show(ui, |ui| {
                    for (id, name, d) in &rows {
                        ui.label(name);
                        let color = match d.hal {
                            OynatmaHali::Oynuyor => Color32::from_rgb(30, 140, 60),
                            OynatmaHali::Hata => Color32::RED,
                            _ => Color32::from_gray(90),
                        };
                        let r = ui.colored_label(color, d.hal.label());
                        if !d.mesaj.is_empty() {
                            r.on_hover_text(&d.mesaj);
                        }
                        let time = match (d.hal.over(), d.konum, d.sure) {
                            (true, ..) | (_, 0, 0) => String::new(),
                            (_, k, 0) => clock(k),
                            (_, k, t) => format!("{} / {}", clock(k), clock(t)),
                        };
                        ui.label(time);
                        let text = if d.hal == OynatmaHali::Hata { &d.mesaj } else { &d.ad };
                        let short: String = text.chars().take(45).collect();
                        ui.label(if short.len() < text.len() { short + "…" } else { short }).on_hover_text(text);
                        if !d.hal.over() && ui.small_button("⏹").on_hover_text(tr!("Bu bilgisayarda durdur")).clicked() {
                            cmd = Some((Some(id.clone()), OynaticiKomutu::Durdur));
                        }
                        ui.end_row();
                    }
                });
            });
            if let Some((only, k)) = cmd {
                oynat::command(&mut lock(sh), only.as_deref(), k);
            }
        });
    }
}

fn report_text(r: &oynat::PlayReport) -> (bool, String) {
    let mut t = vec![if r.sent > 0 {
        tr!("{n} bilgisayarda oynatılıyor.", n = r.sent)
    } else {
        tr!("Hiçbir bilgisayarda oynatılmadı.").to_string()
    }];
    if r.locked > 0 {
        t.push(tr!("{n} bilgisayar kilitli olduğu için atlandı.", n = r.locked));
    }
    if r.old > 0 {
        t.push(tr!("{n} bilgisayardaki KilitX eski; önce \"Güncelle\"yin.", n = r.old));
    }
    if r.no_ffmpeg > 0 {
        t.push(tr!("{n} bilgisayarda ffmpeg yok.", n = r.no_ffmpeg));
    }
    (r.sent > 0, t.join(" "))
}
