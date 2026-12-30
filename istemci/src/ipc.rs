//! Ajan ile alt süreçler (kilit ekranı, bildirim penceresi, KilitX penceresi)
//! arasındaki mesajlar.

use kilitx_common::models::*;
use serde::{Deserialize, Serialize};

/// Kilit ekranında gösterilecek her şey.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct LockScreenData {
    pub school: SchoolInfo,
    pub lessons: Vec<Lesson>,
    pub announcements: Vec<Announcement>,
    pub settings: Settings,
    pub keys: Vec<KeyEntry>,
    /// USB anahtarla açılabilir (yönetimden gelen ya da serviste saklanan USB anahtarları)
    #[serde(default)]
    pub has_usb: bool,
    pub hostname: String,
    pub group: String,
    pub connected: bool,
    /// Mobil kodla açma kullanılabilir (sunucuda mobil anahtar var).
    pub mobile_unlock: bool,
    /// Kilit ekranında sırayla tam ekran gösterilecek, önbelleğe inmiş resim ve videolar.
    #[serde(default)]
    pub media: Vec<LockMedia>,
    /// Tahta QR kodu (`kilitx_common::tahta`): telefon okutunca kodu gösterir, sınıfa dosya gönderir.
    #[serde(default)]
    pub qr: String,
    /// Süren sınav: kilit ekranının ortasında büyük "Sınav Saati" yazar, resim / video ve duyurular gösterilmez.
    #[serde(default)]
    pub exam: Option<LockExam>,
}

/// Kilit ekranında gösterilen sınav.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct LockExam {
    pub id: u64,
    pub title: String,
    /// Bitiş (yerel saat)
    pub end: chrono::NaiveDateTime,
    /// Durdurulduysa kalan süre (saniye)
    pub paused_remaining: Option<i64>,
    /// Sınav az önce bitti: "Sınavınız bitti" yazar (`end`: bittiği an)
    #[serde(default)]
    pub finished: bool,
}

/// Kilit ekranında gösterilecek, diskte hazır bir medya dosyası.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct LockMedia {
    pub path: std::path::PathBuf,
    pub kind: MediaKind,
    /// Resmin ekranda kalma süresi (saniye).
    pub seconds: u32,
    /// Videonun sesi çalınır.
    #[serde(default)]
    pub sound: bool,
    /// `path` bir dosya değil, akıtılan video adresi (http/https).
    #[serde(default)]
    pub stream: bool,
}

/// Ajan -> kilit ekranı (stdin üzerinden JSON satırları)
#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum LockIn {
    State(Box<LockScreenData>),
    /// `large_secs`: tam ekran ve büyük yazıyla, bu kadar saniye (yoksa küçük kutu, kapatılana kadar).
    AdminMessage { title: String, body: String, large_secs: Option<u32> },
    /// Mobil kod reddedildi (kabul edilirse ajan kilit ekranını kapatır).
    CodeRejected { message: String },
    /// Süren geri sayım (yoksa `None`)
    Countdown(Option<CountdownState>),
    /// Geri sayım bitti: animasyon gösterilir (sesi ajan çalar).
    CountdownFinished,
}

/// Geri sayımın durumu. Kalan süre gönderilir: süreçler kendi saatleriyle sayar.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct CountdownState {
    /// Toplam süre (saniye)
    pub total: u32,
    pub remaining_ms: u64,
}

/// Geri sayım komutu (kilit ekranı ya da sayaç penceresi -> ajan)
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub enum CountdownCmd {
    Start { secs: u32 },
    Stop,
}

/// Kilit ekranı -> ajan (stdout üzerinden JSON satırları)
#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum LockOut {
    /// Girilen 5 haneli mobil kod; ajan sunucuya doğrulatır.
    MobileCode { code: String },
    Countdown(CountdownCmd),
    /// Kilit ekranı açılamadı (ör. ekran kartı sürücüsü yok); ajan yönetime bildirir.
    Failed { error: String },
}

/// Bildirim / mesaj penceresi verisi (stdin üzerinden JSON).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PopupData {
    pub kind: String,
    pub title: String,
    pub body: String,
    pub size: Option<PopupSize>,
    pub require_approval: bool,
    /// Pencere bu kadar saniye sonra kendiliğinden kapanır.
    #[serde(default)]
    pub secs: Option<u32>,
}

/// KilitX penceresi -> ajan (127.0.0.1 yerel kontrol portu)
#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum CtrlReq {
    Info,
    /// Öğrenci bilgisayarı kendisi kilitler (penceredeki ya da bildirim alanındaki "Kilitle").
    Lock,
    /// Ekrandaki başka bir oturumun ajanı portları istiyor; bu oturum arka plandaysa bırakılır.
    Yield,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct CtrlResp {
    pub hostname: String,
    pub connected: bool,
    pub group: String,
    /// Bağlı olunan yönetim bilgisayarının adresi (bağlı değilse ayarlardaki adres)
    pub server: String,
    /// Kilitlenirse açılabilir mi? (Sunucuya bağlı veya USB anahtar kayıtlı.)
    pub can_lock: bool,
    /// Yanıtlayan ajanın oturumu (bkz. `oturum::key`)
    pub session: String,
}
