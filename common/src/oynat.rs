//! Kilit açıkken öğrenci bilgisayarlarında müzik / video oynatma: panel ve telefonun ortak mesajları.
//!
//! Panel `ToClient::Oynat` / `ToClient::Oynatici`, telefon `Komut::Oynat` / `Komut::Oynatici` gönderir.
//! Dosya panelin oynatma listesinden (yerel ağ, [`PLAY_FETCH_FOLDER`]) ya da telefonun buluta
//! yüklediği şifreli parçalardan gelir.

use serde::{Deserialize, Serialize};

/// İstemcilerin oynatılacak dosyayı panelden çekerken kullandığı klasör adı (`transfer::fetch_file`);
/// dosya adı yerine öğenin numarası istenir.
pub const PLAY_FETCH_FOLDER: &str = "__oynat__";

pub const AUDIO_EXT: &[&str] = &["mp3", "m4a", "aac", "wav", "ogg", "oga", "opus", "flac", "wma"];
pub const VIDEO_EXT: &[&str] = &["mp4", "m4v", "webm", "mkv", "avi", "mov", "mpg", "mpeg", "wmv", "ogv", "flv"];

fn has_ext(name: &str, list: &[&str]) -> bool {
    name.rsplit_once('.').is_some_and(|(_, e)| list.contains(&e.to_ascii_lowercase().as_str()))
}

pub fn is_audio(name: &str) -> bool {
    has_ext(name, AUDIO_EXT)
}

/// Oynatılabilen dosya mı (müzik ya da video)?
pub fn is_playable(name: &str) -> bool {
    is_audio(name) || has_ext(name, VIDEO_EXT)
}

/// Oynatılacak dosya.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct OynatOge {
    /// Panelin oynatma listesindeki numarası (telefondan yüklenende kullanılmaz)
    pub no: u64,
    /// Özgün dosya adı
    pub ad: String,
    pub boyut: u64,
    /// İçerik etiketi: dosya değişince değişir (önbellekteki eski kopya kullanılmasın)
    pub etiket: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct OynatmaAyari {
    /// Video tam ekran (değilse pencerede) açılır; müzikte etkisizdir.
    pub tam_ekran: bool,
    /// Ses düzeyi 0–100
    pub ses: u8,
    /// Bitince baştan başlar
    pub tekrar: bool,
    /// Öğrenci oynatıcıyı kapatabilir
    pub kapatilabilir: bool,
}

impl Default for OynatmaAyari {
    fn default() -> Self {
        OynatmaAyari { tam_ekran: true, ses: 80, tekrar: false, kapatilabilir: false }
    }
}

/// Oynatıcıya uzaktan komut.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(tag = "ad", rename_all = "snake_case")]
pub enum OynaticiKomutu {
    /// Dosyası hazır bekleyen bilgisayar oynatmaya başlar (hep birlikte başlatmak için).
    Baslat,
    Duraklat,
    Surdur,
    Durdur,
    Ses { duzey: u8 },
    TamEkran { acik: bool },
    /// İleri (+) / geri (−) sarar; büyük eksi değer başa döner.
    Sar { saniye: i32 },
}

/// Telefonun buluta yüklediği dosya (`parcalar/{yukleme}`).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct BulutYukleme {
    pub yukleme: String,
    pub parca: u32,
    /// Dosyanın SHA-256 özeti
    pub ozet: String,
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub enum OynatmaHali {
    #[default]
    Indiriliyor,
    /// İndirildi, `Baslat` bekleniyor
    Hazir,
    Oynuyor,
    Duraklatildi,
    Bitti,
    Durduruldu,
    /// Öğrenci kapattı
    Kapatildi,
    Hata,
}

impl OynatmaHali {
    pub fn label(&self) -> &'static str {
        match self {
            OynatmaHali::Indiriliyor => crate::tr!("İndiriliyor…"),
            OynatmaHali::Hazir => crate::tr!("Hazır"),
            OynatmaHali::Oynuyor => crate::tr!("Oynuyor"),
            OynatmaHali::Duraklatildi => crate::tr!("Duraklatıldı"),
            OynatmaHali::Bitti => crate::tr!("Bitti"),
            OynatmaHali::Durduruldu => crate::tr!("Durduruldu"),
            OynatmaHali::Kapatildi => crate::tr!("Öğrenci kapattı"),
            OynatmaHali::Hata => crate::tr!("Hata"),
        }
    }

    /// Oynatma sona erdi mi (pencere kapalı)?
    pub fn over(&self) -> bool {
        matches!(self, OynatmaHali::Bitti | OynatmaHali::Durduruldu | OynatmaHali::Kapatildi | OynatmaHali::Hata)
    }
}

/// Bir bilgisayardaki oynatmanın durumu (panele bildirilir).
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct OynatmaDurumu {
    /// Panelin verdiği oynatma numarası (telefondan başlatılanda 0)
    pub is_no: u64,
    pub hal: OynatmaHali,
    pub ad: String,
    /// Konum ve toplam süre (saniye; süre bilinmiyorsa 0)
    pub konum: u32,
    pub sure: u32,
    pub mesaj: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_and_json() {
        assert!(is_audio("Şarkı.MP3") && is_playable("klip.MP4") && !is_audio("klip.mp4"));
        assert!(!is_playable("belge.pdf") && !is_playable("mp3"));
        let k: OynaticiKomutu = serde_json::from_str(r#"{"ad":"tam_ekran","acik":false}"#).unwrap();
        assert_eq!(k, OynaticiKomutu::TamEkran { acik: false });
        // Eksik alanlar varsayılanla tamamlanır.
        let a: OynatmaAyari = serde_json::from_str(r#"{"ses":30}"#).unwrap();
        assert_eq!(a, OynatmaAyari { ses: 30, ..Default::default() });
    }
}
