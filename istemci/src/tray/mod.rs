//! Bildirim alanı (sistem tepsisi) simgesi: KilitX'in çalıştığını gösterir. Üzerine gelince bağlantı
//! durumu görünür; sağ tıklama menüsünde "Kilitle", "Dosyalar", "Süre Sayacı" ve durum vardır. Öğrencinin programı kapatabileceği bir "Çıkış" seçeneği bilerek yoktur.
//!
//! Windows: `windows.rs` (Shell_NotifyIcon). Linux: `linux.rs` (StatusNotifierItem; Cinnamon, KDE, XFCE…).

#[cfg(all(unix, not(target_os = "macos")))]
mod linux;
#[cfg(windows)]
mod windows;

#[cfg(all(unix, not(target_os = "macos")))]
pub use linux::start;
#[cfg(windows)]
pub use windows::start;

use kilitx_common::tr;

/// Menüden (ya da simgeye tıklayarak) istenen iş. Sayısal değer menü kimliğidir (0 olamaz).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// Bilgisayarı hemen kilitle
    Lock = 1,
    /// KilitX klasörü: dosya transferiyle (Gelen) ve Drive'dan (Drive) gelenler
    Files = 2,
    /// Program hakkında bilgi (bilgisayar ve ağ bilgisi göstermez)
    Status = 3,
    /// KilitX penceresi (Linux'ta simgeye sol tıklama; menüde yoktur)
    #[cfg_attr(windows, allow(dead_code))]
    Window = 4,
    /// Geriye sayan süre sayacı
    Countdown = 5,
}

/// Simgenin davranışı (ajan sağlar).
pub struct Tray {
    /// Üzerine gelince görünen metin (Windows'ta en fazla 127 karakter)
    pub tooltip: Box<dyn Fn() -> String + Send + Sync>,
    /// "Kilitle" etkin mi (kilidi açacak bir yol varken)
    pub can_lock: Box<dyn Fn() -> bool + Send + Sync>,
    pub run: Box<dyn Fn(Action) + Send + Sync>,
}

/// Menü satırları: (iş, metin, etkin mi); `None` ayraçtır.
fn menu_items(can_lock: bool) -> [Option<(Action, &'static str, bool)>; 5] {
    [
        Some((Action::Lock, tr!("🔒 Kilitle"), can_lock)),
        Some((Action::Files, tr!("📂 Dosyalar"), true)),
        Some((Action::Countdown, tr!("⏳ Süre Sayacı"), true)),
        None,
        Some((Action::Status, tr!("ℹ KilitX durumu"), true)),
    ]
}

/// Menü kimliğinden iş.
fn action(id: i32) -> Option<Action> {
    menu_items(true).into_iter().flatten().map(|(a, ..)| a).find(|a| *a as i32 == id)
}
