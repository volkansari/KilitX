//! Eklenti klasörü biçimi (istemci ve panel ortak): tanım dosyası, tarama, kopyalama ve panelden uzaktan kurma.
//!
//! Bir eklenti ya `eklenti.json` ve programını içeren bir alt klasördür ya da tek başına bir programdır. İstemci
//! bunları program klasöründeki `eklentiler` klasöründen yükler; panel de dağıtacaklarını aynı biçimde saklar.
//!
//! Uzaktan kurma: panel eklentinin dosya listesini ([`Paket`]) çıkarır ve listenin SHA-256 özetini, hedef
//! bilgisayarın servis kimliğine ve zamana bağlı komutla birlikte imzalar ([`komut_mesaji`]). Bilgisayardaki
//! KilitX servisi listeyi ve dosyaları panelin dosya portundan ([`YEREL_FETCH_FOLDER`]) çeker, her dosyanın
//! özetini denetler ve kurar. Öğrenci bu yolla eklenti kuramaz, silemez.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::time::SystemTime;

use serde::{Deserialize, Serialize};

use crate::eklenti::KOMUT_SURESI;
use crate::models::YerelEklenti;
use crate::tr;

/// Panelin dosya portundaki klasör. Dosya adları: `<kimlik>.paket` (liste) ve `<kimlik>.<sıra>`.
pub const YEREL_FETCH_FOLDER: &str = "__yerel_eklenti__";
/// Zilden önce / sonra olaylarının adları
pub const ZIL_ONCE: &str = "zil-once";
pub const ZIL_SONRA: &str = "zil-sonra";
/// Eklentinin tanım dosyası
pub const TANIM: &str = "eklenti.json";
/// Kurulan klasörün sınırları: yanlışlıkla İndirilenler gibi bir klasör kopyalanmasın.
const EN_COK_DOSYA: usize = 2000;
const EN_BUYUK_KLASOR: u64 = 500 * 1024 * 1024;

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct Tanim {
    pub id: String,
    pub ad: String,
    pub surum: String,
    pub aciklama: String,
    /// Eklenti klasöründeki program
    pub program: String,
    /// Verildiyse program istemciyle birlikte bu argümanlarla başlar
    pub baslat: Option<Vec<String>>,
    pub olaylar: BTreeMap<String, Olay>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct Olay {
    pub arg: Vec<String>,
    /// Komut başarıyla bittikten sonra beklenecek süre
    pub bekle_ms: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Eklenti {
    pub tanim: Tanim,
    /// Silinecek yol: eklentinin klasörü ya da tek program dosyası
    pub yol: PathBuf,
    pub program: PathBuf,
    /// Dosya değişince eklenti yeniden yüklenir
    degisme: Option<SystemTime>,
}

impl Eklenti {
    /// "AKAC 1.0"
    pub fn baslik(&self) -> String {
        format!("{} {}", self.tanim.ad, self.tanim.surum).trim().to_string()
    }

    /// Panele bildirilen özeti
    pub fn ozet(&self) -> YerelEklenti {
        let t = &self.tanim;
        YerelEklenti {
            id: t.id.clone(),
            ad: t.ad.clone(),
            surum: t.surum.clone(),
            aciklama: t.aciklama.clone(),
            zil: t.olaylar.contains_key(ZIL_ONCE) || t.olaylar.contains_key(ZIL_SONRA),
        }
    }
}

pub fn gecerli_id(id: &str) -> bool {
    (1..=40).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-') && !id.starts_with('-')
}

/// Program adından eklenti kimliği: "Zil Saati.exe" -> "zil-saati"
fn addan_id(ad: &str) -> String {
    let s: String = ad.to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).take(40).collect();
    s.trim_matches('-').to_string()
}

fn calistirilabilir(p: &Path) -> bool {
    if !p.is_file() {
        return false;
    }
    #[cfg(windows)]
    {
        p.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe"))
    }
    #[cfg(not(windows))]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::metadata(p).is_ok_and(|m| m.permissions().mode() & 0o111 != 0)
    }
}

fn degisme(p: &Path) -> Option<SystemTime> {
    fs::metadata(p).and_then(|m| m.modified()).ok()
}

/// Tanım dosyası olmayan tek program: istemciyle birlikte başlar.
fn tek_program(program: &Path, yol: &Path) -> Result<Eklenti, String> {
    let ad = program.file_stem().unwrap_or_default().to_string_lossy().to_string();
    let id = addan_id(&ad);
    if !gecerli_id(&id) {
        return Err(tr!("{ad}: program adı eklenti kimliği olamıyor", ad = ad));
    }
    let program_adi = program.file_name().unwrap_or_default().to_string_lossy().to_string();
    let tanim = Tanim { id, ad, program: program_adi, baslat: Some(Vec::new()), ..Default::default() };
    Ok(Eklenti { tanim, yol: yol.into(), program: program.into(), degisme: degisme(program) })
}

/// Eklenti klasörünü okur ve denetler.
pub fn klasoru_oku(klasor: &Path) -> Result<Eklenti, String> {
    let ad = klasor.file_name().unwrap_or_default().to_string_lossy().to_string();
    let dosya = klasor.join(TANIM);
    if !dosya.is_file() {
        let mut programlar: Vec<PathBuf> = fs::read_dir(klasor).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| calistirilabilir(p)).collect();
        return match (programlar.pop(), programlar.is_empty()) {
            (Some(p), true) => tek_program(&p, klasor),
            _ => Err(tr!("{ad}: {dosya} yok", ad = ad, dosya = TANIM)),
        };
    }
    let metin = fs::read_to_string(&dosya).map_err(|e| format!("{ad}: {e}"))?;
    let mut tanim: Tanim =
        serde_json::from_str(metin.trim_start_matches('\u{feff}')).map_err(|e| tr!("{ad}: {dosya} okunamadı: {hata}", ad = ad, dosya = TANIM, hata = e))?;
    if !gecerli_id(&tanim.id) {
        return Err(tr!("{ad}: geçersiz kimlik (küçük harf, rakam ve - olabilir)", ad = ad));
    }
    if tanim.ad.trim().is_empty() {
        tanim.ad = tanim.id.clone();
    }
    // Program eklentinin kendi klasöründe olmalı.
    let goreli = Path::new(&tanim.program);
    let icerde = goreli.components().count() > 0 && goreli.components().all(|c| matches!(c, Component::Normal(_)));
    let program = klasor.join(goreli);
    if !icerde || !program.is_file() {
        return Err(tr!("{ad}: program bulunamadı: {program}", ad = ad, program = tanim.program));
    }
    let degisme = degisme(&program);
    Ok(Eklenti { tanim, yol: klasor.into(), program, degisme })
}

/// Klasördeki eklentiler ve yüklenemeyenlerin nedenleri.
pub fn tara(kok: &Path) -> (Vec<Eklenti>, Vec<String>) {
    let mut yollar: Vec<PathBuf> = fs::read_dir(kok).into_iter().flatten().flatten().map(|e| e.path()).collect();
    yollar.sort();
    let (mut iyi, mut kotu): (Vec<Eklenti>, _) = (Vec::new(), Vec::new());
    for yol in yollar {
        // Nokta ile başlayanlar: süren kurulumun geçici klasörü
        if yol.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.')) {
            continue;
        }
        let sonuc = if yol.is_dir() {
            klasoru_oku(&yol)
        } else if calistirilabilir(&yol) {
            tek_program(&yol, &yol)
        } else {
            continue;
        };
        match sonuc {
            Ok(e) if iyi.iter().any(|x| x.tanim.id == e.tanim.id) => kotu.push(tr!("{ad}: aynı kimlikte başka bir eklenti var", ad = e.tanim.id)),
            Ok(e) => iyi.push(e),
            Err(e) => kotu.push(e),
        }
    }
    (iyi, kotu)
}

/// Bir yolu siler; yol yoksa başarılıdır. İstemci, silmeden önce oradan çalışan programları da durdurur.
pub type Silici<'a> = &'a dyn Fn(&Path) -> Result<(), String>;

/// Çalışan program olmayan klasörlerde (panelin kitaplığı) yeterli olan [`Silici`].
pub fn yolu_sil(yol: &Path) -> Result<(), String> {
    match fs::symlink_metadata(yol) {
        Err(_) => Ok(()),
        Ok(m) if m.is_dir() => fs::remove_dir_all(yol).map_err(|e| e.to_string()),
        Ok(_) => fs::remove_file(yol).map_err(|e| e.to_string()),
    }
}

/// Klasörü kopyalar; sembolik bağlantılar atlanır.
fn kopyala(kaynak: &Path, hedef: &Path, dosya: &mut usize, boyut: &mut u64) -> Result<(), String> {
    fs::create_dir_all(hedef).map_err(|e| e.to_string())?;
    for e in fs::read_dir(kaynak).map_err(|e| e.to_string())? {
        let e = e.map_err(|e| e.to_string())?;
        let tur = e.file_type().map_err(|e| e.to_string())?;
        let yeni = hedef.join(e.file_name());
        if tur.is_dir() {
            kopyala(&e.path(), &yeni, dosya, boyut)?;
        } else if tur.is_file() {
            *dosya += 1;
            *boyut += e.metadata().map(|m| m.len()).unwrap_or(0);
            if *dosya > EN_COK_DOSYA || *boyut > EN_BUYUK_KLASOR {
                return Err(tr!("Klasör çok büyük. Eklentinin dosyalarını ayrı bir klasöre koyun.").into());
            }
            fs::copy(e.path(), &yeni).map_err(|h| format!("{}: {h}", e.path().display()))?;
        }
    }
    Ok(())
}

/// Seçilen klasörden, `eklenti.json` dosyasından ya da tek programdan eklenti kurar; aynı kimlikteki eskisinin
/// yerine geçer. Dönen: kurulan eklentinin adı.
pub fn kur(kaynak: &Path, kok: &Path, yolu_sil: Silici) -> Result<String, String> {
    let kaynak = kaynak.canonicalize().map_err(|e| format!("{}: {e}", kaynak.display()))?;
    let klasor = if kaynak.is_dir() {
        Some(kaynak.clone())
    } else {
        // Tanım dosyası ya da onun yanındaki program seçildiyse klasörün tamamı kurulur.
        kaynak.parent().filter(|k| k.join(TANIM).is_file()).map(Path::to_path_buf)
    };
    let e = match &klasor {
        Some(k) => klasoru_oku(k)?,
        None if calistirilabilir(&kaynak) => tek_program(&kaynak, &kaynak)?,
        None => return Err(tr!("Eklenti değil: bir program ya da {dosya} seçin", dosya = TANIM)),
    };
    fs::create_dir_all(kok).map_err(|e| e.to_string())?;
    if kok.canonicalize().is_ok_and(|k| kaynak.starts_with(k)) {
        return Err(tr!("Bu eklenti zaten kurulu").into());
    }
    let gecici = kok.join(format!(".yeni-{}", e.tanim.id));
    yolu_sil(&gecici)?;
    let sonuc = (|| {
        match &klasor {
            Some(k) => kopyala(k, &gecici, &mut 0, &mut 0)?,
            None => {
                fs::create_dir_all(&gecici).map_err(|e| e.to_string())?;
                fs::copy(&kaynak, gecici.join(&e.tanim.program)).map_err(|e| e.to_string())?;
            }
        }
        // Eski sürüm başka bir adla (ör. elle konmuş klasör) duruyor olabilir.
        for eski in tara(kok).0.iter().filter(|x| x.tanim.id == e.tanim.id) {
            yolu_sil(&eski.yol)?;
        }
        let hedef = kok.join(&e.tanim.id);
        yolu_sil(&hedef)?;
        fs::rename(&gecici, &hedef).map_err(|e| e.to_string())?;
        klasoru_oku(&hedef).map(|e| e.baslik())
    })();
    if sonuc.is_err() {
        let _ = yolu_sil(&gecici);
    }
    sonuc
}

/// Eklentiyi siler. `id`: kimlik ya da (yüklenemeyen eklentide) klasördeki ad.
pub fn sil(id: &str, kok: &Path, yolu_sil: Silici) -> Result<String, String> {
    if let Some(e) = tara(kok).0.into_iter().find(|e| e.tanim.id == id) {
        yolu_sil(&e.yol)?;
        return Ok(e.baslik());
    }
    let mut parca = Path::new(id).components();
    let yol = kok.join(id);
    if !matches!((parca.next(), parca.next()), (Some(Component::Normal(_)), None)) || fs::symlink_metadata(&yol).is_err() {
        return Err(tr!("Böyle bir eklenti yok: {ad}", ad = id));
    }
    yolu_sil(&yol)?;
    Ok(id.to_string())
}

// ---------------------------------------------------------------- panelden uzaktan kurma

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct PaketDosyasi {
    /// Eklenti klasörüne göre yol, "/" ile ayrılmış
    pub yol: String,
    pub boyut: u64,
    pub sha256: String,
}

/// Uzaktan kurulacak eklentinin dosya listesi.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Paket {
    pub id: String,
    /// Çalıştırılacak program (Linux'ta çalıştırma izni verilir)
    pub program: String,
    pub dosyalar: Vec<PaketDosyasi>,
}

/// Listedeki yol eklenti klasörünün dışına çıkamaz ve Windows'ta da geçerlidir.
fn gecerli_yol(yol: &str) -> bool {
    yol.len() <= 400
        && !yol.contains(['\\', ':', '<', '>', '"', '|', '?', '*'])
        && !yol.chars().any(char::is_control)
        && yol.split('/').all(|p| !p.is_empty() && !p.ends_with(['.', ' ']))
}

/// Program Windows için mi? (Diğerleri Linux'ta çalışır.)
pub fn windows_programi(program: &str) -> bool {
    program.to_lowercase().ends_with(".exe")
}

fn dosyalari_topla(klasor: &Path, on: &str, liste: &mut Vec<(String, PathBuf)>) -> Result<(), String> {
    for e in fs::read_dir(klasor).map_err(|e| format!("{}: {e}", klasor.display()))? {
        let e = e.map_err(|e| e.to_string())?;
        let yol = format!("{on}{}", e.file_name().to_string_lossy());
        let tur = e.file_type().map_err(|e| e.to_string())?;
        if tur.is_dir() {
            dosyalari_topla(&e.path(), &format!("{yol}/"), liste)?;
        } else if tur.is_file() {
            liste.push((yol, e.path()));
        }
        if liste.len() > EN_COK_DOSYA {
            return Err(tr!("Klasör çok büyük. Eklentinin dosyalarını ayrı bir klasöre koyun.").into());
        }
    }
    Ok(())
}

/// Eklentinin dosya listesini çıkarır.
pub fn paketle(e: &Eklenti) -> Result<Paket, String> {
    let mut liste = Vec::new();
    if e.yol.is_dir() {
        dosyalari_topla(&e.yol, "", &mut liste)?;
    } else {
        liste.push((e.tanim.program.clone(), e.program.clone()));
    }
    liste.sort();
    let mut p = Paket { id: e.tanim.id.clone(), program: e.tanim.program.replace('\\', "/"), dosyalar: Vec::new() };
    for (yol, dosya) in liste {
        let b = fs::read(&dosya).map_err(|e| format!("{}: {e}", dosya.display()))?;
        p.dosyalar.push(PaketDosyasi { yol, boyut: b.len() as u64, sha256: crate::crypto::sha256_hex(&b) });
    }
    p.denetle()?;
    Ok(p)
}

impl Paket {
    /// Kimlik, yollar ve boyut sınırları uygun mu?
    pub fn denetle(&self) -> Result<(), String> {
        if !gecerli_id(&self.id) {
            return Err(tr!("{ad}: geçersiz kimlik (küçük harf, rakam ve - olabilir)", ad = self.id));
        }
        if let Some(d) = self.dosyalar.iter().find(|d| !gecerli_yol(&d.yol)) {
            return Err(tr!("{ad}: geçersiz dosya adı: {dosya}", ad = self.id, dosya = d.yol));
        }
        if self.dosyalar.len() > EN_COK_DOSYA || self.dosyalar.iter().fold(0u64, |t, d| t.saturating_add(d.boyut)) > EN_BUYUK_KLASOR {
            return Err(tr!("Klasör çok büyük. Eklentinin dosyalarını ayrı bir klasöre koyun.").into());
        }
        if !self.dosyalar.iter().any(|d| d.yol == self.program) {
            return Err(tr!("{ad}: program bulunamadı: {program}", ad = self.id, program = self.program));
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub enum YerelIslem {
    /// `liste`: dosya listesinin ([`Paket`], JSON) SHA-256 özeti
    Kur { liste: String },
    Sil,
}

/// Panelin imzaladığı komut.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct YerelKomut {
    pub id: String,
    pub islem: YerelIslem,
    pub unix: i64,
}

/// Panelin imzasının kapsadığı metin: hedef bilgisayarın servis kimliği ve komutun tamamı.
pub fn komut_mesaji(service_pub: &[u8], k: &YerelKomut) -> Vec<u8> {
    let mut m = b"kilitx yerel eklenti komutu v1".to_vec();
    m.extend_from_slice(&(service_pub.len() as u32).to_be_bytes());
    m.extend_from_slice(service_pub);
    m.extend_from_slice(&serde_json::to_vec(k).expect("json"));
    m
}

/// Servis tarafı: komut sabitlenmiş panelden mi, bu bilgisayar için mi, süresi geçmemiş mi?
pub fn komut_dogrula(panel_pub: Option<&[u8]>, service_pub: &[u8], k: &YerelKomut, now: i64, sig: &[u8]) -> Result<(), String> {
    let pin = panel_pub.ok_or(tr!("Bu bilgisayar henüz bir yönetim paneline bağlanmamış (panel anahtarı yok)."))?;
    if (now - k.unix).abs() > KOMUT_SURESI {
        return Err(tr!("Eklenti komutunun süresi geçmiş (bilgisayarların saatini kontrol edin).").into());
    }
    if !crate::sign::verify_panel(pin, &komut_mesaji(service_pub, k), sig) {
        return Err(tr!("Eklenti komutu bu bilgisayarın yönetim panelince imzalanmamış; reddedildi.").into());
    }
    if !gecerli_id(&k.id) {
        return Err(tr!("{ad}: geçersiz kimlik (küçük harf, rakam ve - olabilir)", ad = k.id));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn package_paths_stay_inside() {
        for iyi in ["akac.exe", "veri/ses 1.wav", "çan.txt", ".ayar"] {
            assert!(gecerli_yol(iyi), "{iyi}");
        }
        for kotu in ["", "../a", "a/../b", "/a", "a//b", "C:/a", "a\\b", "a/.", "a.", "a "] {
            assert!(!gecerli_yol(kotu), "{kotu}");
        }
        let d = |yol: &str, boyut| PaketDosyasi { yol: yol.into(), boyut, sha256: String::new() };
        let p = |dosyalar| Paket { id: "a".into(), program: "a.exe".into(), dosyalar };
        assert!(p(vec![d("a.exe", 1)]).denetle().is_ok());
        assert!(p(vec![d("b.exe", 1)]).denetle().is_err());
        assert!(p(vec![d("a.exe", 1), d("../x", 1)]).denetle().is_err());
        assert!(p(vec![d("a.exe", u64::MAX), d("b", u64::MAX)]).denetle().is_err());
    }

    #[test]
    fn command_signature() {
        let panel = crate::sign::Identity::from_pkcs8(&crate::sign::Identity::generate_pkcs8().unwrap()).unwrap();
        let (servis, pin) = ([7u8; 32], panel.public());
        let imzala = |k: &YerelKomut| panel.sign(&komut_mesaji(&servis, k));
        let k = YerelKomut { id: "akac".into(), islem: YerelIslem::Kur { liste: "ab".into() }, unix: 1000 };
        let sig = imzala(&k);
        assert!(komut_dogrula(Some(&pin), &servis, &k, 1100, &sig).is_ok());
        assert!(komut_dogrula(Some(&pin), &[8u8; 32], &k, 1100, &sig).is_err());
        assert!(komut_dogrula(Some(&pin), &servis, &k, 1000 + KOMUT_SURESI + 1, &sig).is_err());
        assert!(komut_dogrula(None, &servis, &k, 1100, &sig).is_err());
        let baska = YerelKomut { islem: YerelIslem::Kur { liste: "cd".into() }, ..k.clone() };
        assert!(komut_dogrula(Some(&pin), &servis, &baska, 1100, &sig).is_err());
        let disari = YerelKomut { id: "../kilitx".into(), islem: YerelIslem::Sil, unix: 1000 };
        assert!(komut_dogrula(Some(&pin), &servis, &disari, 1100, &imzala(&disari)).is_err());
    }
}
