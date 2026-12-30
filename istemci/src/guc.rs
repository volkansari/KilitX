//! Öğrenci bilgisayarında uyku modu ve ekran koruyucu kapalıdır: uyuyan bilgisayarda zil çalmaz, panelden
//! ulaşılamaz; ekran koruyucu Windows'un oturum açma ekranını getirir. Ekranı KilitX kilitler.
//!
//! - Uyku: kurulumda, bilgisayarın tamamı için (yönetici). Linux'ta kullanıcı ayarıdır.
//! - Ekran koruyucu: kullanıcı ayarıdır; istemci her oturumda kapatır.

#[cfg(not(windows))]
use std::process::Command;

/// Kurulum: uyku ve hazırda bekletme kapanır (prizde ve pilde). Ekranın kendisinin kararma süresine dokunulmaz.
#[cfg(windows)]
pub fn uykuyu_kapat() -> bool {
    ["standby-timeout-ac", "standby-timeout-dc", "hibernate-timeout-ac", "hibernate-timeout-dc"]
        .iter()
        .map(|a| crate::platform::hidden_status("powercfg", &["/change", a, "0"]))
        .fold(true, |tamam, bu| tamam && bu)
}

/// Bu kullanıcının ekran koruyucusunu ve ondan dönüşte şifre sorulmasını kapatır.
#[cfg(windows)]
pub fn oturumda() {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SystemParametersInfoW, SPIF_SENDCHANGE, SPIF_UPDATEINIFILE, SPI_SETSCREENSAVEACTIVE, SPI_SETSCREENSAVESECURE,
    };
    for islem in [SPI_SETSCREENSAVEACTIVE, SPI_SETSCREENSAVESECURE] {
        if unsafe { SystemParametersInfoW(islem, 0, std::ptr::null_mut(), SPIF_UPDATEINIFILE | SPIF_SENDCHANGE) } == 0 {
            eprintln!("[kilitx-istemci] Ekran koruyucu kapatılamadı (ayar {islem}); ağ ilkesiyle açılmış olabilir");
        }
    }
}

/// GNOME, Cinnamon ve MATE: ekran koruyucu ve uyku ayarları. Masaüstünde olmayan şema atlanır.
#[cfg(not(windows))]
pub fn oturumda() {
    const AYARLAR: [(&str, &str, &str); 12] = [
        ("org.cinnamon.desktop.session", "idle-delay", "0"),
        ("org.cinnamon.desktop.screensaver", "lock-enabled", "false"),
        ("org.cinnamon.settings-daemon.plugins.power", "sleep-inactive-ac-timeout", "0"),
        ("org.cinnamon.settings-daemon.plugins.power", "sleep-inactive-battery-timeout", "0"),
        ("org.gnome.desktop.session", "idle-delay", "0"),
        ("org.gnome.desktop.screensaver", "lock-enabled", "false"),
        ("org.gnome.settings-daemon.plugins.power", "sleep-inactive-ac-type", "nothing"),
        ("org.gnome.settings-daemon.plugins.power", "sleep-inactive-battery-type", "nothing"),
        ("org.mate.screensaver", "idle-activation-enabled", "false"),
        ("org.mate.screensaver", "lock-enabled", "false"),
        ("org.mate.power-manager", "sleep-computer-ac", "0"),
        ("org.mate.power-manager", "sleep-computer-battery", "0"),
    ];
    std::thread::spawn(|| {
        for (sema, anahtar, deger) in AYARLAR {
            // `output`: olmayan şemanın hata satırı günlüğü doldurmasın. gsettings yoksa hiçbiri yoktur.
            if Command::new("gsettings").args(["set", sema, anahtar, deger]).output().is_err() {
                return;
            }
        }
    });
}
