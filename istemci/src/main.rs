#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
//! KilitX - Öğrenci bilgisayarı istemcisi
//!
//! Kullanım:
//!   lab-istemci                       arka plan ajanını başlatır (sunucuyu otomatik bulur)
//!   lab-istemci --sunucu 192.168.1.10 sunucu adresini belirler (kaydedilir)
//!   lab-istemci --grup 10-A           bu bilgisayarın grubunu belirler (kaydedilir)
//!   lab-istemci gonder                dosya gönderme penceresi
//!   lab-istemci kilitle               bilgisayarı kilitler (onay sorar)
//!   lab-istemci dosyalar              gelen dosyalar klasörünü açar
//!   lab-istemci kur | kaldir          oturum açılışında otomatik başlatmayı ekler/kaldırır

mod agent;
mod config;
mod drive_sync;
mod input;
mod ipc;
mod lesson_timer;
mod lock_ui;
mod media_player;
mod media_sync;
mod otomatik_giris;
mod platform;
mod popup;
mod servis;
mod servis_drive;
mod transfer_ui;
#[cfg(not(target_os = "macos"))]
mod tray;
mod uyandirma;
mod yayin;

const HELP: &str = kilitx_common::tr_noop!("KilitX İstemci

Kullanım:
  lab-istemci                         arka plan ajanını başlatır
  lab-istemci --sunucu <adres>        yönetim bilgisayarının adresi (boş: ağda otomatik bul)
  lab-istemci --grup <ad>             bu bilgisayarın sınıfı/grubu
  lab-istemci gonder [dosyalar...]    dosya gönderme penceresini açar
  lab-istemci kilitle                 bilgisayarı kilitler (önce onay sorar)
  lab-istemci dosyalar                gelen dosyalar klasörünü açar
  lab-istemci kur                     oturum açılışında otomatik başlat
  lab-istemci kaldir                  otomatik başlatmayı kaldır
  lab-istemci servis                  KilitX servisi (yönetici yetkisiyle; kurulum ayarlar)
  lab-istemci anahtar-yukle <dosya>   kurulum paketindeki anahtarlar.lkp'u servise aktarır (yönetici)
  lab-istemci panel-sifirla           sabitlenmiş yönetim paneli anahtarını siler (panel taşındıysa)
  lab-istemci otomatik-giris-kur <kullanıcı>  Windows şifre sormadan bu hesapla açılsın (yönetici;
                                      şifre LABKILIT_OTOMATIK_GIRIS_SIFRE ortam değişkeninden)
  lab-istemci otomatik-giris-kaldir   otomatik girişi kapatır");

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    // Arayüz dili: panelin gönderdiği ayar (boşsa işletim sisteminin dili).
    // (Yan etkisiz okuma: `ClientConfig::load` eksik kimlikte dosya yazar.)
    let dil = kilitx_common::util::load_json::<config::ClientConfig>(&config::ClientConfig::path())
        .map(|c| c.settings().dil)
        .unwrap_or_default();
    kilitx_common::i18n::set_language(&dil);
    match args.first().map(String::as_str) {
        Some("lock-ui") => lock_ui::run(),
        Some("popup") => popup::run(),
        Some("sayac") => lesson_timer::run(),
        Some("gonder") | Some("send") => transfer_ui::run(args.iter().skip(1).map(std::path::PathBuf::from).collect()),
        Some("kilitle") => transfer_ui::run_lock(),
        Some("dosyalar") => kilitx_common::util::open_path(&kilitx_common::util::incoming_dir()),
        Some("kur") | Some("install") => platform::install_autostart(),
        Some("kaldir") | Some("uninstall") => platform::uninstall_autostart(),
        Some("servis") => servis::run(),
        Some("servis-kur") => servis::install_task(),
        Some("servis-kaldir") => servis::uninstall_task(),
        Some("anahtar-yukle") => servis::import_package(&args[1..]),
        Some("panel-sifirla") => servis::reset_panel(),
        Some("otomatik-giris-kur") => otomatik_giris::install(&args[1..]),
        Some("otomatik-giris-kaldir") => otomatik_giris::uninstall(),
        Some("-h") | Some("--help") | Some("yardim") => println!("{}", kilitx_common::i18n::t(HELP)),
        _ => {
            let mut server = None;
            let mut group = None;
            let mut it = args.iter();
            while let Some(a) = it.next() {
                match a.as_str() {
                    "--sunucu" | "--server" => server = it.next().cloned(),
                    "--grup" | "--group" => group = it.next().cloned(),
                    _ => {}
                }
            }
            agent::run(server, group);
        }
    }
}

/// Pencerelerin ve görev çubuğunun simgesi (KilitX penguen simgesi).
pub fn app_icon() -> std::sync::Arc<eframe::egui::IconData> {
    let (rgba, width, height) = kilitx_common::ikon::rgba().unwrap_or_default();
    std::sync::Arc::new(eframe::egui::IconData { rgba, width, height })
}
