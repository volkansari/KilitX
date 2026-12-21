//! Öğrenci bilgisayarındaki uygulamalar: liste ve uzaktan (arka planda, soru sormadan) kaldırma.
//!
//! - Bilgisayardaki KilitX servisi kurulu uygulamaları bildirir (Windows: kayıt defterindeki kaldırma
//!   kayıtları, yalnızca HKLM; Linux: masaüstü kısayolu olan Debian paketleri ve Flatpak uygulamaları).
//!   Panele `ClientInfo` ile, telefonlara buluttaki bilgisayar durumuyla gider.
//! - Panel kaldırma komutunu ([`KaldirKomut`]) hedef bilgisayarın servis kimliğine ve zamana bağlı olarak
//!   imzalar; telefon yönetici anahtarıyla şifreli bir komut ([`crate::bulut::Komut::UygulamaKaldir`]) yazar.
//!   Kaldırmayı yalnızca servis yapar. KilitX'in kendisi ve eklentileri listede yoktur, kaldırılamaz.
//! - Uygulamalar adlarıyla seçilir: aynı uygulamanın kayıt adı bilgisayardan bilgisayara (sürüme göre)
//!   değişebilir, görünen adı değişmez.

use serde::{Deserialize, Serialize};

/// Kurulu bir uygulama.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct Uygulama {
    /// Görünen ad (kaldırma komutu bununla seçer)
    pub ad: String,
    pub surum: String,
    pub yayinci: String,
    /// Soru sormadan kaldırılabilir mi (Windows'ta kaldırıcının sessiz kipi bilinmiyorsa `false`)
    pub sessiz: bool,
}

/// Panelin imzaladığı kaldırma komutu: kaldırılacak uygulamaların görünen adları.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct KaldirKomut {
    pub uygulamalar: Vec<String>,
    pub unix: i64,
}

/// Panel komutunun geçerli olduğu süre (saniye, saat farkı dahil).
pub const KOMUT_SURESI: i64 = 600;

const KOMUT_BAGLAMI: &[u8] = b"kilitx uygulama kaldirma v1";

/// Panelin imzasının kapsadığı metin: hedef bilgisayarın servis kimliği ve komutun tamamı.
pub fn komut_mesaji(service_pub: &[u8], k: &KaldirKomut) -> Vec<u8> {
    let mut m = KOMUT_BAGLAMI.to_vec();
    m.extend_from_slice(&(service_pub.len() as u32).to_be_bytes());
    m.extend_from_slice(service_pub);
    m.extend_from_slice(&serde_json::to_vec(k).expect("json"));
    m
}

/// Servis tarafı: komut sabitlenmiş panelden mi, bu bilgisayar için mi, süresi geçmemiş mi?
pub fn komut_dogrula(panel_pub: Option<&[u8]>, service_pub: &[u8], k: &KaldirKomut, now: i64, sig: &[u8]) -> Result<(), String> {
    let pin = panel_pub.ok_or(crate::tr!("Bu bilgisayar henüz bir yönetim paneline bağlanmamış (panel anahtarı yok)."))?;
    if (now - k.unix).abs() > KOMUT_SURESI {
        return Err(crate::tr!("Kaldırma komutunun süresi geçmiş (bilgisayarların saatini kontrol edin).").into());
    }
    if !crate::sign::verify_panel(pin, &komut_mesaji(service_pub, k), sig) {
        return Err(crate::tr!("Kaldırma komutu bu bilgisayarın yönetim panelince imzalanmamış; reddedildi.").into());
    }
    if k.uygulamalar.is_empty() || k.uygulamalar.len() > 100 {
        return Err(crate::tr!("Geçersiz uygulama listesi").into());
    }
    Ok(())
}

/// KilitX'in kendisi ve eklentileri: listede gösterilmez, kaldırılamaz (KilitX panelden kaldırılır).
pub fn korunan(ad_ya_da_paket: &str) -> bool {
    let a = ad_ya_da_paket.to_lowercase();
    a.contains("kilitx") || a.contains("labkilit") || a.contains("lab kilit") || matches!(a.as_str(), "lab-istemci" | "lab-yonetim" | "kilitx-yonetim")
}

/// Buluta yazılacak liste: kayıt boyutu sınırlı olduğundan adlar kısaltılır, liste kırpılır.
pub fn bulut_listesi(list: &[Uygulama]) -> Vec<Uygulama> {
    const EN_FAZLA: usize = 250;
    const AD: usize = 90;
    list.iter()
        .filter(|u| u.ad.chars().count() <= AD)
        .take(EN_FAZLA)
        .map(|u| Uygulama {
            ad: u.ad.clone(),
            surum: u.surum.chars().take(24).collect(),
            yayinci: String::new(),
            sessiz: u.sessiz,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sign::Identity;

    #[test]
    fn command_bound_to_panel_pc_and_time() {
        let panel = Identity::from_pkcs8(&Identity::generate_pkcs8().unwrap()).unwrap();
        let fake = Identity::from_pkcs8(&Identity::generate_pkcs8().unwrap()).unwrap();
        let (pc, other) = ([1u8; 32], [2u8; 32]);
        let now = 1_800_000_000;
        let k = KaldirKomut { uygulamalar: vec!["Oyun".into()], unix: now };
        let sig = panel.sign(&komut_mesaji(&pc, &k));
        let pin = panel.public();
        assert!(komut_dogrula(Some(&pin), &pc, &k, now + 30, &sig).is_ok());
        assert!(komut_dogrula(None, &pc, &k, now, &sig).is_err());
        assert!(komut_dogrula(Some(&pin), &other, &k, now, &sig).is_err());
        assert!(komut_dogrula(Some(&pin), &pc, &k, now + KOMUT_SURESI + 1, &sig).is_err());
        assert!(komut_dogrula(Some(&pin), &pc, &k, now, &fake.sign(&komut_mesaji(&pc, &k))).is_err());
        // İmzalandıktan sonra listeye uygulama eklenemez.
        let more = KaldirKomut { uygulamalar: vec!["Oyun".into(), "Tarayıcı".into()], unix: now };
        assert!(komut_dogrula(Some(&pin), &pc, &more, now, &sig).is_err());
        let empty = KaldirKomut { uygulamalar: vec![], unix: now };
        assert!(komut_dogrula(Some(&pin), &pc, &empty, now, &panel.sign(&komut_mesaji(&pc, &empty))).is_err());
    }

    #[test]
    fn kilitx_is_protected() {
        for p in ["KilitX", "kilitx-istemci", "kilitx-pano", "LabKilit", "lab-yonetim", "KilitX Pano 0.1"] {
            assert!(korunan(p), "{p}");
        }
        for p in ["Mozilla Firefox", "libreoffice-writer", "kilit"] {
            assert!(!korunan(p), "{p}");
        }
    }

    #[test]
    fn cloud_list_is_bounded() {
        let list: Vec<Uygulama> = (0..400).map(|i| Uygulama { ad: format!("Uygulama {i}"), surum: "1".repeat(40), yayinci: "x".into(), sessiz: true }).collect();
        let b = bulut_listesi(&list);
        assert_eq!(b.len(), 250);
        assert!(b.iter().all(|u| u.surum.len() == 24 && u.yayinci.is_empty()));
        assert!(serde_json::to_vec(&b).unwrap().len() < 30_000);
    }
}
