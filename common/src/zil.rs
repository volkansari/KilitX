//! Ders zilleri: hangi zil ne zaman çalar, melodisi nedir.
//!
//! Üç zil vardır: öğrenci giriş (dersten birkaç dakika önce), öğretmen giriş (ders başlarken) ve ders bitiş.
//! Her birinin melodisi panelde seçilir: hazır melodilerden biri ([`crate::bell::MELODILER`]) ya da panele yüklenen
//! bir WAV / MP3 dosyası. Melodi her ders için ayrıca, bunların hepsi tek bir bilgisayar için de seçilebilir. Geçerli
//! melodi sırayla: bilgisayarın o derse özel melodisi, bilgisayarın zil melodisi, genel ayarda derse özel melodi,
//! genel zil melodisi. Ayarlar yapılandırma paketiyle istemcilere gider; istemci zilleri kendisi çalar.

use serde::{Deserialize, Serialize};

use crate::models::{BilgisayarAyari, Lesson, Settings};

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

/// Bir dersin zil melodileri. Boş olanda zilin kendi melodisi çalar.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct DersMelodisi {
    pub ogrenci: String,
    pub ogretmen: String,
    pub bitis: String,
}

impl DersMelodisi {
    pub fn get(&self, z: Zil) -> &str {
        match z {
            Zil::OgrenciGiris => &self.ogrenci,
            Zil::OgretmenGiris => &self.ogretmen,
            Zil::DersBitis => &self.bitis,
        }
    }

    fn get_mut(&mut self, z: Zil) -> &mut String {
        match z {
            Zil::OgrenciGiris => &mut self.ogrenci,
            Zil::OgretmenGiris => &mut self.ogretmen,
            Zil::DersBitis => &mut self.bitis,
        }
    }
}

/// `ders`in (0: ilk ders) melodisini yazar; boş değer seçimi kaldırır.
pub fn ders_melodisi_yaz(v: &mut Vec<DersMelodisi>, ders: usize, z: Zil, deger: &str) {
    if v.len() <= ders {
        v.resize(ders + 1, DersMelodisi::default());
    }
    *v[ders].get_mut(z) = deger.to_string();
    kisalt(v);
}

/// Sondaki boş dersler saklanmaz.
fn kisalt(v: &mut Vec<DersMelodisi>) {
    while v.last().is_some_and(|d| *d == DersMelodisi::default()) {
        v.pop();
    }
}

fn eskileri_sil(v: &mut Vec<DersMelodisi>, var: impl Fn(&str) -> bool) {
    for d in v.iter_mut() {
        for z in Zil::HEPSI {
            if !var(d.get(z)) {
                d.get_mut(z).clear();
            }
        }
    }
    kisalt(v);
}

impl BilgisayarAyari {
    /// Bu bilgisayarın zil melodisi (`None`: genel ayar).
    pub fn melody(&self, z: Zil) -> Option<&str> {
        match z {
            Zil::OgrenciGiris => self.melody_student.as_deref(),
            Zil::OgretmenGiris => self.melody_teacher.as_deref(),
            Zil::DersBitis => self.melody_end.as_deref(),
        }
    }

    pub fn melody_mut(&mut self, z: Zil) -> &mut Option<String> {
        match z {
            Zil::OgrenciGiris => &mut self.melody_student,
            Zil::OgretmenGiris => &mut self.melody_teacher,
            Zil::DersBitis => &mut self.melody_end,
        }
    }

    pub fn bell_enabled_mut(&mut self, z: Zil) -> &mut Option<bool> {
        match z {
            Zil::OgrenciGiris => &mut self.bell_at_student_entry,
            Zil::OgretmenGiris => &mut self.bell_at_lesson_start,
            Zil::DersBitis => &mut self.bell_at_lesson_end,
        }
    }

    /// Genel ayardan farklı zil ayarlarının sayısı.
    pub fn ozel_zil_sayisi(&self) -> usize {
        let acik = [self.bell_at_student_entry, self.bell_at_lesson_start, self.bell_at_lesson_end];
        let ders = self.lesson_melodies.iter().flat_map(|d| Zil::HEPSI.map(|z| !d.get(z).is_empty())).filter(|v| *v).count();
        acik.iter().flatten().count()
            + Zil::HEPSI.iter().filter(|z| self.melody(**z).is_some()).count()
            + usize::from(self.student_entry_minutes.is_some())
            + ders
    }

    /// Melodi ve dakika ayarlarını `s`ye uygular. Silinmiş dosyayı gösteren seçim yok sayılır: genel zil çalar.
    pub(crate) fn apply_bells(&self, s: &mut Settings) {
        if let Some(n) = self.student_entry_minutes {
            s.student_entry_minutes = n;
        }
        for z in Zil::HEPSI {
            if let Some(m) = self.melody(z).filter(|m| s.melodi_var(m)) {
                *s.melody_mut(z) = m.to_string();
                // Bilgisayarın kendi zili, genel ayarın derse özel melodilerinden önce gelir.
                s.lesson_melodies.iter_mut().for_each(|d| d.get_mut(z).clear());
            }
        }
        kisalt(&mut s.lesson_melodies);
        for (i, d) in self.lesson_melodies.iter().enumerate() {
            for z in Zil::HEPSI {
                let m = d.get(z);
                if !m.is_empty() && s.melodi_var(m) {
                    ders_melodisi_yaz(&mut s.lesson_melodies, i, z, m);
                }
            }
        }
    }

    /// Panelden silinmiş dosyaları gösteren seçimleri kaldırır.
    pub fn eski_melodileri_sil(&mut self, general: &Settings) {
        for z in Zil::HEPSI {
            let m = self.melody_mut(z);
            if m.as_deref().is_some_and(|m| !general.melodi_var(m)) {
                *m = None;
            }
        }
        eskileri_sil(&mut self.lesson_melodies, |m| general.melodi_var(m));
    }
}

impl Settings {
    pub fn bell_enabled(&self, z: Zil) -> bool {
        match z {
            Zil::OgrenciGiris => self.bell_at_student_entry,
            Zil::OgretmenGiris => self.bell_at_lesson_start,
            Zil::DersBitis => self.bell_at_lesson_end,
        }
    }

    pub fn bell_enabled_mut(&mut self, z: Zil) -> &mut bool {
        match z {
            Zil::OgrenciGiris => &mut self.bell_at_student_entry,
            Zil::OgretmenGiris => &mut self.bell_at_lesson_start,
            Zil::DersBitis => &mut self.bell_at_lesson_end,
        }
    }

    pub fn melody_mut(&mut self, z: Zil) -> &mut String {
        match z {
            Zil::OgrenciGiris => &mut self.melody_student,
            Zil::OgretmenGiris => &mut self.melody_teacher,
            Zil::DersBitis => &mut self.melody_end,
        }
    }

    /// Zilin `ders`te (0: ilk ders) çalacak melodisi. Derse özel seçim yoksa zilin melodisi.
    pub fn lesson_melody(&self, z: Zil, ders: Option<usize>) -> &str {
        ders.and_then(|i| self.lesson_melodies.get(i))
            .map(|d| d.get(z))
            .filter(|m| !m.is_empty() && self.melodi_var(m))
            .unwrap_or_else(|| self.melody(z))
    }

    /// Değer hazır bir melodiyi ya da hâlâ yüklü olan bir dosyayı mı gösteriyor?
    pub fn melodi_var(&self, value: &str) -> bool {
        !value.starts_with(DOSYA) || self.melody_file(value).is_some()
    }

    /// Listeden çıkarılmış dosyaları gösteren seçimleri kaldırır.
    pub fn eski_melodileri_sil(&mut self) {
        let dosyalar = Settings { melodies: self.melodies.clone(), ..Default::default() };
        for z in Zil::HEPSI {
            if !dosyalar.melodi_var(self.melody(z)) {
                self.melody_mut(z).clear();
            }
        }
        eskileri_sil(&mut self.lesson_melodies, |m| dosyalar.melodi_var(m));
    }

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

    /// Günün bu dakikasında çalacak zil ve ait olduğu ders. Aynı dakikaya birden çok zil düşerse biri çalar:
    /// önce ders bitişi, sonra öğretmen girişi.
    pub fn bell_at<'a>(&self, lessons: &'a [Lesson], minute: u32) -> Option<(Zil, &'a Lesson)> {
        const GUN: u32 = 24 * 60;
        let once = self.student_entry_minutes.clamp(1, 60);
        [Zil::DersBitis, Zil::OgretmenGiris, Zil::OgrenciGiris].into_iter().filter(|z| self.bell_enabled(*z)).find_map(|z| {
            let ders = lessons.iter().find(|l| {
                minute
                    == match z {
                        Zil::DersBitis => l.end_min,
                        Zil::OgretmenGiris => l.start_min,
                        Zil::OgrenciGiris => (l.start_min + GUN - once) % GUN,
                    }
            })?;
            Some((z, ders))
        })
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
        // 600: hem 2. dersin bitişi hem 3. dersin öğrenci girişi; ders numarası çalan zilinkidir.
        assert_eq!(s.bell_at(&l, 600).map(|b| b.1), Some(&l[1]));
        assert_eq!(s.bell_at(&l, 508).map(|b| b.1), Some(&l[0]));
        assert_eq!(s.bell_at(&l, 508).map(|b| b.0), Some(Zil::OgrenciGiris));
        assert_eq!(s.bell_at(&l, 510).map(|b| b.0), Some(Zil::OgretmenGiris));
        assert_eq!(s.bell_at(&l, 550).map(|b| b.0), Some(Zil::DersBitis));
        assert_eq!(s.bell_at(&l, 551), None);
        // 600: hem ders bitişi hem sonraki dersin öğrenci girişi
        assert_eq!(s.bell_at(&l, 600).map(|b| b.0), Some(Zil::DersBitis));
        s.bell_at_lesson_end = false;
        assert_eq!(s.bell_at(&l, 600).map(|b| b.0), Some(Zil::OgrenciGiris));
        s.bell_at_student_entry = false;
        assert_eq!(s.bell_at(&l, 600), None);
        assert_eq!(s.bell_at(&[], 510), None);
        // Gece yarısından hemen sonraki ders
        s.bell_at_student_entry = true;
        s.student_entry_minutes = 5;
        assert_eq!(s.bell_at(&[Lesson::new(2, 40)], 1437).map(|b| b.0), Some(Zil::OgrenciGiris));
    }

    #[test]
    fn old_settings_keep_their_bells() {
        let s: Settings = serde_json::from_str(r#"{"bell_at_lesson_end":true,"bell_at_lesson_start":true}"#).unwrap();
        assert!(s.bell_at_lesson_end && s.bell_at_lesson_start && !s.bell_at_student_entry);
        assert_eq!(s.melody(Zil::DersBitis), "");
    }

    #[test]
    fn lesson_and_computer_melodies() {
        let mars = Melodi { dosya: "1.mp3".into(), ad: "Marş".into(), boyut: 5 };
        let mut g = Settings { melody_end: "gong".into(), melodies: vec![mars.clone()], ..Default::default() };
        ders_melodisi_yaz(&mut g.lesson_melodies, 1, Zil::DersBitis, "elise");
        ders_melodisi_yaz(&mut g.lesson_melodies, 1, Zil::OgrenciGiris, "nese");
        assert_eq!(g.lesson_melody(Zil::DersBitis, Some(0)), "gong");
        assert_eq!(g.lesson_melody(Zil::DersBitis, Some(1)), "elise");
        assert_eq!(g.lesson_melody(Zil::DersBitis, Some(9)), "gong");
        assert_eq!(g.lesson_melody(Zil::DersBitis, None), "gong");

        // Özel ayarı olmayan bilgisayarda genel ziller aynen geçerlidir.
        let mut pc = BilgisayarAyari::default();
        assert_eq!(pc.apply(&g), g);
        // Yalnızca 1. dersin bitişi özel: diğer her şey genel ayardan gelir.
        ders_melodisi_yaz(&mut pc.lesson_melodies, 0, Zil::DersBitis, &mars.deger());
        let s = pc.apply(&g);
        assert_eq!(s.lesson_melody(Zil::DersBitis, Some(0)), "dosya:1.mp3");
        assert_eq!(s.lesson_melody(Zil::DersBitis, Some(1)), "elise");
        assert_eq!(s.lesson_melody(Zil::OgrenciGiris, Some(1)), "nese");
        // Bilgisayarın kendi bitiş zili genel ayarın derse özel bitiş melodisinin yerine geçer.
        pc.melody_end = Some("ding-dong".into());
        pc.student_entry_minutes = Some(7);
        let s = pc.apply(&g);
        assert_eq!(s.student_entry_minutes, 7);
        assert_eq!(s.lesson_melody(Zil::DersBitis, Some(0)), "dosya:1.mp3");
        assert_eq!(s.lesson_melody(Zil::DersBitis, Some(1)), "ding-dong");
        assert_eq!(s.lesson_melody(Zil::OgrenciGiris, Some(1)), "nese");
        assert_eq!(pc.ozel_zil_sayisi(), 3);
        let json = serde_json::to_string(&pc).unwrap();
        assert_eq!(serde_json::from_str::<BilgisayarAyari>(&json).unwrap(), pc);

        // Dosya silinince özel seçim düşer, genel zil çalar.
        pc.melody_end = Some(mars.deger());
        g.melodies.clear();
        assert_eq!(pc.apply(&g), Settings { student_entry_minutes: 7, ..g.clone() });
        pc.eski_melodileri_sil(&g);
        assert_eq!(pc, BilgisayarAyari { student_entry_minutes: Some(7), ..Default::default() });
        ders_melodisi_yaz(&mut g.lesson_melodies, 4, Zil::DersBitis, &mars.deger());
        g.melody_teacher = mars.deger();
        g.eski_melodileri_sil();
        assert_eq!((g.lesson_melodies.len(), g.melody_teacher.as_str(), g.melody_end.as_str()), (2, "", "gong"));
        // Seçim kaldırılınca kayıt da kalmaz.
        ders_melodisi_yaz(&mut g.lesson_melodies, 1, Zil::DersBitis, "");
        ders_melodisi_yaz(&mut g.lesson_melodies, 1, Zil::OgrenciGiris, "");
        assert!(g.lesson_melodies.is_empty());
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
