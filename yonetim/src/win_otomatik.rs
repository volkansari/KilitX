//! Otomatik giriş penceresi: seçilen öğrenci bilgisayarlarının hangi hesapla şifre sormadan açılacağını
//! değiştirir ya da otomatik girişi kapatır.
//!
//! Hesap listesini ve şimdiki ayarı bilgisayardaki KilitX servisi bildirir. Ayar her bilgisayarın servisine
//! şifreli ve panelce imzalı gider (`Shared::otomatik_giris`); Windows hesabının şifresi ağda açık metin
//! dolaşmaz ve öğrenci hesabındaki KilitX programı onu göremez.

use std::collections::BTreeMap;
use std::time::Duration;

use eframe::egui::{self, Color32, RichText};
use kilitx_common::otomatik_giris::Ayar;
use kilitx_common::tr;

use crate::state::{lock, otomatik_engel, SharedRef, UpdateState};
use crate::widgets::dialog;

#[derive(Default)]
pub struct OtomatikWin {
    pub open: bool,
    ids: Vec<String>,
    hesap: String,
    sifre: String,
    /// Son gönderimde atlanan bilgisayarlar
    skipped: Vec<String>,
}

struct Row {
    hostname: String,
    /// Şimdiki otomatik giriş hesabı (`None`: bilinmiyor)
    hesap: Option<String>,
    windows: bool,
    hesaplar: Vec<String>,
    engel: Option<String>,
    status: Option<UpdateState>,
}

impl OtomatikWin {
    pub fn open_for(&mut self, ids: Vec<String>) {
        *self = OtomatikWin { open: true, ids, ..Default::default() };
    }

    fn rows(&self, sh: &SharedRef) -> Vec<Row> {
        let s = lock(sh);
        self.ids
            .iter()
            .filter_map(|id| s.clients.get(id))
            .map(|c| {
                let d = c.ext.info.otomatik_giris.as_ref();
                Row {
                    hostname: c.hostname.clone(),
                    hesap: d.map(|d| d.hesap.clone()),
                    windows: d.is_some_and(|d| d.sifre_gerekir),
                    hesaplar: d.map(|d| d.hesaplar.clone()).unwrap_or_default(),
                    engel: otomatik_engel(c, ""),
                    status: c.ext.otomatik.clone(),
                }
            })
            .collect()
    }

    pub fn show(&mut self, ctx: &egui::Context, sh: &SharedRef) {
        if !self.open {
            // Şifre pencere kapanınca bellekte kalmasın.
            self.sifre.clear();
            return;
        }
        let rows = self.rows(sh);
        // Hesap -> kaç bilgisayarda var (yalnızca ayarlanabilen bilgisayarlar)
        let mut hesaplar: BTreeMap<String, usize> = BTreeMap::new();
        for r in rows.iter().filter(|r| r.engel.is_none()) {
            for h in &r.hesaplar {
                *hesaplar.entry(h.clone()).or_default() += 1;
            }
        }
        let usable = rows.iter().filter(|r| r.engel.is_none()).count();
        let any_windows = rows.iter().any(|r| r.engel.is_none() && r.windows);
        if self.hesap.is_empty() {
            // Çoğu bilgisayarda var olan hesap önce seçili gelir.
            if let Some((h, _)) = hesaplar.iter().max_by_key(|(_, n)| **n) {
                self.hesap = h.clone();
            }
        }

        let mut send: Option<Ayar> = None;
        let mut open = self.open;
        dialog(ctx, tr!("Otomatik Giriş"), &mut open, [720.0, 520.0]).show(ctx, |ui| {
            ui.label(tr!(
                "Bilgisayar açılınca işletim sistemi şifre sormadan seçilen hesapla oturum açar; ekranı KilitX kilitler. \
                 Ayarı bilgisayardaki KilitX servisi uygular."
            ));
            ui.add_space(6.0);
            egui::ScrollArea::vertical().max_height(240.0).auto_shrink([false, true]).show(ui, |ui| {
                egui::Grid::new("otomatik-giris").striped(true).num_columns(3).spacing([14.0, 6.0]).show(ui, |ui| {
                    ui.strong(tr!("Bilgisayar"));
                    ui.strong(tr!("Otomatik açılan hesap"));
                    ui.strong(tr!("Durum"));
                    ui.end_row();
                    for r in &rows {
                        ui.label(&r.hostname);
                        match &r.hesap {
                            Some(h) if !h.is_empty() => ui.label(h),
                            Some(_) => ui.weak(tr!("kapalı")),
                            None => ui.weak("-"),
                        };
                        match (&r.status, &r.engel) {
                            (Some(st), _) if !st.done => ui.label(format!("⏳ {}", st.message)),
                            (Some(st), _) if !st.ok => ui.colored_label(Color32::from_rgb(190, 40, 40), format!("⚠ {}", st.message)),
                            (Some(st), _) => ui.colored_label(Color32::from_rgb(30, 130, 60), format!("✔ {}", st.message)),
                            (None, Some(e)) => ui.weak(e),
                            (None, None) => ui.weak(tr!("Ayarlanabilir")),
                        };
                        ui.end_row();
                    }
                });
            });
            ui.separator();
            if usable == 0 {
                ui.weak(tr!("Seçilen bilgisayarların hiçbirinde otomatik giriş uzaktan ayarlanamıyor."));
                return;
            }
            egui::Grid::new("otomatik-giris-ayar").num_columns(2).spacing([10.0, 8.0]).show(ui, |ui| {
                ui.label(tr!("Hesap:"));
                egui::ComboBox::from_id_salt("otomatik-hesap")
                    .width(260.0)
                    .selected_text(if self.hesap.is_empty() { tr!("Hesap seçin").to_string() } else { self.hesap.clone() })
                    .show_ui(ui, |ui| {
                        for (h, n) in &hesaplar {
                            let label = if *n == usable { h.clone() } else { tr!("{hesap} ({n}/{toplam} bilgisayarda)", hesap = h, n = n, toplam = usable) };
                            ui.selectable_value(&mut self.hesap, h.clone(), label);
                        }
                    });
                ui.end_row();
                if any_windows {
                    ui.label(tr!("Şifre:"));
                    ui.add(egui::TextEdit::singleline(&mut self.sifre).password(true).desired_width(260.0).hint_text(tr!("Windows hesabının şifresi")));
                    ui.end_row();
                }
            });
            if any_windows {
                ui.weak(tr!(
                    "Windows, hesabın şifresini ister (PIN değil; şifresizse boş bırakın). Şifre yalnızca o bilgisayarın \
                     KilitX servisinin açabileceği biçimde şifrelenip gönderilir ve Windows'un korumalı LSA deposunda saklanır."
                ));
            }
            let missing = hesaplar.get(&self.hesap).map_or(usable, |n| usable - n);
            if !self.hesap.is_empty() && missing > 0 {
                ui.colored_label(
                    Color32::from_rgb(170, 110, 0),
                    tr!("'{hesap}' hesabı {n} bilgisayarda yok; onlar atlanır.", hesap = self.hesap, n = missing),
                );
            }
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let can = !self.hesap.is_empty();
                if ui.add_enabled(can, egui::Button::new(RichText::new(tr!("🔑 Otomatik girişi aç")).strong())).clicked() {
                    send = Some(Ayar { hesap: self.hesap.clone(), sifre: self.sifre.clone() });
                }
                if ui.button(tr!("Otomatik girişi kapat")).clicked() {
                    send = Some(Ayar::kapat());
                }
            });
            if !self.skipped.is_empty() {
                ui.add_space(4.0);
                ui.weak(tr!("Atlananlar: {liste}", liste = self.skipped.join(", ")));
            }
        });
        if let Some(ayar) = send {
            let (_, skipped) = lock(sh).otomatik_giris(&self.ids, &ayar);
            self.skipped = skipped;
            self.sifre.clear();
        }
        if rows.iter().any(|r| r.status.as_ref().is_some_and(|s| !s.done)) {
            ctx.request_repaint_after(Duration::from_millis(500));
        }
        self.open = open && self.open;
    }
}
