//! Zil ayarları (Ayarlar → Genel → "Ders Zilleri") ve yüklenen melodi dosyaları.
//!
//! Dosyalar yönetim bilgisayarında `zil_source_dir()` altında `<no>.mp3` / `<no>.wav` adıyla saklanır; liste
//! ayarlarla (`Settings::melodies`) istemcilere gider, istemciler dosyaları yönetimin dosya portundan çeker.

use std::fs;
use std::path::{Path, PathBuf};

use eframe::egui::{self, RichText};
use kilitx_common::bell::{self, MELODILER};
use kilitx_common::models::Settings;
use kilitx_common::util::{human_size, zil_source_dir};
use kilitx_common::zil::{Melodi, Zil, EN_BUYUK_DOSYA};
use kilitx_common::{i18n, tr};

use crate::state::{lock, SharedRef};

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
fn melody_name(s: &Settings, value: &str) -> String {
    if let Some(m) = s.melody_file(value) {
        return format!("🎵 {}", m.ad);
    }
    let (_, ad) = MELODILER.iter().find(|(id, _)| *id == value).unwrap_or(&MELODILER[0]);
    i18n::t(ad).to_string()
}

/// Zil satırları: açık / kapalı, melodi ve dinleme.
pub fn ui(ui: &mut egui::Ui, s: &mut Settings, sh: &SharedRef, msg: &mut Option<(bool, String)>) {
    egui::Grid::new("ziller").num_columns(3).spacing([12.0, 6.0]).show(ui, |ui| {
        for z in Zil::HEPSI {
            let acik = match z {
                Zil::OgrenciGiris => &mut s.bell_at_student_entry,
                Zil::OgretmenGiris => &mut s.bell_at_lesson_start,
                Zil::DersBitis => &mut s.bell_at_lesson_end,
            };
            ui.checkbox(acik, z.ad());
            let mut secili = s.melody(z).to_string();
            egui::ComboBox::from_id_salt(("melodi", z.kimlik())).width(230.0).selected_text(melody_name(s, &secili)).show_ui(ui, |ui| {
                for (id, ad) in MELODILER {
                    ui.selectable_value(&mut secili, id.to_string(), i18n::t(ad));
                }
                for m in &s.melodies {
                    ui.selectable_value(&mut secili, m.deger(), format!("🎵 {}", m.ad));
                }
            });
            if ui.button(tr!("▶ Dinle")).on_hover_text(tr!("Yalnızca bu bilgisayarda çalar")).clicked() {
                bell::preview(s, &secili, &zil_source_dir());
            }
            match z {
                Zil::OgrenciGiris => s.melody_student = secili,
                Zil::OgretmenGiris => s.melody_teacher = secili,
                Zil::DersBitis => s.melody_end = secili,
            }
            ui.end_row();
        }
    });
    ui.horizontal(|ui| {
        ui.label(tr!("Öğrenci giriş zili dersten kaç dakika önce çalsın:"));
        ui.add(egui::DragValue::new(&mut s.student_entry_minutes).range(1..=60));
    });
    ui.weak(tr!("Öğretmen giriş zili ders başlarken, ders bitiş zili ders biterken çalar."));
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
        let deger = s.melodies.remove(i).deger();
        for v in [&mut s.melody_student, &mut s.melody_teacher, &mut s.melody_end] {
            if *v == deger {
                v.clear();
            }
        }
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
        let _ = fs::remove_dir_all(&dir);
    }
}
