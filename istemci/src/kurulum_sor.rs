//! Kurulumun sorduğu pencere: bilgisayarın adı ve otomatik açılacak kullanıcı hesabı
//! (`kilitx-istemci kurulum-sor [ad] [hesap] [--hesaplar <satır satır>] [--secili <hesap>]`).
//!
//! - Windows: yanıtlar hemen uygulanır (yönetici). Pencere açılamazsa konsolda sorulur.
//! - Linux: yanıtlar standart çıktıya `ad=…` ve `hesap=…` satırlarıyla yazılır (`hesap=-`: otomatik giriş yok),
//!   kurulum.sh uygular. Pencere açılamazsa çıkış kodu 3'tür ve kurulum.sh konsolda sorar.
//!
//! Pencere yanıtlanmadan kapatılırsa hiçbir şey değişmez (çıkış kodu 1).

use std::sync::{Arc, Mutex};

use eframe::egui::{self, vec2, Color32, RichText};
use kilitx_common::tr;

#[derive(Clone, Debug, PartialEq)]
pub struct Answer {
    pub name: String,
    /// Otomatik açılacak hesap (`None`: otomatik giriş ayarlanmasın)
    pub account: Option<String>,
}

#[derive(Default)]
struct Form {
    ask_name: bool,
    ask_account: bool,
    /// Seçilen hesabın şifresi de istenir (Windows)
    ask_password: bool,
    accounts: Vec<String>,
    name: String,
    /// Dıştaki `None`: henüz seçilmedi; içteki `None`: otomatik giriş olmasın
    chosen: Option<Option<String>>,
    password: String,
    error: String,
}

impl Form {
    /// "Kaydet"e basılınca, seçim tamamsa yanıtı döndürür.
    fn show(&mut self, ui: &mut egui::Ui) -> Option<Answer> {
        ui.spacing_mut().item_spacing.y = 8.0;
        if self.ask_name {
            ui.label(RichText::new(tr!("Bilgisayarın adı (ör. Tahta 10-A)")).strong());
            ui.add(egui::TextEdit::singleline(&mut self.name).desired_width(f32::INFINITY).char_limit(kilitx_common::protocol::MAX_NAME_CHARS));
            ui.weak(tr!("Boş bırakırsanız ad değişmez."));
            ui.add_space(6.0);
        }
        if self.ask_account {
            ui.label(RichText::new(tr!("Bilgisayar hangi kullanıcıyla şifre sorulmadan otomatik açılsın?")).strong());
            egui::ScrollArea::vertical().max_height(150.0).auto_shrink([false, true]).show(ui, |ui| {
                for a in &self.accounts {
                    ui.radio_value(&mut self.chosen, Some(Some(a.clone())), a);
                }
                ui.radio_value(&mut self.chosen, Some(None), tr!("Otomatik giriş ayarlanmasın"));
            });
            if self.ask_password && matches!(self.chosen, Some(Some(_))) {
                ui.label(tr!("Hesabın şifresi (PIN değil; şifresizse boş bırakın)"));
                ui.add(egui::TextEdit::singleline(&mut self.password).password(true).desired_width(f32::INFINITY));
            }
        }
        if !self.error.is_empty() {
            ui.colored_label(Color32::from_rgb(190, 40, 40), &self.error);
        }
        ui.add_space(4.0);
        let save = egui::Button::new(RichText::new(tr!("Kaydet")).size(16.0).color(Color32::WHITE))
            .fill(Color32::from_rgb(30, 110, 190))
            .min_size(vec2(ui.available_width(), 36.0));
        if !ui.vertical_centered(|ui| ui.add(save).clicked()).inner {
            return None;
        }
        if self.ask_account && self.chosen.is_none() {
            self.error = tr!("Listeden bir hesap seçin.").into();
            return None;
        }
        self.error.clear();
        Some(Answer { name: kilitx_common::protocol::clean_name(&self.name), account: self.chosen.clone().flatten() })
    }
}

/// Yanıtı uygular; hata penceredeki forma yazılır ve yeniden denenebilir.
type Apply = Box<dyn FnMut(&Answer, &str) -> Result<(), String>>;

struct App {
    form: Form,
    apply: Apply,
    done: Arc<Mutex<bool>>,
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        egui::CentralPanel::default().frame(egui::Frame::central_panel(&ctx.style()).inner_margin(18.0)).show(ctx, |ui| {
            if let Some(answer) = self.form.show(ui) {
                match (self.apply)(&answer, &self.form.password) {
                    Ok(()) => {
                        *self.done.lock().unwrap_or_else(|e| e.into_inner()) = true;
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                    Err(e) => self.form.error = e,
                }
            }
        });
    }
}

/// Dönen: yanıtlandı mı; pencere açılamadıysa hata.
fn window(form: Form, apply: Apply) -> Result<bool, String> {
    let height = 90.0 + if form.ask_name { 90.0 } else { 0.0 } + if form.ask_account { 270.0 } else { 0.0 };
    let vb = egui::ViewportBuilder::default()
        .with_title(tr!("KilitX kurulumu"))
        .with_icon(crate::app_icon())
        .with_inner_size([460.0, height])
        .with_always_on_top();
    let done = Arc::new(Mutex::new(false));
    let shared = done.clone();
    kilitx_common::pencere::run(
        "KilitX Kurulum",
        eframe::NativeOptions { viewport: vb, centered: true, ..Default::default() },
        Box::new(move |cc| {
            cc.egui_ctx.set_visuals(egui::Visuals::light());
            Ok(Box::new(App { form, apply, done: shared }))
        }),
    )
    .map_err(|e| e.to_string())?;
    let answered = *done.lock().unwrap_or_else(|e| e.into_inner());
    Ok(answered)
}

pub fn run(args: &[String]) {
    let has = |w: &str| args.iter().any(|a| a == w);
    let (ask_name, ask_account) = (has("ad"), has("hesap"));
    #[cfg(windows)]
    {
        // Oturum 0 (uzaktan dağıtım, SYSTEM): pencereyi kimse göremez, kurulum beklemede kalırdı.
        if !crate::otomatik_giris::can_ask() {
            std::process::exit(1);
        }
        let form = Form { ask_name, ask_account, ask_password: true, accounts: crate::otomatik_giris::accounts(), ..Default::default() };
        let apply: Apply = Box::new(move |a, password| {
            if let Some(user) = &a.account {
                crate::otomatik_giris::enable(user, password).map_err(|e| tr!("Otomatik giriş ayarlanamadı: {hata}", hata = e))?;
            }
            kilitx_common::kurulum::save_name(&a.name).map_err(|e| tr!("Bilgisayarın adı kaydedilemedi: {hata}", hata = e))
        });
        let ok = window(form, apply).unwrap_or_else(|_| crate::otomatik_giris::ask(ask_name, ask_account));
        std::process::exit(if ok { 0 } else { 1 });
    }
    #[cfg(not(windows))]
    {
        let value = |w: &str| args.iter().position(|a| a == w).and_then(|i| args.get(i + 1)).cloned().unwrap_or_default();
        let accounts: Vec<String> = value("--hesaplar").lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect();
        let chosen = Some(value("--secili")).filter(|s| accounts.contains(s)).map(Some);
        let form = Form { ask_name, ask_account, accounts, chosen, ..Default::default() };
        let apply: Apply = Box::new(move |a, _| {
            println!("ad={}", a.name);
            if ask_account {
                println!("hesap={}", a.account.as_deref().unwrap_or("-"));
            }
            Ok(())
        });
        match window(form, apply) {
            Ok(true) => {}
            Ok(false) => std::process::exit(1),
            Err(e) => {
                eprintln!("{e}");
                std::process::exit(3);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Formu bir kez çizer; `at` verilirse oraya tıklar. Dönen: yanıt ve içeriğin alt sınırı.
    fn draw(ctx: &egui::Context, f: &mut Form, at: Option<egui::Pos2>) -> (Option<Answer>, f32) {
        let mut out = None;
        let mut bottom = 0.0;
        let mut steps = vec![vec![], vec![]];
        if let Some(pos) = at {
            let b = |pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
            steps = vec![vec![], vec![egui::Event::PointerMoved(pos)], vec![b(true)], vec![b(false)]];
        }
        for events in steps {
            let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(460.0, 450.0))), events, ..Default::default() };
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().frame(egui::Frame::default().inner_margin(18.0)).show(ctx, |ui| {
                    out = out.take().or(f.show(ui));
                    bottom = ui.cursor().top() - 8.0;
                });
            });
        }
        (out, bottom)
    }

    #[test]
    fn account_must_be_chosen() {
        let ctx = egui::Context::default();
        let mut f = Form {
            ask_name: true,
            ask_account: true,
            ask_password: true,
            accounts: (0..12).map(|i| format!("ogrenci{i}")).collect(),
            name: " Tahta 10-A ".into(),
            ..Default::default()
        };
        let save = |ctx: &egui::Context, f: &mut Form| {
            let bottom = draw(ctx, f, None).1;
            // Çok hesapta da düğme pencerenin içinde kalır.
            assert!(bottom <= 432.0, "{bottom}");
            draw(ctx, f, Some(egui::pos2(230.0, bottom - 18.0))).0
        };
        assert_eq!(save(&ctx, &mut f), None);
        assert!(!f.error.is_empty());
        f.chosen = Some(Some("ogrenci1".into()));
        assert_eq!(save(&ctx, &mut f), Some(Answer { name: "Tahta 10-A".into(), account: Some("ogrenci1".into()) }));
        f.chosen = Some(None);
        assert_eq!(save(&ctx, &mut f).unwrap().account, None);
    }
}
