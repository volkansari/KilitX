#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
//! KilitX - Yönetim paneli (öğretmen bilgisayarı)

mod android;
mod app;
mod bulut;
mod console;
mod drive;
mod eklenti;
mod html_editor;
mod http;
mod qr_resim;
mod tablo;
mod media;
mod net;
mod onizleme;
mod oynat;
mod state;
mod update;
mod widgets;
mod win_announce;
mod web_yayin;
mod win_bilgisayar;
mod win_bulut;
mod win_clientupdate;
mod win_control;
mod win_desktop;
mod win_drive;
mod win_eklenti;
mod win_otomatik;
mod win_terminal;
mod win_uygulama;
mod yetki;
mod win_keys;
mod win_login;
mod win_metin;
mod win_notify;
mod win_oynat;
mod win_school;
mod win_sinav;
mod win_settings;
mod win_setup;
mod win_transfer;
mod win_yerel_eklenti;
mod yerel_eklenti;
mod ziller;

use eframe::egui;

/// Geliştirme önizlemesi (yalnızca debug derlemede; sürümde derlenmez): `KILITX_PANEL_ONIZLEME=duyuru|liste|toplu|qr`
/// ya da örnek bilgisayarlarla `ana|drive|guncelle|kontrol|transfer|oynat|medya|bulut|masaustu|bilgisayarlar`.
/// Ağ başlatılmaz, giriş atlanır ve istenen pencere örnek verilerle açılır. `KILITX_DATA` ile boş bir
/// veri klasörü verilmelidir; örnek veriler oraya yazılır.
pub fn preview() -> Option<String> {
    if cfg!(debug_assertions) {
        std::env::var("KILITX_PANEL_ONIZLEME").ok()
    } else {
        None
    }
}

fn main() {
    let shared = state::Shared::load();
    kilitx_common::i18n::set_language(&state::lock(&shared).data.settings.dil);

    // Unutulan panel şifresi: bir sonraki açılışta yeni şifre belirlenir.
    if std::env::args().any(|a| a == "--sifre-sifirla") {
        let mut s = state::lock(&shared);
        s.data.admin_password.clear();
        s.data.auto_login = false;
        s.save();
        println!("{}", kilitx_common::tr!("Yönetim paneli şifresi silindi. Panel bir sonraki açılışta yeni şifre belirlemenizi ister."));
        return;
    }

    if std::env::args().any(|a| a == "--konsol" || a == "--headless") {
        state::lock(&shared).echo_log = true;
        net::start(shared.clone());
        drive::start(shared.clone());
        bulut::start(shared.clone());
        console::run(shared);
        return;
    }

    // Geliştirme önizlemesinde (ekran görüntüleri) ağ başlatılmaz: okul ağındaki bilgisayarlar bu panele bağlanmasın.
    if preview().is_none() {
        kilitx_common::util::set_user_folder(&state::lock(&shared).data.settings.user_folder);
        net::start(shared.clone());
        drive::start(shared.clone());
        bulut::start(shared.clone());
    }
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(kilitx_common::tr!("KilitX - Yönetim"))
            .with_icon(crate::app_icon())
            .with_inner_size([1280.0, 800.0])
            .with_min_inner_size([900.0, 560.0]),
        ..Default::default()
    };
    if let Err(e) = kilitx_common::pencere::run(
        "KilitX - Yönetim",
        options,
        Box::new(move |cc| {
            kilitx_common::html_view::install_fonts(&cc.egui_ctx);
            Ok(Box::new(app::App::new(cc, shared)))
        }),
    ) {
        eprintln!("{}", kilitx_common::tr!("Arayüz başlatılamadı: {hata}", hata = e));
        eprintln!("{}", kilitx_common::tr!("Grafik arayüz olmadan çalıştırmak için: kilitx-yonetim --konsol"));
    }
}

/// Pencerelerin ve görev çubuğunun simgesi (KilitX penguen simgesi).
pub fn app_icon() -> std::sync::Arc<eframe::egui::IconData> {
    let (rgba, width, height) = kilitx_common::ikon::rgba().unwrap_or_default();
    std::sync::Arc::new(eframe::egui::IconData { rgba, width, height })
}
