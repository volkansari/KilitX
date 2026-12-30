//! Öğrenci bilgisayarındaki KilitX penceresi: kilitleme ve gelen dosyalar.
//! Çalıştırma: kilitx-istemci pencere
//!
//! Öğrenci bilgisayarından dosya gönderilemez (bilerek): zararlı yazılım öğretmen bilgisayarına ya da
//! diğer bilgisayarlara bu yolla taşınmasın.

use std::time::Duration;

use eframe::egui::{self, vec2, Color32, RichText};
use kilitx_common::net::{connect, read_frame, write_frame};
use kilitx_common::tr;
use kilitx_common::util::{open_path, user_dir};
use kilitx_common::{LOCAL_CTRL_PORT, VERSION};

use crate::ipc::{CtrlReq, CtrlResp};

struct ClientApp {
    info: Result<CtrlResp, String>,
    lock_error: Option<String>,
}

/// "Hakkında" metni (pencerenin altında ve bildirim alanındaki "KilitX durumu"nda).
pub fn about_text() -> String {
    [
        tr!("KilitX İstemci  v{surum}", surum = VERSION).as_str(),
        tr!("Bilgisayar laboratuvarı kilit ve yönetim sistemi"),
        tr!("Rust + egui ile yazılmıştır."),
        tr!("Volkan Sarı tarafından yapay zekâ desteğiyle geliştirildi."),
        tr!("MIT lisansıyla dağıtılır."),
    ]
    .join("\n")
}

/// Ajana yerel kontrol portundan istek gönderir.
fn ask(req: CtrlReq) -> Result<CtrlResp, String> {
    let mut s = connect(&format!("127.0.0.1:{LOCAL_CTRL_PORT}"), LOCAL_CTRL_PORT, Duration::from_secs(2))
        .map_err(|_| tr!("KilitX istemcisi çalışmıyor. Önce kilitx-istemci programını başlatın.").to_string())?;
    let _ = s.set_read_timeout(Some(Duration::from_secs(5)));
    write_frame(&mut s, &req).map_err(|e| e.to_string())?;
    read_frame(&mut s).map_err(|e| e.to_string())
}

/// Bilgisayarı hemen kilitler; kilitlenemezse nedenini döndürür.
fn lock_now() -> (Result<CtrlResp, String>, Option<String>) {
    match ask(CtrlReq::Lock) {
        Ok(r) if r.can_lock => (Ok(r), None),
        Ok(r) => (
            Ok(r),
            Some(tr!("Yönetim paneline bağlı değilken kilitlenemez: kilidi açacak bir yol (panel, mobil kod veya USB anahtar) yok.").into()),
        ),
        Err(e) => (Err(e.clone()), Some(e)),
    }
}

/// `kilitx-istemci pencere`
pub fn run() {
    show(ClientApp { info: ask(CtrlReq::Info), lock_error: None });
}

/// `kilitx-istemci kilitle`: sormadan kilitler. Pencere yalnızca kilitlenemezse, nedenini göstermek için açılır.
pub fn run_lock() {
    let (info, lock_error) = lock_now();
    if lock_error.is_some() {
        show(ClientApp { info, lock_error });
    }
}

fn show(app: ClientApp) {
    let options = eframe::NativeOptions {
        viewport: crate::off_taskbar(egui::ViewportBuilder::default())
            .with_title("KilitX")
            .with_icon(crate::app_icon())
            .with_app_id("kilitx-gonder")
            .with_inner_size([420.0, 270.0]),
        centered: true,
        ..Default::default()
    };
    let _ = kilitx_common::pencere::run(
        "KilitX",
        options,
        Box::new(move |cc| {
            cc.egui_ctx.set_visuals(egui::Visuals::light());
            Ok(Box::new(app))
        }),
    );
}

impl ClientApp {
    fn buttons(&mut self, ui: &mut egui::Ui) {
        let size = vec2(ui.available_width(), 40.0);
        let text = |t: &str| RichText::new(t).size(17.0);
        let can_lock = self.info.as_ref().is_ok_and(|i| i.can_lock);
        let lock_btn = egui::Button::new(text(tr!("🔒 Kilitle")).color(Color32::WHITE)).fill(Color32::from_rgb(200, 55, 55)).min_size(size);
        let r = ui
            .add_enabled(can_lock, lock_btn)
            .on_hover_text(tr!("Bu bilgisayarı kilitler. Kilidi öğretmen açar."))
            .on_disabled_hover_text(tr!("Yönetim paneline bağlı değilken kilitlenemez: kilidi açacak bir yol (panel, mobil kod veya USB anahtar) yok."));
        if r.clicked() {
            (self.info, self.lock_error) = lock_now();
        }
        if let Some(e) = &self.lock_error {
            ui.colored_label(Color32::from_rgb(190, 40, 40), e);
        }
        let files = egui::Button::new(text(tr!("📂 Dosyalar"))).min_size(size);
        if ui.add(files).on_hover_text(tr!("Öğretmenin dosya transferiyle, Google Drive'dan ya da telefondan gönderdiği dosyalar")).clicked() {
            open_path(&user_dir());
        }
    }
}

impl eframe::App for ClientApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        egui::TopBottomPanel::bottom("hakkinda").frame(egui::Frame::default().fill(ctx.style().visuals.panel_fill).inner_margin(12.0)).show(ctx, |ui| {
            ui.vertical_centered(|ui| ui.weak(about_text()));
        });
        egui::CentralPanel::default().frame(egui::Frame::central_panel(&ctx.style()).inner_margin(16.0)).show(ctx, |ui| {
            ui.spacing_mut().item_spacing.y = 8.0;
            self.buttons(ui);
        });
    }
}
