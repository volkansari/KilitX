//! Sesli anons (ör. çağrılan öğrenci): metin bilgisayarda Türkçe okunur.
//!
//! Windows'ta sistemin konuşma sesi (Windows 10+, Türkçe ses paketi), Linux'ta `espeak-ng` / `espeak` kullanılır.
//! İnternet gerekmez. Türkçe ses yoksa yalnızca dikkat sesi çalar. Anons zil gibi çalınır: sırası beklenir, müzik
//! duraklar, eklentiler (anfi) önce ve sonra çalışır (bkz. [`kilitx_common::bell::play_speech`]).

use std::sync::OnceLock;

/// Okunan en uzun metin (karakter)
const EN_UZUN: usize = 400;
const DIL: &str = "tr";

/// Bu bilgisayar Türkçe okuyabiliyor mu? Bir kez bakılır; ses sonradan kurulursa istemci yeniden başlayınca görülür.
pub fn turkce_var() -> bool {
    static VAR: OnceLock<bool> = OnceLock::new();
    *VAR.get_or_init(|| platform::var(DIL))
}

/// Tek satır, denetim karakterleri olmadan; okunacak bir şey yoksa `None`.
fn temizle(metin: &str) -> Option<String> {
    let bosluklu: String = metin.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    let t: String = bosluklu.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(EN_UZUN).collect();
    t.chars().any(char::is_alphanumeric).then_some(t)
}

/// Metni arka planda okur.
pub fn oku(metin: &str) {
    let Some(metin) = temizle(metin) else { return };
    kilitx_common::bell::play_speech(move || match platform::sentezle(&metin, DIL) {
        Ok(wav) => Some(wav),
        Err(e) => {
            eprintln!("[kilitx-istemci] Anons okunamadı: {e}");
            None
        }
    });
}

#[cfg(windows)]
mod platform {
    use windows::core::{Result, HSTRING};
    use windows::Media::SpeechSynthesis::{SpeechSynthesizer, VoiceInformation};
    use windows::Storage::Streams::DataReader;

    fn ses(dil: &str) -> Option<VoiceInformation> {
        SpeechSynthesizer::AllVoices().ok()?.into_iter().find(|s| s.Language().is_ok_and(|d| d.to_string().to_lowercase().starts_with(dil)))
    }

    pub fn var(dil: &str) -> bool {
        ses(dil).is_some()
    }

    pub fn sentezle(metin: &str, dil: &str) -> std::result::Result<Vec<u8>, String> {
        let ses = ses(dil).ok_or("Windows'ta bu dilde konuşma sesi yok")?;
        let uret = || -> Result<Vec<u8>> {
            let s = SpeechSynthesizer::new()?;
            s.SetVoice(&ses)?;
            // Koridorda anlaşılsın diye biraz yavaş; eski Windows 10 sürümlerinde bu ayar yoktur.
            let _ = s.Options().and_then(|o| o.SetSpeakingRate(0.9));
            let akis = s.SynthesizeTextToStreamAsync(&HSTRING::from(metin))?.get()?;
            let boyut = akis.Size()? as u32;
            let okuyucu = DataReader::CreateDataReader(&akis.GetInputStreamAt(0)?)?;
            okuyucu.LoadAsync(boyut)?.get()?;
            let mut wav = vec![0u8; boyut as usize];
            okuyucu.ReadBytes(&mut wav)?;
            Ok(wav)
        };
        uret().map_err(|e| e.to_string())
    }
}

#[cfg(not(windows))]
mod platform {
    use std::io::Write;
    use std::process::{Command, Stdio};

    const PROGRAMLAR: [&str; 2] = ["espeak-ng", "espeak"];

    fn program() -> Option<&'static str> {
        PROGRAMLAR.into_iter().find(|p| {
            let sonuc = Command::new(p).arg("--version").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status();
            sonuc.is_ok_and(|s| s.success())
        })
    }

    pub fn var(_dil: &str) -> bool {
        program().is_some()
    }

    pub fn sentezle(metin: &str, dil: &str) -> Result<Vec<u8>, String> {
        let program = program().ok_or("espeak-ng kurulu değil")?;
        let dosya = std::env::temp_dir().join(format!("kilitx-anons-{}.wav", std::process::id()));
        let mut calistir = || -> std::io::Result<Vec<u8>> {
            let mut c = Command::new(program);
            c.args(["-v", dil, "-s", "140", "--stdin", "-w"]).arg(&dosya);
            let mut c = c.stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()?;
            if let Some(mut stdin) = c.stdin.take() {
                stdin.write_all(metin.as_bytes())?;
            }
            let sonuc = c.wait()?;
            if !sonuc.success() {
                return Err(std::io::Error::other(sonuc.to_string()));
            }
            std::fs::read(&dosya)
        };
        let sonuc = calistir().map_err(|e| e.to_string());
        let _ = std::fs::remove_file(&dosya);
        sonuc
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleans_text() {
        assert_eq!(temizle("  10-A sınıfından\nAli\t Işık ").as_deref(), Some("10-A sınıfından Ali Işık"));
        assert_eq!(temizle("\n .. "), None);
        assert_eq!(temizle(&"a".repeat(1000)).unwrap().len(), EN_UZUN);
    }

    /// GitHub'daki Windows'ta Türkçe ses olmayabilir; aynı yol İngilizce sesle denenir.
    #[test]
    fn speaks() {
        let zorunlu = std::env::var_os("KILITX_REQUIRE_ANONS").is_some();
        let Some(dil) = [DIL, "en"].into_iter().find(|d| platform::var(d)) else {
            assert!(!zorunlu, "konuşma sesi bulunamadı");
            return;
        };
        let kisa = platform::sentezle("Ali", dil).unwrap();
        let uzun = platform::sentezle("-10-A sınıfından Ali Işık, lütfen müdür yardımcısı odasına geliniz.", dil).unwrap();
        assert!(kisa.starts_with(b"RIFF") && &kisa[8..12] == b"WAVE");
        assert!(uzun.len() > kisa.len() * 2, "{} {}", kisa.len(), uzun.len());
    }
}
