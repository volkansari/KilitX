//! Uygulamaları kaldır penceresi: seçilen öğrenci bilgisayarlarında kurulu uygulamaları listeler, işaretlenenleri
//! arka planda (öğrenciye soru sormadan) kaldırır.
//!
//! Listeyi bilgisayardaki KilitX servisi bildirir; kaldırmayı da yalnızca o yapar. Her bilgisayara kendi servis
//! kimliğine ve zamana bağlı, panelce imzalı bir komut gider (`Shared::uygulama_kaldir`).

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use eframe::egui::{self, Color32, RichText};
use kilitx_common::tr;

use crate::state::{lock, SharedRef, UpdateState};
use crate::widgets::dialog;

#[derive(Default)]
pub struct UygulamaWin {
    pub open: bool,
    ids: Vec<String>,
    filtre: String,
    secili: BTreeSet<String>,
    /// Kaldırma onayı bekleniyor
    onay: bool,
    skipped: Vec<String>,
}

/// Bir uygulamanın seçilen bilgisayarlardaki özeti.
#[derive(Default)]
struct Ozet {
    sayi: usize,
    surumler: BTreeSet<String>,
    yayinci: String,
    /// En az bir bilgisayarda sessiz kaldırılamıyor
    sessiz_degil: usize,
}

struct Row {
    hostname: String,
    /// Kurulu uygulama sayısı (`None`: liste yok)
    sayi: Option<usize>,
    online: bool,
    status: Option<UpdateState>,
}

impl UygulamaWin {
    pub fn open_for(&mut self, ids: Vec<String>) {
        *self = UygulamaWin { open: true, ids, ..Default::default() };
    }

    pub fn show(&mut self, ctx: &egui::Context, sh: &SharedRef) {
        if !self.open {
            return;
        }
        let (rows, ozet, listeli) = {
            let s = lock(sh);
            let mut ozet: BTreeMap<String, Ozet> = BTreeMap::new();
            let mut rows = Vec::new();
            let mut listeli = 0;
            for c in self.ids.iter().filter_map(|id| s.clients.get(id)) {
                let list = c.ext.info.uygulamalar.as_ref().filter(|_| c.online);
                if let Some(l) = list {
                    listeli += 1;
                    for u in l {
                        let o = ozet.entry(u.ad.clone()).or_default();
                        o.sayi += 1;
                        if !u.surum.is_empty() {
                            o.surumler.insert(u.surum.clone());
                        }
                        if o.yayinci.is_empty() {
                            o.yayinci = u.yayinci.clone();
                        }
                        if !u.sessiz {
                            o.sessiz_degil += 1;
                        }
                    }
                }
                rows.push(Row { hostname: c.hostname.clone(), sayi: list.map(|l| l.len()), online: c.online, status: c.ext.uygulama.clone() });
            }
            (rows, ozet, listeli)
        };
        // Artık hiçbir bilgisayarda olmayan (kaldırılmış) uygulamalar seçimden düşer.
        self.secili.retain(|a| ozet.contains_key(a));

        let mut send = false;
        let mut open = self.open;
        dialog(ctx, tr!("Uygulamaları Kaldır"), &mut open, [760.0, 600.0]).show(ctx, |ui| {
            ui.label(tr!(
                "İşaretlediğiniz uygulamalar seçilen bilgisayarlardan arka planda, öğrenciye soru sorulmadan kaldırılır. \
                 Kaldırmayı bilgisayardaki KilitX servisi yapar; KilitX'in kendisi listede yoktur."
            ));
            ui.add_space(4.0);
            egui::CollapsingHeader::new(tr!("Bilgisayarlar ({n})", n = rows.len())).default_open(rows.len() <= 6).show(ui, |ui| {
                egui::Grid::new("uygulama-pc").striped(true).num_columns(3).spacing([14.0, 4.0]).show(ui, |ui| {
                    for r in &rows {
                        ui.label(&r.hostname);
                        match (r.online, r.sayi) {
                            (false, _) => ui.weak(tr!("çevrimdışı")),
                            (true, None) => ui.weak(tr!("liste yok (istemci eski ya da servis çalışmıyor)")),
                            (true, Some(n)) => ui.label(tr!("{n} uygulama", n = n)),
                        };
                        match &r.status {
                            Some(st) if !st.done => ui.label(format!("⏳ {}", st.message)),
                            Some(st) if !st.ok => ui.colored_label(Color32::from_rgb(190, 40, 40), format!("⚠ {}", st.message)),
                            Some(st) => ui.colored_label(Color32::from_rgb(30, 130, 60), format!("✔ {}", st.message)),
                            None => ui.label(""),
                        };
                        ui.end_row();
                    }
                });
            });
            ui.separator();
            if listeli == 0 {
                ui.weak(tr!("Seçilen bilgisayarların hiçbirinden uygulama listesi gelmedi."));
                return;
            }
            ui.horizontal(|ui| {
                ui.label("🔍");
                ui.add(egui::TextEdit::singleline(&mut self.filtre).hint_text(tr!("Uygulama ara")).desired_width(260.0));
                ui.weak(tr!("{n} uygulama", n = ozet.len()));
            });
            let f = self.filtre.to_lowercase();
            egui::ScrollArea::vertical().max_height(300.0).auto_shrink([false, true]).show(ui, |ui| {
                egui::Grid::new("uygulama-liste").striped(true).num_columns(4).spacing([12.0, 4.0]).show(ui, |ui| {
                    ui.label("");
                    ui.strong(tr!("Uygulama"));
                    ui.strong(tr!("Sürüm"));
                    ui.strong(tr!("Bilgisayar"));
                    ui.end_row();
                    for (ad, o) in ozet.iter().filter(|(ad, o)| f.is_empty() || ad.to_lowercase().contains(&f) || o.yayinci.to_lowercase().contains(&f)) {
                        let mut on = self.secili.contains(ad);
                        let sessiz = o.sessiz_degil < o.sayi;
                        let cb = ui.add_enabled(sessiz, egui::Checkbox::without_text(&mut on));
                        if cb.changed() {
                            if on {
                                self.secili.insert(ad.clone());
                            } else {
                                self.secili.remove(ad);
                            }
                            self.onay = false;
                        }
                        let mut name = ui.label(ad);
                        if !o.yayinci.is_empty() {
                            name = name.on_hover_text(&o.yayinci);
                        }
                        if o.sessiz_degil > 0 {
                            let msg = tr!("{n} bilgisayarda sessiz kaldırılamıyor (kaldırıcısı soru soruyor); orada elle kaldırın.", n = o.sessiz_degil);
                            name.on_hover_text(msg);
                        }
                        let surum = o.surumler.iter().cloned().collect::<Vec<_>>().join(", ");
                        ui.weak(surum.chars().take(40).collect::<String>());
                        if o.sayi == listeli {
                            ui.label(tr!("hepsinde"));
                        } else {
                            ui.label(tr!("{n}/{toplam}", n = o.sayi, toplam = listeli));
                        }
                        ui.end_row();
                    }
                });
            });
            ui.separator();
            if self.secili.is_empty() {
                ui.weak(tr!("Kaldırılacak uygulamaları işaretleyin."));
            } else {
                ui.label(tr!("Seçilen ({n}): {liste}", n = self.secili.len(), liste = self.secili.iter().cloned().collect::<Vec<_>>().join(", ")));
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    if !self.onay {
                        if ui.button(RichText::new(tr!("🧹 Kaldır…")).strong()).clicked() {
                            self.onay = true;
                        }
                        if ui.button(tr!("Seçimi temizle")).clicked() {
                            self.secili.clear();
                        }
                    } else {
                        ui.colored_label(Color32::from_rgb(190, 40, 40), tr!("Uygulamalar bilgisayarlardan kalıcı olarak kaldırılacak. Emin misiniz?"));
                        if ui.button(RichText::new(tr!("Evet, kaldır")).strong().color(Color32::from_rgb(190, 40, 40))).clicked() {
                            send = true;
                        }
                        if ui.button(tr!("Vazgeç")).clicked() {
                            self.onay = false;
                        }
                    }
                });
            }
            if !self.skipped.is_empty() {
                ui.add_space(4.0);
                ui.weak(tr!("Atlananlar: {liste}", liste = self.skipped.join(", ")));
            }
        });
        if send {
            let adlar: Vec<String> = self.secili.iter().cloned().collect();
            let (_, skipped) = lock(sh).uygulama_kaldir(&self.ids, &adlar);
            self.skipped = skipped;
            self.onay = false;
            self.secili.clear();
        }
        if rows.iter().any(|r| r.status.as_ref().is_some_and(|s| !s.done)) {
            ctx.request_repaint_after(Duration::from_millis(500));
        }
        self.open = open && self.open;
    }
}
