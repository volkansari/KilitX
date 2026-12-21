//! Uzak terminal penceresi: seçilen öğrenci / kiosk bilgisayarlarında komut çalıştırır, çıktıyı canlı gösterir.
//!
//! Her bilgisayar bir sekmedir; komut açık sekmeye ya da hepsine birden gönderilebilir. Komutu bilgisayardaki
//! KilitX servisi yönetici yetkisiyle çalıştırır (Windows: PowerShell, Linux: sh). Her komut o bilgisayarın
//! servis kimliğine ve zamana bağlı, panelce imzalı ve tek kullanımlıktır (`Shared::terminal_komutu`).

use std::time::Duration;

use eframe::egui::{self, Color32, FontId, RichText};
use kilitx_common::tr;

use crate::state::{istem, lock, SharedRef};
use crate::widgets::dialog;

#[derive(Default)]
pub struct TerminalWin {
    pub open: bool,
    ids: Vec<String>,
    aktif: usize,
    giris: String,
    /// Komut geçmişi (yukarı / aşağı okla)
    gecmis: Vec<String>,
    gecmis_i: Option<usize>,
    /// Komut tüm sekmelere gider
    hepsine: bool,
    atlanan: Vec<String>,
    odak: bool,
}

struct Sekme {
    id: String,
    ad: String,
    online: bool,
    destek: bool,
    calisiyor: bool,
    cikti: String,
    istem: String,
    kabuk: String,
}

impl TerminalWin {
    pub fn open_for(&mut self, ids: Vec<String>) {
        let gecmis = std::mem::take(&mut self.gecmis);
        let hepsine = ids.len() > 1;
        *self = TerminalWin { open: true, ids, gecmis, hepsine, odak: true, ..Default::default() };
    }

    pub fn show(&mut self, ctx: &egui::Context, sh: &SharedRef) {
        if !self.open {
            return;
        }
        let sekmeler: Vec<Sekme> = {
            let s = lock(sh);
            self.ids
                .iter()
                .filter_map(|id| s.clients.get(id))
                .map(|c| Sekme {
                    id: c.id.clone(),
                    ad: c.hostname.clone(),
                    online: c.online,
                    destek: c.ext.info.terminal.is_some() && c.ext.info.service_pub.len() == 32,
                    calisiyor: c.ext.terminal.calisan.is_some(),
                    cikti: c.ext.terminal.cikti.clone(),
                    istem: istem(c),
                    kabuk: c.ext.info.terminal.as_ref().map(|t| t.kabuk.clone()).unwrap_or_default(),
                })
                .collect()
        };
        if sekmeler.is_empty() {
            self.open = false;
            return;
        }
        self.aktif = self.aktif.min(sekmeler.len() - 1);
        let mut gonder: Option<String> = None;
        let mut durdur = false;
        let mut temizle = false;
        let mut open = self.open;
        let baslik = if sekmeler.len() == 1 { tr!("Terminal: {bilgisayar}", bilgisayar = sekmeler[0].ad) } else { tr!("Terminal").to_string() };
        dialog(ctx, &baslik, &mut open, [900.0, 600.0]).show(ctx, |ui| {
            if sekmeler.len() > 1 {
                ui.horizontal_wrapped(|ui| {
                    for (i, t) in sekmeler.iter().enumerate() {
                        let isaret = if !t.online || !t.destek {
                            "⚪"
                        } else if t.calisiyor {
                            "⏳"
                        } else {
                            "🟢"
                        };
                        if ui.selectable_label(self.aktif == i, format!("{isaret} {}", t.ad)).clicked() {
                            self.aktif = i;
                            self.odak = true;
                        }
                    }
                });
                ui.separator();
            }
            let t = &sekmeler[self.aktif];
            ui.horizontal(|ui| {
                if !t.kabuk.is_empty() {
                    ui.weak(&t.kabuk);
                }
                if !t.online {
                    ui.colored_label(Color32::from_rgb(190, 40, 40), tr!("çevrimdışı"));
                } else if !t.destek {
                    ui.colored_label(Color32::from_rgb(190, 40, 40), tr!("KilitX servisi çalışmıyor ya da istemci eski (1.29 gerekir)"));
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button(tr!("🧹 Temizle")).clicked() {
                        temizle = true;
                    }
                    if ui.add_enabled(t.calisiyor || self.hepsine && sekmeler.iter().any(|s| s.calisiyor), egui::Button::new(tr!("⏹ Durdur"))).clicked() {
                        durdur = true;
                    }
                });
            });
            let font = FontId::monospace(13.0);
            let alt = 70.0;
            egui::Frame::new().fill(Color32::from_rgb(18, 22, 30)).inner_margin(8.0).corner_radius(4.0).show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt(("terminal", &t.id))
                    .stick_to_bottom(true)
                    .auto_shrink([false, false])
                    .max_height((ui.available_height() - alt).max(120.0))
                    .show(ui, |ui| {
                        let mut metin = t.cikti.as_str();
                        ui.add(
                            egui::TextEdit::multiline(&mut metin)
                                .font(font.clone())
                                .text_color(Color32::from_rgb(220, 226, 235))
                                .frame(false)
                                .desired_width(f32::INFINITY),
                        );
                        if t.calisiyor {
                            ui.spinner();
                        }
                    });
            });
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new(&t.istem).font(font.clone()).color(Color32::from_rgb(60, 160, 90)));
                let r = ui.add(
                    egui::TextEdit::singleline(&mut self.giris)
                        .font(font.clone())
                        .desired_width(ui.available_width() - 90.0)
                        .hint_text(tr!("komut yazın, Enter")),
                );
                if self.odak {
                    r.request_focus();
                    self.odak = false;
                }
                if r.has_focus() {
                    let (yukari, asagi) = ui.input(|i| (i.key_pressed(egui::Key::ArrowUp), i.key_pressed(egui::Key::ArrowDown)));
                    if yukari && !self.gecmis.is_empty() {
                        let i = self.gecmis_i.map_or(self.gecmis.len() - 1, |i| i.saturating_sub(1));
                        self.gecmis_i = Some(i);
                        self.giris = self.gecmis[i].clone();
                    }
                    if asagi {
                        match self.gecmis_i {
                            Some(i) if i + 1 < self.gecmis.len() => {
                                self.gecmis_i = Some(i + 1);
                                self.giris = self.gecmis[i + 1].clone();
                            }
                            _ => {
                                self.gecmis_i = None;
                                self.giris.clear();
                            }
                        }
                    }
                }
                let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if (ui.button(tr!("▶ Çalıştır")).clicked() || enter) && !self.giris.trim().is_empty() {
                    gonder = Some(self.giris.trim().to_string());
                }
            });
            ui.horizontal_wrapped(|ui| {
                if sekmeler.len() > 1 {
                    ui.checkbox(&mut self.hepsine, tr!("Tüm sekmelere gönder ({n} bilgisayar)", n = sekmeler.len()));
                }
                ui.weak(tr!(
                    "Komut yönetici yetkisiyle çalışır, girdi beklemez ve en fazla {n} saniye sürer. cd ile klasör değiştirilebilir.",
                    n = kilitx_common::terminal::EN_FAZLA_SURE
                ));
            });
            if !self.atlanan.is_empty() {
                ui.colored_label(Color32::from_rgb(170, 110, 0), tr!("Gönderilemeyenler: {liste}", liste = self.atlanan.join(", ")));
            }
        });
        let hedef: Vec<String> = if self.hepsine { sekmeler.iter().map(|t| t.id.clone()).collect() } else { vec![sekmeler[self.aktif].id.clone()] };
        if let Some(satir) = gonder {
            if self.gecmis.last() != Some(&satir) {
                self.gecmis.push(satir.clone());
                if self.gecmis.len() > 200 {
                    self.gecmis.remove(0);
                }
            }
            self.gecmis_i = None;
            self.giris.clear();
            self.odak = true;
            let (_, atlanan) = lock(sh).terminal_komutu(&hedef, &satir);
            self.atlanan = atlanan;
        }
        if durdur {
            lock(sh).terminal_durdur(&hedef);
        }
        if temizle {
            let mut s = lock(sh);
            for id in &hedef {
                if let Some(c) = s.clients.get_mut(id) {
                    c.ext.terminal.cikti.clear();
                }
            }
        }
        if sekmeler.iter().any(|t| t.calisiyor) {
            ctx.request_repaint_after(Duration::from_millis(250));
        }
        self.open = open && self.open;
    }
}
