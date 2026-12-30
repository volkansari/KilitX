#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
//! KilitX - Öğrenci bilgisayarı istemcisi
//!
//! Kullanım:
//!   kilitx-istemci                       arka plan ajanını başlatır (sunucuyu otomatik bulur)
//!   kilitx-istemci --sunucu 192.168.1.10 sunucu adresini belirler (kaydedilir)
//!   kilitx-istemci --grup 10-A           bu bilgisayarın grubunu belirler (kaydedilir)
//!   kilitx-istemci pencere               KilitX penceresi (eski kısayollardaki "gonder" de bunu açar)
//!   kilitx-istemci kilitle               bilgisayarı hemen kilitler
//!   kilitx-istemci dosyalar              KilitX klasörünü (Gelen, Drive) açar
//!   kilitx-istemci kur | kaldir          oturum açılışında otomatik başlatmayı ekler/kaldırır

mod agent;
mod anons;
#[cfg(windows)]
mod bekci;
mod config;
mod drive_sync;
mod eklentiler;
mod geri_sayim;
mod guc;
mod input;
mod ipc;
mod kurulum_sor;
mod lesson_timer;
mod lock_ui;
mod media_player;
mod media_sync;
mod otomatik_giris;
mod oturum;
mod muzik;
mod oynatici;
mod pencere;
mod platform;
mod popup;
mod servis;
mod servis_drive;
mod servis_eklenti;
mod ses;
mod ses_kes;
mod terminal;
#[cfg(not(target_os = "macos"))]
mod tray;
mod ust_katman;
mod uyandirma;
mod uygulama;
mod yayin;
mod youtube;
mod zil_sync;

const HELP: &str = kilitx_common::tr_noop!("KilitX İstemci

Kullanım:
  kilitx-istemci                         arka plan ajanını başlatır
  kilitx-istemci --sunucu <adres>        yönetim bilgisayarının adresi (boş: ağda otomatik bul)
  kilitx-istemci --grup <ad>             bu bilgisayarın sınıfı/grubu
  kilitx-istemci pencere                 KilitX penceresini açar
  kilitx-istemci kilitle                 bilgisayarı hemen kilitler
  kilitx-istemci dosyalar                KilitX klasörünü (Gelen, Drive) açar
  kilitx-istemci kur                     oturum açılışında otomatik başlat (yönetici: tüm kullanıcılar için)
  kilitx-istemci kaldir                  otomatik başlatmayı kaldır
  kilitx-istemci eklenti-kur <yol>       eklenti klasörünü ya da programı kurar (yönetici)
  kilitx-istemci eklenti-sil <kimlik>    eklentiyi siler (yönetici)
  kilitx-istemci eklenti-liste           kurulu eklentiler ve eklenti klasörü
  kilitx-istemci servis                  KilitX servisi (yönetici yetkisiyle; kurulum ayarlar)
  kilitx-istemci anahtar-yukle <dosya>   kurulum paketindeki anahtarlar.lkp'u servise aktarır (yönetici)
  kilitx-istemci panel-sifirla           sabitlenmiş yönetim paneli anahtarını siler (panel taşındıysa)
  kilitx-istemci otomatik-giris-kur <kullanıcı>  Windows şifre sormadan bu hesapla açılsın (yönetici;
                                         şifre KILITX_OTOMATIK_GIRIS_SIFRE ortam değişkeninden)
  kilitx-istemci otomatik-giris-kaldir   otomatik girişi kapatır");

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    // Arayüz dili: panelin gönderdiği ayar (boşsa işletim sisteminin dili).
    // (Yan etkisiz okuma: `ClientConfig::load` eksik kimlikte dosya yazar.)
    let dil = kilitx_common::util::load_json::<config::ClientConfig>(&config::ClientConfig::path())
        .map(|c| c.settings().dil)
        .unwrap_or_default();
    kilitx_common::i18n::set_language(&dil);
    match args.first().map(String::as_str) {
        Some("lock-ui") => {
            #[cfg(windows)]
            bekci::kendini_koru();
            lock_ui::run()
        }
        Some("popup") => popup::run(),
        Some("sayac") => lesson_timer::run(),
        Some("geri-sayim") => geri_sayim::run(&args[1..]),
        Some("oynatici") => oynatici::run(),
        // "gonder": 1.19 ve öncesinin kısayolları. Öğrenci bilgisayarından dosya gönderilemez.
        Some("pencere") | Some("gonder") | Some("send") => pencere::run(),
        Some("kilitle") => pencere::run_lock(),
        Some("dosyalar") => kilitx_common::util::open_path(&kilitx_common::util::user_dir()),
        Some("kur") | Some("install") => platform::install_autostart(),
        Some("kaldir") | Some("uninstall") => platform::uninstall_autostart(),
        Some("servis") => servis::run(),
        Some("servis-kur") => servis::install_task(),
        Some("servis-kaldir") => servis::uninstall_task(),
        Some("anahtar-yukle") => servis::import_package(&args[1..]),
        Some("panel-sifirla") => servis::reset_panel(),
        Some("otomatik-giris-kur") => otomatik_giris::install(&args[1..]),
        Some("kurulum-adi") => {
            if let Err(e) = kilitx_common::kurulum::save_name(&args[1..].join(" ")) {
                eprintln!("{e}");
                std::process::exit(1);
            }
        }
        Some(islem @ ("eklenti-kur" | "eklenti-sil" | "eklenti-liste")) => eklentiler::komut_satiri(islem, &args[1..]),
        Some("kurulum-sor") => kurulum_sor::run(&args[1..]),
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
            #[cfg(windows)]
            if !bekci::kendini_koru() {
                eprintln!("[kilitx-istemci] İstemci sonlandırmaya karşı korunamadı");
            }
            agent::run(server, group);
        }
    }
}

/// İstemcinin pencereleri görev çubuğunda görünmez; program bildirim alanındaki simgesinden kullanılır.
/// Linux'ta `with_taskbar` etkisizdir: pencere yöneticileri (Cinnamon dahil) "Utility" türünü çubukta göstermez.
pub fn off_taskbar(vb: eframe::egui::ViewportBuilder) -> eframe::egui::ViewportBuilder {
    vb.with_taskbar(false).with_window_type(eframe::egui::X11WindowType::Utility)
}

/// Pencerelerin ve görev çubuğunun simgesi (KilitX penguen simgesi).
pub fn app_icon() -> std::sync::Arc<eframe::egui::IconData> {
    let (rgba, width, height) = kilitx_common::ikon::rgba().unwrap_or_default();
    std::sync::Arc::new(eframe::egui::IconData { rgba, width, height })
}
