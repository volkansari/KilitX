//! Panelin eklenti kitaplığı: öğrenci bilgisayarlarının eklenti klasörüne uzaktan kurulacak eklentiler.
//!
//! - Eklenenler `data_dir()/eklenti-kitapligi/<kimlik>` klasöründe saklanır.
//! - Kurulum programıyla gelenler (AKAC) panelin yanındaki `hazir-eklentiler` klasöründedir.
//!
//! Kurarken dosya listesi çıkarılır ve özeti imzalanır (bkz. `kilitx_common::yerel_eklenti`); dosyaları
//! bilgisayarlardaki KilitX servisi panelin dosya portundan çeker.

use std::fs;
use std::path::{Path, PathBuf};

use kilitx_common::tr;
use kilitx_common::yerel_eklenti::{gecerli_id, kur, paketle, sil, tara, yolu_sil, Eklenti, Paket, YerelIslem};

fn dizin() -> PathBuf {
    kilitx_common::util::data_dir().join("eklenti-kitapligi")
}

fn hazir_dizin() -> Option<PathBuf> {
    std::env::current_exe().ok()?.parent().map(|d| d.join("hazir-eklentiler"))
}

/// Kitaplıktaki eklentiler; `true`: KilitX ile gelen (silinemez). Aynı kimlikte eklenmiş olan öne geçer.
pub fn kitaplik() -> Vec<(Eklenti, bool)> {
    kitaplik_oku(&dizin(), hazir_dizin().as_deref())
}

fn kitaplik_oku(eklenen: &Path, hazir: Option<&Path>) -> Vec<(Eklenti, bool)> {
    let mut v: Vec<(Eklenti, bool)> = tara(eklenen).0.into_iter().map(|e| (e, false)).collect();
    for e in hazir.map(|h| tara(h).0).unwrap_or_default() {
        if !v.iter().any(|(x, _)| x.tanim.id == e.tanim.id) {
            v.push((e, true));
        }
    }
    v.sort_by_key(|(e, _)| e.tanim.ad.to_lowercase());
    v
}

/// Seçilen `eklenti.json` ya da programı kitaplığa ekler (aynı kimlikteki eskisinin yerine). Dönen: adı
pub fn ekle(kaynak: &Path) -> Result<String, String> {
    kur(kaynak, &dizin(), &yolu_sil)
}

/// Eklentiyi kitaplıktan siler; bilgisayarlardaki kurulu eklentiye dokunmaz.
pub fn cikar(id: &str) -> Result<String, String> {
    let _ = fs::remove_file(liste_yolu(&dizin(), id));
    sil(id, &dizin(), &yolu_sil)
}

/// Kurulacak eklentinin dosya listesi (noktayla başlayan klasör taranmaz).
fn liste_yolu(dizin: &Path, id: &str) -> PathBuf {
    dizin.join(".paketler").join(format!("{id}.json"))
}

fn bul(id: &str) -> Option<Eklenti> {
    kitaplik().into_iter().map(|(e, _)| e).find(|e| e.tanim.id == id)
}

/// Dosya listesini çıkarıp dağıtıma hazırlar. Dönen: bilgisayarlara gönderilecek işlem
pub fn hazirla(id: &str) -> Result<YerelIslem, String> {
    let e = bul(id).ok_or_else(|| tr!("Böyle bir eklenti yok: {ad}", ad = id))?;
    liste_yaz(&e, &dizin())
}

fn liste_yaz(e: &Eklenti, dizin: &Path) -> Result<YerelIslem, String> {
    let ham = serde_json::to_vec(&paketle(e)?).map_err(|e| e.to_string())?;
    let yol = liste_yolu(dizin, &e.tanim.id);
    if let Some(k) = yol.parent() {
        fs::create_dir_all(k).map_err(|e| e.to_string())?;
    }
    fs::write(&yol, &ham).map_err(|e| e.to_string())?;
    Ok(YerelIslem::Kur { liste: kilitx_common::crypto::sha256_hex(&ham) })
}

/// Servisin istediği dosya: `<kimlik>.paket` (liste) ya da `<kimlik>.<sıra>` (listedeki dosya).
pub fn fetch_path(ad: &str) -> Option<PathBuf> {
    dosya_yolu(ad, &dizin(), bul)
}

fn dosya_yolu(ad: &str, dizin: &Path, bul: impl Fn(&str) -> Option<Eklenti>) -> Option<PathBuf> {
    let (id, sira) = ad.split_once('.').filter(|(id, _)| gecerli_id(id))?;
    let liste = liste_yolu(dizin, id);
    let yol = if sira == "paket" {
        liste
    } else {
        // Liste `paketle` ile denetlendi: yollar eklentinin klasöründen çıkamaz.
        let paket: Paket = serde_json::from_slice(&fs::read(liste).ok()?).ok()?;
        paket.denetle().ok()?;
        let d = paket.dosyalar.get(sira.parse::<usize>().ok()?)?;
        let e = bul(id)?;
        if e.yol.is_dir() {
            e.yol.join(&d.yol)
        } else {
            e.yol
        }
    };
    yol.is_file().then_some(yol)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn eklenti_kitapligi() {
        let kok = std::env::temp_dir().join(format!("kilitx-kitaplik-{}", std::process::id()));
        let _ = fs::remove_dir_all(&kok);
        let (eklenen, hazir, kaynak) = (kok.join("eklenen"), kok.join("hazir"), kok.join("kaynak"));
        let yaz = |k: &Path, id: &str, surum: &str| {
            fs::create_dir_all(k).unwrap();
            fs::write(k.join("eklenti.json"), format!(r#"{{"id":"{id}","ad":"{id}","surum":"{surum}","program":"a.exe"}}"#)).unwrap();
            fs::write(k.join("a.exe"), surum).unwrap();
        };
        yaz(&hazir.join("akac"), "akac", "1");
        yaz(&hazir.join("diger"), "diger", "1");
        yaz(&kaynak, "akac", "2");
        kur(&kaynak.join("eklenti.json"), &eklenen, &yolu_sil).unwrap();
        let v = kitaplik_oku(&eklenen, Some(&hazir));
        let ozet: Vec<_> = v.iter().map(|(e, h)| (e.tanim.id.as_str(), e.tanim.surum.as_str(), *h)).collect();
        assert_eq!(ozet, [("akac", "2", false), ("diger", "1", true)]);

        let akac = v[0].0.clone();
        let YerelIslem::Kur { liste } = liste_yaz(&akac, &eklenen).unwrap() else { panic!() };
        let bul = |id: &str| (id == "akac").then(|| akac.clone());
        let oku = |ad: &str| dosya_yolu(ad, &eklenen, bul).map(|p| fs::read(p).unwrap());
        assert_eq!(kilitx_common::crypto::sha256_hex(&oku("akac.paket").unwrap()), liste);
        assert_eq!(oku("akac.0").unwrap(), b"2");
        assert!(oku("akac.1").is_some());
        for yok in ["akac.2", "akac", "diger.paket", "../akac.paket", "akac./../x", ""] {
            assert!(oku(yok).is_none(), "{yok}");
        }
        // Liste klasörü eklenti sayılmaz.
        assert_eq!(kitaplik_oku(&eklenen, None).len(), 1);
        sil("akac", &eklenen, &yolu_sil).unwrap();
        assert!(kitaplik_oku(&eklenen, None).is_empty());
        let _ = fs::remove_dir_all(&kok);
    }
}
