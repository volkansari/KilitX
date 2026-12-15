//! Öğrencinin başka bir öğrenciye veya öğretmene dosya gönderdiği pencere.
//! Çalıştırma: lab-istemci gonder

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use eframe::egui::{self, Align, Color32, Layout, RichText};
use kilitx_common::net::{connect, read_frame, write_frame};
use kilitx_common::tr;
use kilitx_common::transfer::send_file;
use kilitx_common::util::{drive_dir, human_size, incoming_dir, open_path};
use kilitx_common::{CLIENT_FILE_PORT, LOCAL_CTRL_PORT, VERSION};

use crate::ipc::{CtrlReq, CtrlResp};

#[derive(Default)]
struct Progress {
    running: bool,
    current: String,
    sent: u64,
    total: u64,
    results: Vec<(String, Result<(), String>)>,
}

struct TransferApp {
    info: Result<CtrlResp, String>,
    selected: Option<String>,
    files: Vec<PathBuf>,
    progress: Arc<Mutex<Progress>>,
    /// "Kilitle" onay penceresi açık
    confirm_lock: bool,
    lock_error: Option<String>,
    about: bool,
    /// Yalnızca kilitleme onayı gösterilir; yanıt verilince pencere kapanır.
    lock_only: bool,
}

/// Ajana yerel kontrol portundan istek gönderir.
fn ask(req: CtrlReq) -> Result<CtrlResp, String> {
    let mut s = connect(&format!("127.0.0.1:{LOCAL_CTRL_PORT}"), LOCAL_CTRL_PORT, Duration::from_secs(2))
        .map_err(|_| tr!("KilitX istemcisi çalışmıyor. Önce lab-istemci programını başlatın.").to_string())?;
    let _ = s.set_read_timeout(Some(Duration::from_secs(5)));
    write_frame(&mut s, &req).map_err(|e| e.to_string())?;
    read_frame(&mut s).map_err(|e| e.to_string())
}

fn fetch() -> Result<CtrlResp, String> {
    ask(CtrlReq::Peers)
}

pub fn run(files: Vec<PathBuf>) {
    show(files, false);
}

/// Yalnızca "Bilgisayarı kilitle" onayı (bildirim alanı ve görev çubuğu menüsündeki "Kilitle").
pub fn run_lock() {
    show(Vec::new(), true);
}

fn show(files: Vec<PathBuf>, lock_only: bool) {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(tr!("KilitX İstemci"))
            .with_icon(crate::app_icon())
            // Linux: görev çubuğu pencereyi bu adla lab-kilit-gonder.desktop'a bağlar; sağ tık
            // menüsündeki Kilitle / Dosyalar oradan gelir.
            .with_app_id("lab-kilit-gonder")
            .with_inner_size(if lock_only { [520.0, 200.0] } else { [560.0, 620.0] }),
        centered: true,
        ..Default::default()
    };
    let _ = eframe::run_native(
        "KilitX İstemci",
        options,
        Box::new(move |cc| {
            cc.egui_ctx.set_visuals(egui::Visuals::light());
            let files = files.into_iter().filter(|p| p.is_file()).collect();
            Ok(Box::new(TransferApp {
                info: fetch(),
                selected: None,
                files,
                progress: Default::default(),
                confirm_lock: lock_only,
                lock_error: None,
                about: false,
                lock_only,
            }))
        }),
    );
}

impl TransferApp {
    /// Üst menü: Kilitle, Dosyalarım ve Hakkında.
    fn menu(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::top("menu").show(ctx, |ui| {
            egui::menu::bar(ui, |ui| {
                let can_lock = self.info.as_ref().is_ok_and(|i| i.can_lock);
                let btn = ui
                    .add_enabled(can_lock, egui::Button::new(tr!("🔒 Kilitle")))
                    .on_hover_text(tr!("Bu bilgisayarı kilitler. Kilidi öğretmen açar."))
                    .on_disabled_hover_text(
                        tr!("Yönetim paneline bağlı değilken kilitlenemez: kilidi açacak bir yol (panel, mobil kod veya USB anahtar) yok."),
                    );
                if btn.clicked() {
                    self.confirm_lock = true;
                    self.lock_error = None;
                }
                ui.menu_button(tr!("📂 Dosyalarım"), |ui| {
                    if ui
                        .button(tr!("📥 Gelen dosyalar"))
                        .on_hover_text(tr!("Öğretmenin ve arkadaşlarınızın bu bilgisayara gönderdiği dosyalar"))
                        .clicked()
                    {
                        open_path(&incoming_dir());
                        ui.close_menu();
                    }
                    if ui
                        .button(tr!("☁ Sınıf klasörleri (Drive)"))
                        .on_hover_text(tr!("Öğretmenin Google Drive'dan ya da telefondan sınıfa gönderdiği dosyalar"))
                        .clicked()
                    {
                        open_path(&drive_dir());
                        ui.close_menu();
                    }
                    ui.separator();
                    if ui.button(tr!("🗂 Tüm KilitX dosyaları")).clicked() {
                        if let Some(dir) = incoming_dir().parent() {
                            open_path(dir);
                        }
                        ui.close_menu();
                    }
                });
                if ui.button(tr!("❓ Hakkında")).clicked() {
                    self.about = true;
                }
            });
        });
    }

    fn lock_dialog(&mut self, ctx: &egui::Context) {
        if !self.confirm_lock {
            return;
        }
        egui::Window::new(tr!("Bilgisayarı kilitle"))
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .show(ctx, |ui| {
                ui.label(RichText::new(tr!("Bu bilgisayar kilitlensin mi?")).size(16.0).strong());
                ui.label(tr!("Kilidi öğretmen açar: yönetim panelinden, telefondaki 5 haneli kodla veya USB anahtarla."));
                if let Some(e) = &self.lock_error {
                    ui.colored_label(Color32::RED, e);
                }
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    let lock_btn = egui::Button::new(RichText::new(tr!("🔒 Kilitle")).color(Color32::WHITE)).fill(Color32::from_rgb(200, 55, 55));
                    if ui.add(lock_btn).clicked() {
                        match ask(CtrlReq::Lock) {
                            Ok(resp) if resp.can_lock => {
                                self.info = Ok(resp);
                                self.confirm_lock = false;
                            }
                            Ok(resp) => {
                                self.info = Ok(resp);
                                self.lock_error = Some(tr!("Yönetim paneline bağlantı yok; kilitlenmedi.").into());
                            }
                            Err(e) => self.lock_error = Some(e),
                        }
                    }
                    if ui.button(tr!("Vazgeç")).clicked() {
                        self.confirm_lock = false;
                    }
                });
            });
    }

    fn about_dialog(&mut self, ctx: &egui::Context) {
        if !self.about {
            return;
        }
        let info = self.info.as_ref().ok().cloned();
        let mut open = true;
        egui::Window::new(tr!("Hakkında"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .show(ctx, |ui| {
                ui.vertical_centered(|ui| {
                    ui.label(RichText::new("🔒").size(48.0).color(Color32::from_rgb(30, 120, 200)));
                    ui.heading(tr!("KilitX İstemci  v{surum}", surum = VERSION));
                    ui.label(tr!("Bilgisayar laboratuvarı kilit ve yönetim sistemi"));
                    ui.label(tr!("Rust + egui ile yazılmıştır."));
                    ui.label(tr!("Volkan Sarı tarafından yapay zekâ desteğiyle geliştirildi."));
                    ui.label(tr!("MIT lisansıyla dağıtılır."));
                });
                ui.separator();
                egui::Grid::new("about").num_columns(2).show(ui, |ui| {
                    ui.label(tr!("Bilgisayar:"));
                    ui.label(info.as_ref().map(|i| i.hostname.clone()).unwrap_or_else(|| "-".into()));
                    ui.end_row();
                    ui.label(tr!("Grup:"));
                    ui.label(info.as_ref().map(|i| i.group.clone()).filter(|g| !g.is_empty()).unwrap_or_else(|| "-".into()));
                    ui.end_row();
                    ui.label(tr!("Yönetim bilgisayarı:"));
                    ui.label(match &info {
                        Some(i) if i.connected => tr!("{sunucu} (bağlı)", sunucu = i.server),
                        Some(i) if !i.server.is_empty() => tr!("{sunucu} (bağlı değil)", sunucu = i.server),
                        Some(_) => tr!("Ağda aranıyor (bağlı değil)").into(),
                        None => tr!("İstemci çalışmıyor").into(),
                    });
                    ui.end_row();
                    ui.label(tr!("Dosya portu:"));
                    ui.label(format!("TCP {CLIENT_FILE_PORT}"));
                    ui.end_row();
                    ui.label(tr!("Gelen dosyalar:"));
                    ui.label(incoming_dir().display().to_string());
                    ui.end_row();
                });
                if ui.button(tr!("📥 Gelen dosyalar klasörünü aç")).clicked() {
                    open_path(&incoming_dir());
                }
            });
        self.about = open;
    }
}

impl eframe::App for TransferApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if self.lock_only {
            egui::CentralPanel::default().show(ctx, |_| {});
            self.lock_dialog(ctx);
            if !self.confirm_lock {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            return;
        }
        self.menu(ctx);
        self.lock_dialog(ctx);
        self.about_dialog(ctx);
        for f in ctx.input(|i| i.raw.dropped_files.clone()) {
            if let Some(p) = f.path {
                if p.is_file() && !self.files.contains(&p) {
                    self.files.push(p);
                }
            }
        }
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.heading(tr!("📤 Dosya Gönder"));
            ui.separator();
            let info = match &self.info {
                Ok(i) => i.clone(),
                Err(e) => {
                    ui.colored_label(Color32::RED, e);
                    if ui.button(tr!("🔄 Yeniden dene")).clicked() {
                        self.info = fetch();
                    }
                    return;
                }
            };
            if info.secret.is_empty() {
                ui.colored_label(Color32::from_rgb(200, 120, 0), tr!("Bu bilgisayar henüz yönetim paneline hiç bağlanmadı; dosya gönderilemez."));
            }
            ui.label(tr!("Gönderen: {ad}", ad = info.hostname));

            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new(tr!("Kime?")).strong());
                if ui.small_button(tr!("🔄 Yenile")).clicked() {
                    self.info = fetch();
                }
            });
            let peers: Vec<_> = info.peers.iter().filter(|p| p.is_teacher || info.allow_peer_transfer).cloned().collect();
            egui::Frame::group(ui.style()).show(ui, |ui| {
                ui.set_width(ui.available_width());
                egui::ScrollArea::vertical().id_salt("peers").max_height(200.0).show(ui, |ui| {
                    if peers.is_empty() {
                        ui.weak(if info.connected { tr!("Çevrimiçi bilgisayar yok.") } else { tr!("Sunucu bağlantısı yok.") });
                    }
                    for p in &peers {
                        let label = if p.is_teacher {
                            tr!("🏫 Öğretmen Bilgisayarı").to_string()
                        } else if p.group.is_empty() {
                            format!("🖥 {}", p.name)
                        } else {
                            format!("🖥 {}  ({})", p.name, p.group)
                        };
                        ui.radio_value(&mut self.selected, Some(p.id.clone()), label);
                    }
                });
            });
            if !info.allow_peer_transfer {
                ui.weak(tr!("Öğretmen, öğrenciler arası dosya gönderimini kapatmış; yalnızca öğretmene gönderebilirsiniz."));
            }

            ui.add_space(6.0);
            ui.label(RichText::new(tr!("Dosyalar")).strong());
            egui::Frame::group(ui.style()).show(ui, |ui| {
                ui.set_width(ui.available_width());
                if self.files.is_empty() {
                    ui.weak(tr!("Dosya seçin veya bu pencereye sürükleyip bırakın."));
                }
                let mut remove = None;
                for (i, f) in self.files.iter().enumerate() {
                    ui.horizontal(|ui| {
                        if ui.small_button("✖").clicked() {
                            remove = Some(i);
                        }
                        let size = std::fs::metadata(f).map(|m| human_size(m.len())).unwrap_or_default();
                        ui.label(format!("📄 {} ({size})", f.file_name().unwrap_or_default().to_string_lossy()));
                    });
                }
                if let Some(i) = remove {
                    self.files.remove(i);
                }
                if ui.button(tr!("📂 Dosya Seç")).clicked() {
                    if let Some(paths) = rfd::FileDialog::new().pick_files() {
                        for p in paths {
                            if !self.files.contains(&p) {
                                self.files.push(p);
                            }
                        }
                    }
                }
            });

            let running = self.progress.lock().unwrap().running;
            let target = self.selected.as_ref().and_then(|id| peers.iter().find(|p| &p.id == id)).cloned();
            ui.add_space(8.0);
            let can = target.is_some() && !self.files.is_empty() && !running && !info.secret.is_empty();
            if ui.add_enabled(can, egui::Button::new(RichText::new(tr!("📤 Gönder")).size(16.0)).min_size(egui::vec2(140.0, 34.0))).clicked() {
                let target = target.unwrap();
                let files = std::mem::take(&mut self.files);
                let progress = self.progress.clone();
                let ctx2 = ctx.clone();
                let (secret, me) = (info.secret.clone(), info.hostname.clone());
                {
                    let mut p = progress.lock().unwrap();
                    p.running = true;
                    p.results.clear();
                }
                std::thread::spawn(move || {
                    for f in files {
                        let name = f.file_name().unwrap_or_default().to_string_lossy().to_string();
                        progress.lock().unwrap().current = name.clone();
                        let res = send_file(&target.addr, CLIENT_FILE_PORT, &secret, &me, &f, |sent, total| {
                            let mut p = progress.lock().unwrap();
                            p.sent = sent;
                            p.total = total;
                            ctx2.request_repaint();
                        });
                        progress.lock().unwrap().results.push((format!("{name}  ({})", target.name), res));
                        ctx2.request_repaint();
                    }
                    progress.lock().unwrap().running = false;
                    ctx2.request_repaint();
                });
            }

            let p = self.progress.lock().unwrap();
            if p.running {
                let frac = if p.total == 0 { 1.0 } else { p.sent as f32 / p.total as f32 };
                ui.label(tr!("Gönderiliyor: {dosya}", dosya = p.current));
                ui.add(egui::ProgressBar::new(frac).show_percentage());
            }
            for (name, r) in &p.results {
                match r {
                    Ok(()) => ui.colored_label(Color32::from_rgb(30, 140, 60), format!("✔ {name}")),
                    Err(e) => ui.colored_label(Color32::RED, format!("✖ {name}: {e}")),
                };
            }
            drop(p);

            ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
                if ui.button(tr!("📥 Gelen dosyalar klasörünü aç")).clicked() {
                    open_path(&incoming_dir());
                }
            });
        });
    }
}
