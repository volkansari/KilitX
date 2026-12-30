//! Ders zilleri: hangi zil ne zaman çalar, melodisi nedir.
//!
//! Üç zil vardır: öğrenci giriş (dersten birkaç dakika önce), öğretmen giriş (ders başlarken) ve ders bitiş.
//! Her birinin melodisi panelde seçilir: hazır melodilerden biri ([`crate::bell::MELODILER`]) ya da panele yüklenen
//! bir WAV / MP3 dosyası. Ayarlar yapılandırma paketiyle istemcilere gider; istemci zilleri kendisi çalar.

use serde::{Deserialize, Serialize};

use crate::models::{Lesson, Settings};

/// İstemcilerin yüklenen melodileri çekerken kullandığı klasör adı (`transfer::fetch_file`).
pub const ZIL_FETCH_FOLDER: &str = "__zil__";
/// Yüklenebilen en büyük melodi dosyası.
pub const EN_BUYUK_DOSYA: u64 = 20 * 1024 * 1024;
/// Yüklenen melodiyi gösteren değerin ön eki (`dosya:12.mp3`)
const DOSYA: &str = "dosya:";
/// Elle çalınan zil (panel, telefon)
pub const EL: &str = "el";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Zil {
    OgrenciGiris,
    OgretmenGiris,
    DersBitis,
}

impl Zil {
    pub const HEPSI: [Zil; 3] = [Zil::OgrenciGiris, Zil::OgretmenGiris, Zil::DersBitis];

    /// Değişmeyen kimlik (eklentilere `KILITX_ZIL` ile bildirilir).
    pub fn kimlik(self) -> &'static str {
        match self {
            Zil::OgrenciGiris => "ogrenci",
            Zil::OgretmenGiris => "ogretmen",
            Zil::DersBitis => "bitis",
        }
    }

    pub fn ad(self) -> &'static str {
        match self {
            Zil::OgrenciGiris => crate::tr!("Öğrenci giriş zili"),
            Zil::OgretmenGiris => crate::tr!("Öğretmen giriş zili"),
            Zil::DersBitis => crate::tr!("Ders bitiş zili"),
        }
    }
}

/// Panele yüklenmiş melodi dosyası.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Melodi {
    /// Diskteki ad (`<no>.mp3` ya da `<no>.wav`)
    pub dosya: String,
    /// Öğretmenin gördüğü ad
    pub ad: String,
    pub boyut: u64,
}

impl Melodi {
    /// Zil ayarında bu melodiyi gösteren değer.
    pub fn deger(&self) -> String {
        format!("{DOSYA}{}", self.dosya)
    }

    /// Ağdan gelen ada güvenilmez: yalnızca `<rakamlar>.mp3` / `<rakamlar>.wav`.
    pub fn gecerli(&self) -> bool {
        self.boyut <= EN_BUYUK_DOSYA
            && self.dosya.rsplit_once('.').is_some_and(|(no, uz)| {
                (1..=20).contains(&no.len()) && no.bytes().all(|b| b.is_ascii_digit()) && matches!(uz, "mp3" | "wav")
            })
    }
}

impl Settings {
    /// Zilin melodisi (hazır melodinin kimliği ya da `dosya:<ad>`; boş: klasik).
    pub fn melody(&self, z: Zil) -> &str {
        match z {
            Zil::OgrenciGiris => &self.melody_student,
            Zil::OgretmenGiris => &self.melody_teacher,
            Zil::DersBitis => &self.melody_end,
        }
    }

    /// `value` yüklenmiş bir dosyayı gösteriyorsa kaydı.
    pub fn melody_file(&self, value: &str) -> Option<&Melodi> {
        let dosya = value.strip_prefix(DOSYA)?;
        self.melodies.iter().find(|m| m.dosya == dosya && m.gecerli())
    }

    /// Günün bu dakikasında çalacak zil. Aynı dakikaya birden çok zil düşerse biri çalar:
    /// önce ders bitişi, sonra öğretmen girişi.
    pub fn bell_at(&self, lessons: &[Lesson], minute: u32) -> Option<Zil> {
        const GUN: u32 = 24 * 60;
        let once = self.student_entry_minutes.clamp(1, 60);
        if self.bell_at_lesson_end && lessons.iter().any(|l| l.end_min == minute) {
            Some(Zil::DersBitis)
        } else if self.bell_at_lesson_start && lessons.iter().any(|l| l.start_min == minute) {
            Some(Zil::OgretmenGiris)
        } else if self.bell_at_student_entry && lessons.iter().any(|l| (l.start_min + GUN - once) % GUN == minute) {
            Some(Zil::OgrenciGiris)
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bells_follow_the_timetable() {
        let l = [Lesson::new(510, 550), Lesson::new(560, 600), Lesson::new(602, 640)];
        let mut s = Settings { bell_at_lesson_end: true, bell_at_lesson_start: true, bell_at_student_entry: true, ..Default::default() };
        assert_eq!(s.student_entry_minutes, 2);
        assert_eq!(s.bell_at(&l, 508), Some(Zil::OgrenciGiris));
        assert_eq!(s.bell_at(&l, 510), Some(Zil::OgretmenGiris));
        assert_eq!(s.bell_at(&l, 550), Some(Zil::DersBitis));
        assert_eq!(s.bell_at(&l, 551), None);
        // 600: hem ders bitişi hem sonraki dersin öğrenci girişi
        assert_eq!(s.bell_at(&l, 600), Some(Zil::DersBitis));
        s.bell_at_lesson_end = false;
        assert_eq!(s.bell_at(&l, 600), Some(Zil::OgrenciGiris));
        s.bell_at_student_entry = false;
        assert_eq!(s.bell_at(&l, 600), None);
        assert_eq!(s.bell_at(&[], 510), None);
        // Gece yarısından hemen sonraki ders
        s.bell_at_student_entry = true;
        s.student_entry_minutes = 5;
        assert_eq!(s.bell_at(&[Lesson::new(2, 40)], 1437), Some(Zil::OgrenciGiris));
    }

    #[test]
    fn old_settings_keep_their_bells() {
        let s: Settings = serde_json::from_str(r#"{"bell_at_lesson_end":true,"bell_at_lesson_start":true}"#).unwrap();
        assert!(s.bell_at_lesson_end && s.bell_at_lesson_start && !s.bell_at_student_entry);
        assert_eq!(s.melody(Zil::DersBitis), "");
    }

    #[test]
    fn only_known_safe_files() {
        let m = Melodi { dosya: "12.mp3".into(), ad: "Marş".into(), boyut: 5 };
        let s = Settings { melodies: vec![m.clone()], ..Default::default() };
        assert_eq!(s.melody_file(&m.deger()), Some(&m));
        assert_eq!(s.melody_file("dosya:13.mp3"), None);
        assert_eq!(s.melody_file("elise"), None);
        for kotu in ["../12.mp3", "12.exe", ".mp3", "a.wav", "", "12.mp3/x"] {
            assert!(!Melodi { dosya: kotu.into(), ..m.clone() }.gecerli(), "{kotu}");
        }
        assert!(!Melodi { boyut: EN_BUYUK_DOSYA + 1, ..m }.gecerli());
    }
}
