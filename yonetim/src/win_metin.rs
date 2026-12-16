//! QR kodun yanındaki "Şifreli metin" bölümü (bkz. [`kilitx_common::sifreli_metin`]): telefona gönderilecek metin ve parola.

use eframe::egui::{self, Color32};
use kilitx_common::sifreli_metin::{seal, SifreliMetin};
use kilitx_common::tr;

/// Üretilen metin ve ait olduğu bağlantı (bağlantı değişince eski metin gösterilmez).
#[derive(Default)]
pub struct TextBox(Option<(String, SifreliMetin)>);

impl TextBox {
    pub fn ui(&mut self, ui: &mut egui::Ui, uri: &str) {
        if self.0.as_ref().is_some_and(|(u, _)| u != uri) {
            self.0 = None;
        }
        let Some((_, m)) = &self.0 else {
            if ui.button(tr!("🔐 Şifreli metin oluştur")).on_hover_text(tr!("QR kod okutulamıyorsa telefona mesajla gönderilebilir")).clicked() {
                self.0 = Some((uri.to_string(), seal(uri)));
            }
            return;
        };
        let row = |ui: &mut egui::Ui, label: &str, value: &str, rows: usize| {
            ui.horizontal(|ui| {
                ui.label(label);
                if ui.small_button(tr!("📋 Kopyala")).clicked() {
                    ui.ctx().copy_text(value.to_string());
                }
            });
            let mut text = value;
            ui.add(egui::TextEdit::multiline(&mut text).desired_rows(rows).desired_width(f32::INFINITY).font(egui::TextStyle::Monospace));
        };
        row(ui, tr!("Şifreli metin:"), &m.metin, 3);
        row(ui, tr!("Parola:"), &m.parola, 1);
        ui.weak(tr!("Telefonda \"Şifreli metinle ekle\" ile girilir. Pencere kapanınca parola bir daha gösterilmez; gerekirse yenisini oluşturun."));
        ui.colored_label(
            Color32::from_rgb(190, 110, 20),
            tr!("⚠ Metni ve parolayı ayrı yollardan gönderin (ör. metni mesajla, parolayı sözlü)."),
        );
    }
}
