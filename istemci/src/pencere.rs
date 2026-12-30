//! Öğrenci bilgisayarındaki KilitX penceresi: kilitleme ve gelen dosyalar.
//! Çalıştırma: kilitx-istemci pencere
//!
//! Öğrenci bilgisayarından dosya gönderilemez (bilerek): zararlı yazılım öğretmen bilgisayarına ya da
//! diğer bilgisayarlara bu yolla taşınmasın.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use eframe::egui::{self, vec2, Color32, RichText};
use kilitx_common::net::{connect, read_frame, write_frame};
use kilitx_common::tr;
use kilitx_common::util::{open_path, user_dir};
use kilitx_common::{LOCAL_CTRL_PORT, VERSION};

use crate::eklentiler::{self, Eklenti};
use crate::ipc::{CtrlReq, CtrlResp};

struct ClientApp {
    info: Result<CtrlResp, String>,
    lock_error: Option<String>,
    eklentiler: Option<EklentiListesi>,
}

/// Yönetici onayı beklenen kurma / silme işleminin sonucu (`None`: sürüyor)
type Islem = Arc<Mutex<Option<Result<(), String>>>>;

/// "🧩 Eklentiler" bölümü. Kurma ve silme yönetici onayı ister: öğrenci eklenti ekleyemez, silemez.
struct EklentiListesi {
    iyi: Vec<Eklenti>,
    kotu: Vec<String>,
    /// Panelden bu bilgisayarda kapatılanlar
    kapali: std::collections::BTreeSet<String>,
    islem: Option<Islem>,
    /// Silinmesi sorulan eklenti
    silinecek: Option<String>,
    hata: Option<String>,
}

impl EklentiListesi {
    fn oku() -> Self {
        let (iyi, kotu) = eklentiler::tara(&eklentiler::kok());
        // Yan etkisiz okuma: `ClientConfig::load` eksik kimlikte dosya yazar.
        let kapali = kilitx_common::util::load_json::<crate::config::ClientConfig>(&crate::config::ClientConfig::path())
            .and_then(|c| c.bundle)
            .map(|b| b.ozel.kapali_eklentiler)
            .unwrap_or_default();
        Self { iyi, kotu, kapali, islem: None, silinecek: None, hata: None }
    }

    fn baslat(&mut self, ctx: &egui::Context, islem: &'static str, hedef: String) {
        let sonuc: Islem = Default::default();
        self.islem = Some(sonuc.clone());
        self.hata = None;
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let r = eklentiler::yonetici_calistir(islem, &hedef);
            *sonuc.lock().unwrap_or_else(|e| e.into_inner()) = Some(r);
            ctx.request_repaint();
        });
    }

    fn ui(&mut self, ui: &mut egui::Ui) {
        let biten = self.islem.as_ref().and_then(|i| i.lock().unwrap_or_else(|e| e.into_inner()).take());
        if let Some(r) = biten {
            *self = Self { hata: r.err(), ..Self::oku() };
        }
        let bos = self.islem.is_none();
        let mut istek: Option<(&'static str, String)> = None;
        egui::ScrollArea::vertical().max_height(190.0).auto_shrink([false, true]).show(ui, |ui| {
            if self.iyi.is_empty() && self.kotu.is_empty() {
                ui.weak(tr!("Kurulu eklenti yok."));
            }
            for e in &self.iyi {
                let id = &e.tanim.id;
                ui.horizontal(|ui| {
                    ui.strong(e.baslik());
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if self.silinecek.as_ref() == Some(id) {
                            if ui.button(tr!("Vazgeç")).clicked() {
                                self.silinecek = None;
                            }
                            if ui.add_enabled(bos, egui::Button::new(tr!("Evet, sil"))).clicked() {
                                istek = Some(("eklenti-sil", id.clone()));
                            }
                        } else if ui.add_enabled(bos, egui::Button::new(tr!("🗑 Sil"))).clicked() {
                            self.silinecek = Some(id.clone());
                        }
                    });
                });
                if self.kapali.contains(id) {
                    ui.colored_label(Color32::from_rgb(170, 110, 0), tr!("Yönetim panelinden kapatıldı; çalışmıyor."));
                }
                if !e.tanim.aciklama.is_empty() {
                    ui.weak(&e.tanim.aciklama);
                }
            }
            for h in &self.kotu {
                ui.colored_label(Color32::from_rgb(190, 40, 40), tr!("Yüklenemedi: {hata}", hata = h));
            }
        });
        let yukle = ui.add_enabled(bos, egui::Button::new(tr!("➕ Eklenti yükle…")));
        if yukle.on_hover_text(tr!("Eklentinin eklenti.json dosyasını ya da tek başına bir programı seçin. Yönetici onayı istenir.")).clicked() {
            let sec = rfd::FileDialog::new().set_title(tr!("Eklenti seçin"));
            #[cfg(windows)]
            let sec = sec.add_filter(tr!("Eklenti"), &["json", "exe"]);
            if let Some(p) = sec.pick_file() {
                istek = Some(("eklenti-kur", p.to_string_lossy().into_owned()));
            }
        }
        if !bos {
            ui.weak(tr!("Yönetici onayı bekleniyor…"));
        }
        if let Some(h) = &self.hata {
            ui.colored_label(Color32::from_rgb(190, 40, 40), h);
        }
        if let Some((islem, hedef)) = istek {
            self.silinecek = None;
            self.baslat(ui.ctx(), islem, hedef);
        }
    }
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
    show(ClientApp { info: ask(CtrlReq::Info), lock_error: None, eklentiler: None });
}

/// `kilitx-istemci kilitle`: sormadan kilitler. Pencere yalnızca kilitlenemezse, nedenini göstermek için açılır.
pub fn run_lock() {
    let (info, lock_error) = lock_now();
    if lock_error.is_some() {
        show(ClientApp { info, lock_error, eklentiler: None });
    }
}

fn show(app: ClientApp) {
    let options = eframe::NativeOptions {
        viewport: crate::off_taskbar(egui::ViewportBuilder::default())
            .with_title("KilitX")
            .with_icon(crate::app_icon())
            .with_app_id("kilitx-gonder")
            .with_inner_size([420.0, 320.0]),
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
        if ui.add(egui::Button::new(text(tr!("🧩 Eklentiler"))).min_size(size)).clicked() {
            self.eklentiler = if self.eklentiler.is_some() { None } else { Some(EklentiListesi::oku()) };
            let yukseklik = if self.eklentiler.is_some() { 580.0 } else { 320.0 };
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::InnerSize(vec2(420.0, yukseklik)));
        }
        if let Some(e) = &mut self.eklentiler {
            e.ui(ui);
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
