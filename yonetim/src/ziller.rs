//! Zil ayarları (Ayarlar → Genel → "Ders Zilleri") ve yüklenen melodi dosyaları. Tek bir bilgisayarın zilleri
//! [`crate::win_bilgisayar`] içinde, buradaki seçim kutularıyla ayarlanır.
//!
//! Dosyalar yönetim bilgisayarında `zil_source_dir()` altında `<no>.mp3` / `<no>.wav` adıyla saklanır; liste
//! ayarlarla (`Settings::melodies`) istemcilere gider, istemciler dosyaları yönetimin dosya portundan çeker.

use std::fs;
use std::path::{Path, PathBuf};

use eframe::egui::{self, RichText};
use kilitx_common::bell::{self, MELODILER};
use kilitx_common::models::Settings;
use kilitx_common::util::{human_size, zil_source_dir};
use kilitx_common::zil::{ders_melodisi_yaz, DersMelodisi, Melodi, Zil, EN_BUYUK_DOSYA};
use kilitx_common::{i18n, tr};

use crate::state::{lock, Shared, SharedRef};

/// İstemcinin istediği melodinin yolu. Yalnızca kayıtlı melodiler verilir.
pub fn fetch_path(sh: &SharedRef, name: &str) -> Option<PathBuf> {
    let known = lock(sh).data.settings.melodies.iter().any(|m| m.dosya == name && m.gecerli());
    let p = zil_source_dir().join(name);
    (known && p.is_file()).then_some(p)
}

/// Dosyayı `dir` klasörüne `<no>.<uzantı>` adıyla kopyalar.
fn copy_melody(src: &Path, no: u64, dir: &Path) -> Result<Melodi, String> {
    let ad = src.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let uzanti = src.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    if !matches!(uzanti.as_str(), "mp3" | "wav") {
        return Err(tr!("{dosya}: yalnızca MP3 ve WAV dosyaları zil olabilir", dosya = ad));
    }
    let boyut = fs::metadata(src).map_err(|e| format!("{ad}: {e}"))?.len();
    if boyut == 0 || boyut > EN_BUYUK_DOSYA {
        return Err(tr!("{dosya}: dosya boş ya da {sinir} sınırından büyük", dosya = ad, sinir = human_size(EN_BUYUK_DOSYA)));
    }
    let dosya = format!("{no}.{uzanti}");
    fs::copy(src, dir.join(&dosya)).map_err(|e| tr!("{dosya}: kopyalanamadı: {hata}", dosya = ad, hata = e))?;
    let ad = src.file_stem().map(|n| n.to_string_lossy().to_string()).unwrap_or(ad);
    Ok(Melodi { dosya, ad, boyut })
}

/// Listede olmayan melodi dosyalarını siler (ayarlar kaydedilince).
pub fn prune(s: &Settings) {
    for e in fs::read_dir(zil_source_dir()).into_iter().flatten().flatten() {
        if !s.melodies.iter().any(|m| e.file_name().to_string_lossy() == m.dosya.as_str()) {
            let _ = fs::remove_file(e.path());
        }
    }
}

/// Melodi seçim kutusunda görünen ad.
pub fn melody_name(s: &Settings, value: &str) -> String {
    if let Some(m) = s.melody_file(value) {
        return format!("🎵 {}", m.ad);
    }
    let (_, ad) = MELODILER.iter().find(|(id, _)| *id == value).unwrap_or(&MELODILER[0]);
    i18n::t(ad).to_string()
}

/// Uzun dosya adı kutuyu ve tabloyu genişletmesin diye en çok `n` karakter.
fn kisa(metin: &str, n: usize) -> String {
    if metin.chars().count() <= n {
        return metin.to_string();
    }
    metin.chars().take(n.saturating_sub(1)).chain(['…']).collect()
}

/// Melodi seçim kutusu. `deger` `None`: seçilenlerde farklı; `Some(None)`: seçilmemiş. `bos`: seçilmemiş
/// durumun metni (yoksa bu seçenek gösterilmez). Dönen: yeni seçim.
pub fn melodi_kutusu(
    ui: &mut egui::Ui,
    salt: impl std::hash::Hash,
    s: &Settings,
    deger: Option<Option<&str>>,
    bos: Option<&str>,
    genislik: f32,
) -> Option<Option<String>> {
    let metin = match (deger, bos) {
        (None, _) => tr!("(farklı)").to_string(),
        (Some(Some(v)), None) => melody_name(s, v),
        (Some(Some(v)), _) if s.melodi_var(v) => melody_name(s, v),
        (_, bos) => bos.unwrap_or_default().to_string(),
    };
    let mut yeni = None;
    egui::ComboBox::from_id_salt(salt).width(genislik).selected_text(kisa(&metin, (genislik / 6.2) as usize)).show_ui(ui, |ui| {
        if let Some(b) = bos {
            if ui.selectable_label(deger == Some(None), b).clicked() {
                yeni = Some(None);
            }
        }
        let hazir = MELODILER.iter().map(|(id, _)| id.to_string());
        for id in hazir.chain(s.melodies.iter().map(Melodi::deger)) {
            if ui.selectable_label(deger == Some(Some(id.as_str())), melody_name(s, &id)).clicked() {
                yeni = Some(Some(id));
            }
        }
    });
    yeni
}

/// Melodiyi yalnızca bu bilgisayarda çalan düğme.
pub fn dinle_dugmesi(ui: &mut egui::Ui, s: &Settings, melodi: &str, metin: &str) {
    if ui.button(metin).on_hover_text(tr!("Yalnızca bu bilgisayarda çalar")).clicked() {
        bell::preview(s, melodi, &zil_source_dir());
    }
}

/// Ders programındaki en çok ders sayısı (günlere özel programlar dahil).
pub fn ders_sayisi(s: &Shared) -> usize {
    s.data.day_lessons.values().map(Vec::len).chain([s.data.lessons.len()]).max().unwrap_or(0)
}

/// Her ders için ayrı melodi tablosu (kapalı başlar). `secim`: hücrenin değeri (`None`: seçilenlerde farklı, boş:
/// seçilmemiş). `taban`: seçilmemiş hücrede geçerli ayarlar (`None`: seçilenlerde farklı). Dönen: değişen hücre.
pub fn ders_tablosu(
    ui: &mut egui::Ui,
    salt: &str,
    s: &Settings,
    dersler: usize,
    taban: Option<&Settings>,
    secim: impl Fn(usize, Zil) -> Option<String>,
) -> Option<(usize, Zil, String)> {
    let mut degisen = None;
    egui::CollapsingHeader::new(tr!("🎼 Her ders için ayrı melodi")).id_salt(salt).show(ui, |ui| {
        if dersler == 0 {
            ui.weak(tr!("Ders programında ders yok."));
            return;
        }
        ui.weak(tr!("Melodisi seçilmeyen derste yukarıdaki melodi çalar."));
        egui::Grid::new((salt, "tablo")).num_columns(4).striped(true).spacing([12.0, 4.0]).show(ui, |ui| {
            ui.label("");
            for z in Zil::HEPSI {
                ui.strong(z.ad());
            }
            ui.end_row();
            for i in 0..dersler {
                ui.label(tr!("{n}. ders", n = i + 1));
                for z in Zil::HEPSI {
                    let deger = secim(i, z);
                    let genel = taban.map(|t| t.lesson_melody(z, Some(i)));
                    let bos = match genel {
                        Some(m) => tr!("Seçilmedi ({melodi})", melodi = melody_name(s, m)),
                        None => tr!("Seçilmedi").to_string(),
                    };
                    ui.horizontal(|ui| {
                        let v = deger.as_deref().map(|v| Some(v).filter(|v| !v.is_empty()));
                        if let Some(y) = melodi_kutusu(ui, (salt, i, z.kimlik()), s, v, Some(&bos), 175.0) {
                            degisen = Some((i, z, y.unwrap_or_default()));
                        }
                        dinle_dugmesi(ui, s, v.flatten().or(genel).unwrap_or_default(), "▶");
                    });
                }
                ui.end_row();
            }
        });
    });
    degisen
}

/// Hücrenin değeri: `ders`e özel melodi (boş: seçilmemiş).
pub fn ders_melodisi(v: &[DersMelodisi], ders: usize, z: Zil) -> &str {
    v.get(ders).map_or("", |d| d.get(z))
}

/// Zil satırları: açık / kapalı, melodi ve dinleme.
pub fn ui(ui: &mut egui::Ui, s: &mut Settings, sh: &SharedRef, msg: &mut Option<(bool, String)>) {
    egui::Grid::new("ziller").num_columns(3).spacing([12.0, 6.0]).show(ui, |ui| {
        for z in Zil::HEPSI {
            ui.checkbox(s.bell_enabled_mut(z), z.ad());
            if let Some(Some(m)) = melodi_kutusu(ui, ("melodi", z.kimlik()), s, Some(Some(s.melody(z))), None, 230.0) {
                *s.melody_mut(z) = m;
            }
            dinle_dugmesi(ui, s, s.melody(z), tr!("▶ Dinle"));
            ui.end_row();
        }
    });
    ui.horizontal(|ui| {
        ui.label(tr!("Öğrenci giriş zili dersten kaç dakika önce çalsın:"));
        ui.add(egui::DragValue::new(&mut s.student_entry_minutes).range(1..=60));
    });
    ui.weak(tr!("Öğretmen giriş zili ders başlarken, ders bitiş zili ders biterken çalar."));
    let dersler = ders_sayisi(&lock(sh));
    let taban = Settings { lesson_melodies: Vec::new(), ..s.clone() };
    let secim = |i, z| Some(ders_melodisi(&s.lesson_melodies, i, z).to_string());
    if let Some((i, z, m)) = ders_tablosu(ui, "genel-ders-zilleri", s, dersler, Some(&taban), secim) {
        ders_melodisi_yaz(&mut s.lesson_melodies, i, z, &m);
    }
    ui.weak(tr!("Tek tek bilgisayarlar için \"🖥 Bilgisayarlar\" sekmesinden farklı ayarlanabilir."));
    ui.add_space(4.0);
    if ui.button(tr!("➕ Melodi yükle (MP3, WAV)…")).clicked() {
        if let Some(paths) = rfd::FileDialog::new().set_title(tr!("Zil melodisi seçin")).add_filter("MP3, WAV", &["mp3", "wav"]).pick_files() {
            for p in paths {
                let no = {
                    let mut d = lock(sh);
                    let no = d.next_id();
                    d.save();
                    no
                };
                match copy_melody(&p, no, &zil_source_dir()) {
                    Ok(m) => {
                        *msg = Some((true, tr!("{dosya} eklendi. Zilin melodisi olarak seçip kaydedin.", dosya = m.ad)));
                        s.melodies.push(m);
                    }
                    Err(e) => *msg = Some((false, e)),
                }
            }
        }
    }
    let mut silinen = None;
    for (i, m) in s.melodies.iter().enumerate() {
        ui.horizontal(|ui| {
            ui.label(RichText::new(format!("🎵 {}", m.ad)));
            ui.weak(human_size(m.boyut));
            if ui.small_button("🗑").on_hover_text(tr!("Melodiyi sil")).clicked() {
                silinen = Some(i);
            }
        });
    }
    if let Some(i) = silinen {
        s.melodies.remove(i);
        s.eski_melodileri_sil();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copies_only_small_sound_files() {
        let dir = std::env::temp_dir().join(format!("kilitx-ziller-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let (mp3, exe, bos) = (dir.join("Okul Marşı.MP3"), dir.join("a.exe"), dir.join("b.wav"));
        fs::write(&mp3, b"abc").unwrap();
        fs::write(&exe, b"abc").unwrap();
        fs::write(&bos, b"").unwrap();
        let m = copy_melody(&mp3, 7, &dir).unwrap();
        assert_eq!((m.dosya.as_str(), m.ad.as_str(), m.boyut), ("7.mp3", "Okul Marşı", 3));
        assert!(m.gecerli() && dir.join("7.mp3").is_file());
        assert!(copy_melody(&exe, 8, &dir).is_err());
        assert!(copy_melody(&bos, 9, &dir).is_err());
        let s = Settings { melodies: vec![m.clone()], ..Default::default() };
        assert_eq!(melody_name(&s, &m.deger()), "🎵 Okul Marşı");
        assert_eq!(melody_name(&s, "dosya:99.mp3"), melody_name(&s, ""));
        assert_eq!((kisa("Şarkı", 5).as_str(), kisa("Şarkılar", 5).as_str()), ("Şarkı", "Şark…"));
        let _ = fs::remove_dir_all(&dir);
    }
}
