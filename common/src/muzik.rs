//! Bilgisayardaki müzik klasörünün uzaktan çalınması (Öğretmen Takip, yönetici).
//!
//! Yönetici anahtarıyla şifreli `Komut::Muzik` tek bir bilgisayara gider. Bilgisayar yanıtını ([`MuzikYaniti`])
//! okulun ortak anahtarıyla şifreleyip `parcalar/{yanit}/0` altına yazar (AAD türü `muzik`); isteyen okuyunca
//! siler. Çalan müzik ayrıca bilgisayarın durumunda (`BilgisayarDurumu::muzik`) görünür.
//!
//! Yalnızca seçili klasörün (ve alt klasörlerinin) ses dosyaları çalınır; yollar o klasöre göredir, "/" ile ayrılır.

use std::fs;
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::oynat::is_audio;
use crate::tr;

/// Listelenen en fazla dosya ve toplam metin (yanıt buluttaki tek kayda sığmalı, bkz. `bulut/database.rules.json`).
const EN_COK_DOSYA: usize = 5000;
const EN_BUYUK_LISTE: usize = 400_000;
const EN_DERIN: usize = 12;
const EN_COK_KLASOR: usize = 1000;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(tag = "ad", rename_all = "snake_case")]
pub enum MuzikIslemi {
    /// Seçili klasördeki müzikler ve çalma durumu
    Liste,
    /// Klasör seçmek için bilgisayardaki klasörler; `yol` boşsa başlangıç yerleri (sürücüler, Müzik ...)
    Klasorler { yol: String },
    KlasorSec { yol: String },
    /// `sirayla`: bitince aynı klasördeki sonraki müziklerle sürer
    Cal { dosya: String, #[serde(default)] sirayla: bool },
    Duraklat,
    Surdur,
    Durdur,
    Onceki,
    Sonraki,
    /// Ses düzeyi 0–100
    Ses { duzey: u8 },
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum MuzikHali {
    #[default]
    Durdu,
    Caliyor,
    Duraklatildi,
}

/// Çalma durumu. Konum yalnızca durum değişince yazılır; geçen süre `an`dan hesaplanır.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct MuzikDurumu {
    pub hal: MuzikHali,
    /// Çalan dosya (seçili klasöre göre); durduysa boş
    pub dosya: String,
    /// `an` zamanındaki konum ve toplam süre (saniye; süre bilinmiyorsa 0)
    pub konum: u32,
    pub sure: u32,
    pub an: i64,
    pub ses: u8,
    /// Son çalma denemesinin hatası
    pub hata: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct MuzikListesi {
    /// Seçili klasörün tam yolu
    pub klasor: String,
    pub dosyalar: Vec<String>,
    /// Klasör sınırdan büyük: listenin devamı yok
    pub kesildi: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Klasorler {
    /// Boş: başlangıç yerleri
    pub yol: String,
    /// Üst klasör; başlangıç yerlerinde `None`, sürücü kökünde boş
    pub ust: Option<String>,
    /// (görünen ad, tam yol)
    pub klasorler: Vec<(String, String)>,
    /// Klasörün içindeki (alt klasörler hariç) müzik sayısı
    pub muzik: usize,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct MuzikYaniti {
    /// Boş değilse işlem yapılamadı
    pub hata: String,
    pub durum: MuzikDurumu,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub liste: Option<MuzikListesi>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub klasorler: Option<Klasorler>,
}

/// Yanıt kaydının kimliği: buluttaki yolun parçası olduğu için denetlenir. Zamanla başlar; okunmadan kalan
/// yanıtı panel, yarım kalan yüklemeler gibi siler.
pub fn gecerli_yanit(id: &str) -> bool {
    (14..=40).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric()) && crate::bulut::id_time_ms(id).is_some()
}

fn gizli(ad: &str) -> bool {
    ad.starts_with(['.', '$'])
}

/// Bir klasördeki alt klasörler ve müzikler, ada göre sıralı. Sembolik bağlantılar atlanır.
fn oku(dizin: &Path) -> (Vec<String>, Vec<String>) {
    let (mut klasorler, mut muzikler) = (Vec::new(), Vec::new());
    for e in fs::read_dir(dizin).into_iter().flatten().flatten() {
        // Metin olarak geri çevrilemeyen adlar uzaktan istenemez.
        let (Ok(ad), Ok(tur)) = (e.file_name().into_string(), e.file_type()) else { continue };
        if gizli(&ad) {
            continue;
        }
        if tur.is_dir() {
            klasorler.push(ad);
        } else if tur.is_file() && is_audio(&ad) {
            muzikler.push(ad);
        }
    }
    klasorler.sort_by_cached_key(|a| a.to_lowercase());
    muzikler.sort_by_cached_key(|a| a.to_lowercase());
    (klasorler, muzikler)
}

/// Klasördeki ve alt klasörlerindeki müzikler: önce klasörün kendi dosyaları, sonra alt klasörler.
pub fn listele(kok: &Path) -> MuzikListesi {
    fn gez(dizin: &Path, on: &str, derinlik: usize, l: &mut MuzikListesi, boyut: &mut usize) {
        let (klasorler, muzikler) = oku(dizin);
        for m in muzikler {
            let yol = format!("{on}{m}");
            *boyut += yol.len() + 3;
            if l.dosyalar.len() >= EN_COK_DOSYA || *boyut > EN_BUYUK_LISTE {
                l.kesildi = true;
                return;
            }
            l.dosyalar.push(yol);
        }
        for k in klasorler {
            if l.kesildi {
                return;
            }
            if derinlik < EN_DERIN {
                gez(&dizin.join(&k), &format!("{on}{k}/"), derinlik + 1, l, boyut);
            }
        }
    }
    let mut l = MuzikListesi { klasor: kok.display().to_string(), ..Default::default() };
    gez(kok, "", 0, &mut l, &mut 0);
    l
}

/// İstenen müziğin diskteki yolu; klasörün dışına çıkamaz.
pub fn dosya_yolu(kok: &Path, dosya: &str) -> Result<PathBuf, String> {
    let yok = || tr!("Müzik bulunamadı: {dosya}", dosya = dosya);
    let goreli = Path::new(dosya);
    if !is_audio(dosya) || dosya.contains('\\') || !goreli.components().all(|c| matches!(c, Component::Normal(_))) {
        return Err(yok());
    }
    let (kok, yol) = (kok.canonicalize().map_err(|_| yok())?, kok.join(goreli));
    match yol.canonicalize() {
        Ok(gercek) if gercek.starts_with(&kok) && gercek.is_file() => Ok(yol),
        _ => Err(yok()),
    }
}

/// `dosya` ve aynı klasörde ondan sonra gelenler dahil klasörün tamamı; `usize`: dosyanın sırası.
pub fn sira(kok: &Path, dosya: &str) -> (Vec<String>, usize) {
    let on = dosya.rfind('/').map_or("", |i| &dosya[..=i]);
    let dosyalar: Vec<String> = oku(&kok.join(on)).1.into_iter().map(|m| format!("{on}{m}")).collect();
    match dosyalar.iter().position(|d| d == dosya) {
        Some(i) => (dosyalar, i),
        None => (vec![dosya.to_string()], 0),
    }
}

/// Seçilebilecek klasör: bu bilgisayarda, tam yol ve var olan bir klasör. Ağ yolu (`\\sunucu\...`) kabul edilmez:
/// bilgisayar oradaki sunucuya oturum bilgileriyle bağlanmaya çalışırdı.
pub fn klasor_denetle(yol: &str) -> Result<PathBuf, String> {
    let p = PathBuf::from(yol);
    let ag = yol.starts_with("\\\\") || yol.starts_with("//");
    if ag || !p.is_absolute() || p.components().any(|c| c == Component::ParentDir) || !p.is_dir() {
        return Err(tr!("Klasör bulunamadı: {klasor}", klasor = yol));
    }
    Ok(p)
}

/// Klasör seçilmemişse kullanılan "Müzik" klasörü.
pub fn varsayilan_klasor() -> Option<PathBuf> {
    dirs::audio_dir().filter(|p| p.is_dir())
}

fn baslangic_yerleri() -> Vec<(String, String)> {
    let mut v: Vec<(String, String)> = Vec::new();
    let mut ekle = |ad: &str, p: Option<PathBuf>| {
        if let Some(p) = p.filter(|p| p.is_dir()) {
            v.push((ad.to_string(), p.display().to_string()));
        }
    };
    ekle(tr!("Müzik"), dirs::audio_dir());
    ekle(tr!("Masaüstü"), dirs::desktop_dir());
    ekle(tr!("Belgeler"), dirs::document_dir());
    ekle(tr!("İndirilenler"), dirs::download_dir());
    #[cfg(windows)]
    for h in b'C'..=b'Z' {
        let s = format!("{}:\\", h as char);
        ekle(&s, Some(PathBuf::from(&s)));
    }
    #[cfg(not(windows))]
    for s in ["/media", "/mnt", "/srv", "/"] {
        ekle(s, Some(PathBuf::from(s)));
    }
    v
}

/// Klasör seçme ekranı için `yol`daki klasörler.
pub fn klasorler(yol: &str) -> Result<Klasorler, String> {
    if yol.is_empty() {
        return Ok(Klasorler { klasorler: baslangic_yerleri(), ..Default::default() });
    }
    let p = klasor_denetle(yol)?;
    let (alt, muzikler) = oku(&p);
    Ok(Klasorler {
        yol: yol.to_string(),
        ust: Some(p.parent().map(|u| u.display().to_string()).unwrap_or_default()),
        klasorler: alt.into_iter().take(EN_COK_KLASOR).map(|a| (a.clone(), p.join(a).display().to_string())).collect(),
        muzik: muzikler.len(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ornek(ad: &str) -> PathBuf {
        let k = std::env::temp_dir().join(format!("kilitx-muzik-{ad}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&k);
        for d in ["b.mp3", "A.MP3", "not.txt", ".gizli.mp3", "Marşlar/2.ogg", "Marşlar/1.mp3", "Marşlar/Eski/x.wav", ".onbellek/y.mp3"] {
            let p = k.join(d);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, "x").unwrap();
        }
        k
    }

    #[test]
    fn lists_folder_and_subfolders() {
        let k = ornek("liste");
        let l = listele(&k);
        assert_eq!(l.dosyalar, ["A.MP3", "b.mp3", "Marşlar/1.mp3", "Marşlar/2.ogg", "Marşlar/Eski/x.wav"]);
        assert!(!l.kesildi);
        assert_eq!(sira(&k, "Marşlar/2.ogg"), (vec!["Marşlar/1.mp3".into(), "Marşlar/2.ogg".into()], 1));
        assert_eq!(sira(&k, "A.MP3").0.len(), 2);
        let s = klasorler(k.to_str().unwrap()).unwrap();
        assert_eq!((s.klasorler.len(), s.klasorler[0].0.as_str(), s.muzik), (1, "Marşlar", 2));
        assert_eq!(klasorler(&s.klasorler[0].1).unwrap().ust.as_deref(), k.to_str());
        assert!(klasorler("").unwrap().ust.is_none());
        let _ = fs::remove_dir_all(&k);
    }

    #[test]
    fn stays_inside_folder() {
        let k = ornek("yol");
        assert!(dosya_yolu(&k, "Marşlar/1.mp3").is_ok());
        for kotu in ["", "not.txt", "yok.mp3", "../b.mp3", "Marşlar/../../b.mp3", "/b.mp3", "Marşlar\\1.mp3", "Marşlar"] {
            assert!(dosya_yolu(&k, kotu).is_err(), "{kotu}");
        }
        let kotu_klasor = ["", "goreli", "\\\\sunucu\\paylasim", "//sunucu/paylasim"];
        assert!(kotu_klasor.iter().all(|y| klasor_denetle(y).is_err()));
        assert!(klasor_denetle(k.join("Marşlar/..").to_str().unwrap()).is_err());
        let _ = fs::remove_dir_all(&k);
    }

    /// Öğretmen Takip aynı biçimi yazar (`packages/modul_muzik`).
    #[test]
    fn command_json() {
        use crate::bulut::Komut;
        let j = r#"{"tur":"muzik","bilgisayar":"pc1","yanit":"1700000000000abcdef","islem":{"ad":"cal","dosya":"a/b.mp3","sirayla":true}}"#;
        let k: Komut = serde_json::from_str(j).unwrap();
        assert!(k.targets("10-A", "pc1") && !k.targets("10-A", "pc2") && !k.teacher_allowed());
        assert_eq!(serde_json::to_string(&k).unwrap(), j);
        assert!(gecerli_yanit("1700000000000abcdef"));
        for kotu in ["", "1700000000000", "1700000000000/../x", "abcdefabcdefabcdef"] {
            assert!(!gecerli_yanit(kotu), "{kotu}");
        }
        let d = MuzikDurumu { hal: MuzikHali::Caliyor, dosya: "a.mp3".into(), ses: 70, ..Default::default() };
        assert_eq!(
            serde_json::to_string(&d).unwrap(),
            r#"{"hal":"caliyor","dosya":"a.mp3","konum":0,"sure":0,"an":0,"ses":70,"hata":""}"#
        );
    }
}
