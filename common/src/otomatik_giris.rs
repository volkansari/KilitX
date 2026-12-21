//! Otomatik giriş: öğrenci bilgisayarı açılınca işletim sistemi şifre sormadan seçilen hesapla oturum
//! açar (ekranı KilitX korur). Hesap kurulumda seçilir; sonradan yönetim panelinden ya da yönetici
//! telefonundan değiştirilebilir.
//!
//! - Bilgisayardaki KilitX servisi oturum açabilen hesapları ve şimdiki ayarı [`Durum`] olarak bildirir
//!   (panele `ClientInfo` ile, telefonlara buluttaki bilgisayar durumuyla).
//! - Panel [`Ayar`]ı servisin geçici anahtarına şifreler ve imzalar (bkz. [`crate::sign::seal`]); telefon
//!   yönetici anahtarıyla şifreli bir komut ([`crate::bulut::Komut::OtomatikGiris`]) yazar. Ayarı yalnızca
//!   servis açar ve uygular; öğrenci hesabındaki KilitX programı şifreyi göremez.
//! - Windows hesabın şifresini ister (Winlogon'un LSA deposunda saklanır); Linux'ta giriş yöneticisi
//!   (LightDM, GDM, SDDM) şifresiz açar.

use serde::{Deserialize, Serialize};

/// Bir bilgisayarın otomatik giriş durumu.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct Durum {
    /// Oturum açabilen kullanıcı hesapları (ada göre sıralı)
    pub hesaplar: Vec<String>,
    /// Bilgisayarın otomatik açıldığı hesap (boş: otomatik giriş yok)
    pub hesap: String,
    /// Hesabın şifresi gerekir (Windows)
    pub sifre_gerekir: bool,
    /// Bu bilgisayarda ayarlanamıyorsa nedeni (ör. giriş yöneticisi tanınmadı); boşsa ayarlanabilir
    pub hata: String,
}

impl Durum {
    /// `hesap` bu bilgisayarda var mı (büyük / küçük harf ayrımı yok; Windows hesap adları ayırmaz)?
    pub fn var(&self, hesap: &str) -> bool {
        self.hesaplar.iter().any(|h| h.eq_ignore_ascii_case(hesap))
    }
}

/// Otomatik giriş isteği. `hesap` boşsa otomatik giriş kapatılır.
#[derive(Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct Ayar {
    pub hesap: String,
    /// Windows hesabının şifresi (Linux'ta kullanılmaz)
    pub sifre: String,
}

/// Şifre günlüklere yazılmasın.
impl std::fmt::Debug for Ayar {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Ayar").field("hesap", &self.hesap).field("sifre", &"***").finish()
    }
}

impl Ayar {
    pub fn kapat() -> Ayar {
        Ayar::default()
    }
}

/// Hesap adı geçerli mi? Boşluk ve kontrol karakteri içermeyen, makul uzunlukta bir ad (Windows'ta
/// `ALAN\hesap` da olur). Komut satırına ya da yapılandırma dosyasına yazılmadan önce denetlenir.
pub fn gecerli_hesap(hesap: &str) -> bool {
    !hesap.is_empty()
        && hesap.len() <= 104
        && !hesap.eq_ignore_ascii_case("root")
        && !hesap.eq_ignore_ascii_case("SYSTEM")
        && hesap.chars().all(|c| !c.is_control() && !c.is_whitespace() && !matches!(c, '=' | '"' | '\'' | ':' | '/' | '['))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn account_names() {
        for ok in ["ogrenci", "Öğrenci", r"OKUL\ogrenci", "ali.veli", "user-1"] {
            assert!(gecerli_hesap(ok), "{ok}");
        }
        for bad in ["", "root", "SYSTEM", "a b", "a\nb", "a=b", "x\"y", "[Seat:*]", "../x", &"a".repeat(105)] {
            assert!(!gecerli_hesap(bad), "{bad:?}");
        }
    }

    #[test]
    fn password_is_not_printed() {
        let a = Ayar { hesap: "ogrenci".into(), sifre: "gizli123".into() };
        assert!(!format!("{a:?}").contains("gizli123"));
    }

    #[test]
    fn account_lookup_ignores_case() {
        let d = Durum { hesaplar: vec!["Ogrenci".into()], ..Default::default() };
        assert!(d.var("ogrenci"));
        assert!(!d.var("ogretmen"));
    }
}
