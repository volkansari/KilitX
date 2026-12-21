//! Eklentiler: KilitX'ten ayrı depolarda geliştirilen, isteyen okulun kurduğu programlar (ör. KilitX Pano).
//!
//! KilitX'in kurulum paketleri eklenti içermez. Yönetim panelinin **🧩 Eklentiler** penceresi bir eklentiyi
//! seçilen bilgisayarlara uzaktan kurar, günceller ve kaldırır:
//!
//! 1. Panel eklentinin sürümünü kendi GitHub deposundan indirir ve **eklentinin kendi imza anahtarıyla**
//!    doğrular (açık yarısı aşağıdaki katalogda). KilitX'in sürüm anahtarı başka bir depoya verilmez; bir
//!    eklentinin anahtarı yalnızca o eklentinin dosyaları için geçerlidir.
//! 2. Panel kurma / kaldırma komutunu kendi kimliğiyle imzalar ([`komut_mesaji`]): komut hedef bilgisayarın
//!    servis kimliğine ve zamana bağlıdır. Öğrenci kendi bilgisayarında eklenti kuramaz, kaldıramaz ya da
//!    Pano'yu başka bir kanala bağlayamaz.
//! 3. Bilgisayardaki KilitX servisi dosyaları panelin dosya portundan ([`EKLENTI_FETCH_FOLDER`]) çeker,
//!    her iki imzayı yeniden doğrular ve kurar.

use ring::signature;
use serde::{Deserialize, Serialize};

/// Eklenti dosyalarının panelin dosya portundaki klasörü.
pub const EKLENTI_FETCH_FOLDER: &str = "__eklenti__";
/// Eklenti sürümündeki SHA-256 listesi; imzası `<liste>.sig` (ham 64 bayt Ed25519).
pub const LISTE: &str = "SHA256SUMS.txt";
/// Panelin kurma / kaldırma komutunun geçerli olduğu süre (saniye, saat farkı dahil).
pub const KOMUT_SURESI: i64 = 600;

/// Katalogdaki bir eklenti.
#[derive(Debug)]
pub struct Eklenti {
    /// Kalıcı kimlik: imza bağlamına, dosya adlarına ve protokole girer.
    pub id: &'static str,
    pub ad: &'static str,
    /// Kısa açıklama (çevrilmemiş kaynak metin; gösterirken `i18n::t`).
    pub aciklama: &'static str,
    /// GitHub deposu (`sahip/ad`).
    pub depo: &'static str,
    /// Sürümlerin SHA-256 listesini imzalayan anahtarın açık yarısı.
    pub acik_anahtar: [u8; 32],
    /// Linux paketi adı.
    pub deb: &'static str,
    /// Windows'ta kurulacağı klasör (`%ProgramFiles%` altında) ve program adı.
    pub win_klasor: &'static str,
    pub win_exe: &'static str,
    /// Kurulumda kanal koduyla eşleştirilir (`<program> eslestir <kod> --ad … --grup … --tarayici …`).
    pub eslestirme: bool,
    /// Yönetim bilgisayarına sunucu olarak kurulabilir: Linux'ta etkinleştirilecek systemd servisi,
    /// Windows'ta `<program> kur --sunucu`. Kurulunca açılacak web paneli.
    pub sunucu_servisi: Option<&'static str>,
    pub panel_adresi: Option<&'static str>,
    /// Android ekran uygulaması (TV kutusu, tablet). KilitX servisi Android'de çalışmaz: panel APK'yı yerel
    /// ağdan indirilecek bir adresle (QR) ya da ağ üzerinden hata ayıklamayla (ADB) kurar.
    pub android: Option<Android>,
}

/// Bir eklentinin Android uygulaması.
#[derive(Debug)]
pub struct Android {
    /// Sürümdeki APK dosyası (imzalı SHA-256 listesinde).
    pub apk: &'static str,
    /// Uygulama paketi ve açılış ekranı (`paket/aktivite`).
    pub paket: &'static str,
    pub aktivite: &'static str,
    /// Eşleşmemiş uygulamanın yerel ağda açtığı eşleştirme sayfasının portu (`POST /eslestir`,
    /// `{"kod", "ad", "grup"}`). Yoksa eşleştirme kurulumdan sonra uygulamada elle yapılır.
    pub eslestirme_portu: Option<u16>,
}

/// Panelin Android APK'sı için kullandığı sözde platform (bkz. [`Eklenti::dosya`]).
pub const ANDROID: &str = "android";

const KATALOG: &[Eklenti] = &[Eklenti {
    id: "kilitx-pano",
    ad: "KilitX Pano",
    aciklama: crate::tr_noop!(
        "Dijital tabela: koridor ve kantin ekranlarında, laboratuvar bilgisayarlarında resim, video ve HTML \
         uygulamalarından oluşan yayın; anlık mesaj ve acil durum uyarısı. İçerik Pano sunucusunun web panelinden yönetilir."
    ),
    depo: "volkansari/kilitx-pano",
    acik_anahtar: [
        0x58, 0xc3, 0xf9, 0x78, 0x8b, 0x42, 0xc5, 0x18, 0xfd, 0x48, 0x23, 0x63, 0xf4, 0x36, 0x36, 0x53, 0xb1, 0x9b, 0x55, 0x64,
        0xd2, 0x46, 0x9c, 0x85, 0x11, 0x5c, 0x87, 0x4b, 0x20, 0xf4, 0x68, 0xcd,
    ],
    deb: "kilitx-pano",
    win_klasor: "KilitX Pano",
    win_exe: "kilitx-pano.exe",
    eslestirme: true,
    sunucu_servisi: Some("kilitx-pano-sunucu"),
    panel_adresi: Some("http://127.0.0.1:7890"),
    android: Some(Android { apk: "kilitx-pano-android.apk", paket: "com.kilitx.pano", aktivite: ".AnaEkran", eslestirme_portu: Some(7894) }),
}];

pub fn katalog() -> &'static [Eklenti] {
    KATALOG
}

pub fn bul(id: &str) -> Option<&'static Eklenti> {
    KATALOG.iter().find(|e| e.id == id)
}

/// Eklentinin sürüm imzasının kapsadığı metin (eklentinin deposundaki imzalayıcıyla aynı).
pub fn imza_mesaji(id: &str, liste: &[u8]) -> Vec<u8> {
    let mut m = format!("kilitx eklenti imzasi v1|{id}|").into_bytes();
    m.extend_from_slice(liste);
    m
}

impl Eklenti {
    /// `platform` için sürümdeki dosyanın adı (yoksa bu platform desteklenmez).
    pub fn dosya(&self, platform: &str) -> Option<String> {
        Some(match platform {
            "windows-x86_64" => self.win_exe.to_string(),
            // Debian 12'de derlenir: Pardus 23'te de çalışır.
            "linux-x86_64" | "linux-x86_64-pardus23" => format!("{}_amd64.deb", self.deb),
            "linux-aarch64" => format!("{}_arm64.deb", self.deb),
            ANDROID => self.android.as_ref()?.apk.to_string(),
            _ => return None,
        })
    }

    /// Panelin dağıtım klasöründeki düz ad (eklenti, sürüm ve dosya; çakışmaz).
    pub fn dagitim_adi(&self, surum: &str, dosya: &str) -> String {
        format!("{}-{surum}-{dosya}", self.id)
    }

    /// SHA-256 listesi bu eklentinin anahtarıyla mı imzalanmış?
    pub fn imza_dogru(&self, liste: &[u8], imza: &[u8]) -> bool {
        signature::UnparsedPublicKey::new(&signature::ED25519, &self.acik_anahtar)
            .verify(&imza_mesaji(self.id, liste), imza)
            .is_ok()
    }

    /// İmzalı liste ve indirilen dosyanın özetini doğrular.
    pub fn dogrula(&self, liste: &[u8], imza: &[u8], dosya_adi: &str, ozet: &str) -> Result<(), String> {
        if !self.imza_dogru(liste, imza) {
            return Err(crate::tr!("İmza geçersiz: dosyalar {eklenti} sürümüne ait değil.", eklenti = self.ad));
        }
        let beklenen = crate::release::sum_for(&String::from_utf8_lossy(liste), dosya_adi)
            .ok_or_else(|| crate::tr!("{dosya} imzalı listede yok.", dosya = dosya_adi))?;
        if beklenen != ozet {
            return Err(crate::tr!("{dosya} bozuk ya da değiştirilmiş (SHA-256 uyuşmuyor).", dosya = dosya_adi));
        }
        Ok(())
    }
}

/// Kurulumda eklentiye verilen ayarlar (KilitX Pano: kanal kodu, ekran adı, grup, tam ekran).
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Eslestirme {
    pub kod: String,
    pub ad: String,
    pub grup: String,
    /// Oturum açılınca tam ekran (kiosk) göster.
    pub tam_ekran: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub enum Islem {
    /// `surum` sürümünü kur ya da o sürüme güncelle. `eslestirme` doluysa kurulumdan sonra uygulanır.
    Kur { surum: String, eslestirme: Option<Eslestirme> },
    /// Yalnızca eşleştirme ayarını değiştir (ör. tam ekranı aç / kapat).
    Ayarla(Eslestirme),
    Kaldir,
}

/// Panelin imzaladığı eklenti komutu.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Komut {
    pub eklenti: String,
    pub islem: Islem,
    pub unix: i64,
}

const KOMUT_BAGLAMI: &[u8] = b"kilitx eklenti komutu v1";

/// Panelin imzasının kapsadığı metin: hedef bilgisayarın servis kimliği ve komutun tamamı.
pub fn komut_mesaji(service_pub: &[u8], k: &Komut) -> Vec<u8> {
    let mut m = KOMUT_BAGLAMI.to_vec();
    m.extend_from_slice(&(service_pub.len() as u32).to_be_bytes());
    m.extend_from_slice(service_pub);
    m.extend_from_slice(&serde_json::to_vec(k).expect("json"));
    m
}

/// Servis tarafı: komut sabitlenmiş panelden mi, bu bilgisayar için mi, süresi geçmemiş mi, eklenti katalogda mı?
pub fn komut_dogrula(panel_pub: Option<&[u8]>, service_pub: &[u8], k: &Komut, now: i64, sig: &[u8]) -> Result<&'static Eklenti, String> {
    let pin = panel_pub.ok_or(crate::tr!("Bu bilgisayar henüz bir yönetim paneline bağlanmamış (panel anahtarı yok)."))?;
    if (now - k.unix).abs() > KOMUT_SURESI {
        return Err(crate::tr!("Eklenti komutunun süresi geçmiş (bilgisayarların saatini kontrol edin).").into());
    }
    if !crate::sign::verify_panel(pin, &komut_mesaji(service_pub, k), sig) {
        return Err(crate::tr!("Eklenti komutu bu bilgisayarın yönetim panelince imzalanmamış; reddedildi.").into());
    }
    bul(&k.eklenti).ok_or_else(|| crate::tr!("Bilinmeyen eklenti: {eklenti}", eklenti = k.eklenti))
}

/// Bir bilgisayarda kurulu eklenti.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Kurulu {
    pub id: String,
    pub surum: String,
    /// Eklentinin kendi bildirdiği durum: eşleştirilmiş mi, tam ekran (kiosk) mı.
    pub eslesmis: bool,
    pub tam_ekran: bool,
    pub grup: String,
}

/// Sürüm adından ("v0.1.0", "0.1.0-1") karşılaştırılabilir sürüm.
pub fn surum_temizle(s: &str) -> String {
    let s = s.trim().trim_start_matches('v');
    s.split(['-', ' ', '+']).next().unwrap_or(s).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn imza_mesaji_eklentiyle_ayni() {
        // kilitx-pano deposundaki `eklenti::imza_mesaji` testiyle aynı vektör.
        assert_eq!(imza_mesaji("kilitx-pano", b"abc"), b"kilitx eklenti imzasi v1|kilitx-pano|abc".to_vec());
    }

    #[test]
    fn dosya_adlari() {
        let e = bul("kilitx-pano").unwrap();
        assert_eq!(e.dosya("windows-x86_64").as_deref(), Some("kilitx-pano.exe"));
        assert_eq!(e.dosya("linux-x86_64-pardus23").as_deref(), Some("kilitx-pano_amd64.deb"));
        assert_eq!(e.dosya("windows-x86"), None);
        assert_eq!(e.dosya(ANDROID).as_deref(), Some("kilitx-pano-android.apk"));
        assert_eq!(e.dagitim_adi("0.1.0", "kilitx-pano.exe"), "kilitx-pano-0.1.0-kilitx-pano.exe");
    }

    #[test]
    fn baska_anahtarin_imzasi_reddedilir() {
        let e = bul("kilitx-pano").unwrap();
        let id = crate::sign::Identity::from_pkcs8(&crate::sign::Identity::generate_pkcs8().unwrap()).unwrap();
        let liste = b"abc  kilitx-pano.exe\n";
        let sig = id.sign(&imza_mesaji(e.id, liste));
        assert!(!e.imza_dogru(liste, &sig));
    }

    #[test]
    fn komut_imzasi() {
        let panel = crate::sign::Identity::from_pkcs8(&crate::sign::Identity::generate_pkcs8().unwrap()).unwrap();
        let servis = [7u8; 32];
        let k = Komut { eklenti: "kilitx-pano".into(), islem: Islem::Kaldir, unix: 1000 };
        let sig = panel.sign(&komut_mesaji(&servis, &k));
        assert!(komut_dogrula(Some(&panel.public()), &servis, &k, 1100, &sig).is_ok());
        // Başka bilgisayar, eski komut, değiştirilmiş komut, panel anahtarı olmayan servis
        assert!(komut_dogrula(Some(&panel.public()), &[8u8; 32], &k, 1100, &sig).is_err());
        assert!(komut_dogrula(Some(&panel.public()), &servis, &k, 1000 + KOMUT_SURESI + 1, &sig).is_err());
        let degisik = Komut { islem: Islem::Kur { surum: "9.9.9".into(), eslestirme: None }, ..k.clone() };
        assert!(komut_dogrula(Some(&panel.public()), &servis, &degisik, 1100, &sig).is_err());
        assert!(komut_dogrula(None, &servis, &k, 1100, &sig).is_err());
    }

    #[test]
    fn surumler() {
        assert_eq!(surum_temizle("v0.1.0"), "0.1.0");
        assert_eq!(surum_temizle("0.1.0-1"), "0.1.0");
    }
}
