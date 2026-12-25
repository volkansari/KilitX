//! Sınav saatleri.
//!
//! Bir sınav tek seferlik (tarih ve saat) ya da haftanın belirli günlerinde tekrar eden (ör. her salı ve
//! çarşamba) bir zaman aralığıdır. Sınav süresince:
//!
//! - o günün ders saatleri yerine sınav saatleri geçerlidir ([`effective_lessons`]): zil, ders bitiminde
//!   kilitlenme ve kalan süre sınava göre işler;
//! - bilgisayar kilitlenir ve kilit ekranının ortasında büyük harflerle "SINAV SAATİ" yazar; kilit
//!   ekranındaki resim, video ve duyurular gösterilmez.
//!
//! Panel ya da yönetici telefonu sınavı elle başlatabilir, durdurabilir, devam ettirebilir ve bitirebilir
//! ([`Exam::start`] …). Elle yönetim yalnızca o günkü oturuma uygulanır ([`ExamRun`]); tekrar eden sınavın
//! sonraki günleri yine plana göre işler. Aynı mantık telefonda da vardır (`mobil/lib/sinav.dart`).

use chrono::{Datelike, Duration, NaiveDate, NaiveDateTime, NaiveTime};
use serde::{Deserialize, Serialize};

use crate::models::{targets, Lesson};

/// Sınav başlığının en büyük uzunluğu (karakter).
pub const MAX_TITLE: usize = 120;

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Exam {
    pub id: u64,
    pub title: String,
    /// Hedef sınıflar ve bilgisayarlar (`@pc:`, bkz. [`crate::models::target_computer`]); boşsa tüm bilgisayarlar.
    pub groups: Vec<String>,
    /// Tek seferlik sınavın günü. Tekrar eden sınavda ilk gün (boşsa hemen başlar).
    pub date: Option<NaiveDate>,
    /// Tekrar günleri (1 Pazartesi … 7 Pazar). Boşsa sınav tek seferliktir.
    pub days: Vec<u8>,
    /// Tekrarın son günü (dahil). Boşsa süresiz.
    pub until: Option<NaiveDate>,
    /// Planlanan başlangıç ve bitiş (gece yarısından itibaren dakika).
    pub start_min: u32,
    pub end_min: u32,
    /// Elle yönetilen oturum (başlat / durdur / devam / bitir).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub run: Option<ExamRun>,
}

/// Elle yönetilen sınav oturumu. Planı yalnızca `date` gününde geçersiz kılar.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct ExamRun {
    /// Oturumun günü
    pub date: NaiveDate,
    /// Gerçek başlangıç
    pub start: NaiveDateTime,
    /// Bitiş; durdurulan süre kadar uzar
    pub end: NaiveDateTime,
    /// Durdurulduysa ne zaman
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paused_at: Option<NaiveDateTime>,
    /// Elle bitirildi
    #[serde(default)]
    pub finished: bool,
}

/// Sınavın şu anki durumu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    /// Bugün planı yok ya da başlamadı
    Waiting,
    Running,
    Paused,
    /// Bugünkü oturum bitti (planlanan saat geçti ya da elle bitirildi)
    Finished,
}

/// Geçerli bir sınav oturumu.
#[derive(Clone, Debug, PartialEq)]
pub struct Active {
    pub phase: Phase,
    pub end: NaiveDateTime,
    /// Kalan süre (saniye); durdurulduysa durdurulduğu andaki kalan.
    pub remaining: i64,
}

fn at(d: NaiveDate, min: u32) -> NaiveDateTime {
    d.and_time(NaiveTime::MIN) + Duration::minutes(min as i64)
}

impl Exam {
    /// Tekrar eden sınav mı?
    pub fn repeats(&self) -> bool {
        !self.days.is_empty()
    }

    /// Planlanan süre (dakika).
    pub fn minutes(&self) -> u32 {
        self.end_min.saturating_sub(self.start_min)
    }

    pub fn targets(&self, group: &str, id: &str) -> bool {
        targets(&self.groups, group, id)
    }

    /// Plana göre bu gün sınav var mı?
    pub fn occurs_on(&self, d: NaiveDate) -> bool {
        if !self.repeats() {
            return self.date == Some(d);
        }
        let gun = d.weekday().number_from_monday() as u8;
        self.days.contains(&gun) && self.date.is_none_or(|s| d >= s) && self.until.is_none_or(|u| d <= u)
    }

    /// Bu gün planlanan aralık.
    pub fn planned(&self, d: NaiveDate) -> Option<(NaiveDateTime, NaiveDateTime)> {
        self.occurs_on(d).then(|| (at(d, self.start_min), at(d, self.end_min)))
    }

    /// Elle yönetilen oturum bu anı ilgilendiriyor mu? (o günün oturumu ya da gece yarısını aşan oturum)
    fn run_at(&self, now: NaiveDateTime) -> Option<&ExamRun> {
        self.run.as_ref().filter(|r| r.date == now.date() || (!r.finished && r.start <= now && now < r.end))
    }

    /// Şu anki durum.
    pub fn phase(&self, now: NaiveDateTime) -> Phase {
        match self.active(now) {
            Some(a) => a.phase,
            None => match (self.run_at(now), self.planned(now.date())) {
                (Some(r), _) if r.finished || now >= r.end => Phase::Finished,
                (None, Some((_, end))) if now >= end => Phase::Finished,
                _ => Phase::Waiting,
            },
        }
    }

    /// Şu an süren (ya da durdurulmuş) oturum.
    pub fn active(&self, now: NaiveDateTime) -> Option<Active> {
        if let Some(r) = self.run_at(now) {
            if r.finished {
                return None;
            }
            if let Some(p) = r.paused_at {
                return Some(Active { phase: Phase::Paused, end: r.end, remaining: (r.end - p).num_seconds().max(0) });
            }
            return (r.start <= now && now < r.end).then(|| Active { phase: Phase::Running, end: r.end, remaining: (r.end - now).num_seconds() });
        }
        let (start, end) = self.planned(now.date())?;
        (start <= now && now < end).then(|| Active { phase: Phase::Running, end, remaining: (end - now).num_seconds() })
    }

    /// Bugünün oturumu yoksa plandan (ya da plan yoksa şimdiden itibaren planlanan süreyle) oluşturur.
    fn run_mut(&mut self, now: NaiveDateTime) -> &mut ExamRun {
        if self.run_at(now).is_none() {
            let (start, end) = match self.planned(now.date()) {
                Some((s, e)) if now < e => (s.min(now), e),
                _ => (now, now + Duration::minutes(self.minutes().max(1) as i64)),
            };
            self.run = Some(ExamRun { date: now.date(), start, end, paused_at: None, finished: false });
        }
        self.run.as_mut().expect("oturum az önce oluşturuldu")
    }

    /// Sınavı şimdi başlatır. Planlanan saat içindeyse planlanan bitişte, değilse planlanan süre sonunda biter.
    /// Bitmiş oturum yeniden başlatılır.
    pub fn start(&mut self, now: NaiveDateTime) {
        if self.phase(now) == Phase::Paused {
            return self.resume(now);
        }
        if self.run_at(now).is_some_and(|r| r.finished || now >= r.end) {
            self.run = None;
        }
        let planned = self.planned(now.date()).filter(|&(_, e)| now < e);
        let length = Duration::minutes(self.minutes().max(1) as i64);
        let r = self.run_mut(now);
        r.paused_at = None;
        r.finished = false;
        if r.start > now || planned.is_none() {
            r.start = now;
        }
        if planned.is_none() && r.end <= now {
            r.end = now + length;
        }
    }

    /// Sınavı durdurur: kalan süre donar.
    pub fn pause(&mut self, now: NaiveDateTime) {
        if self.phase(now) == Phase::Running {
            self.run_mut(now).paused_at = Some(now);
        }
    }

    /// Durdurulan sınava devam eder: bitiş, durdurulan süre kadar ileri kayar.
    pub fn resume(&mut self, now: NaiveDateTime) {
        if self.phase(now) != Phase::Paused {
            return;
        }
        let r = self.run_mut(now);
        if let Some(p) = r.paused_at.take() {
            r.end += now - p;
        }
    }

    /// Sınavı şimdi bitirir.
    pub fn finish(&mut self, now: NaiveDateTime) {
        if !matches!(self.phase(now), Phase::Running | Phase::Paused) {
            return;
        }
        let r = self.run_mut(now);
        r.paused_at = None;
        r.finished = true;
        r.end = now.min(r.end);
    }

    /// Bu gündeki sınav aralığı (dakika): elle başlatılan oturum ya da plan. Ders saatlerinin yerine geçer.
    pub fn window_on(&self, d: NaiveDate) -> Option<Lesson> {
        if let Some(r) = self.run.as_ref().filter(|r| r.date == d) {
            if r.start.date() != d {
                return None;
            }
            let min = |t: NaiveDateTime| (t - d.and_time(NaiveTime::MIN)).num_minutes().clamp(0, 24 * 60 - 1) as u32;
            let (s, e) = (min(r.start), min(r.end));
            return (e > s).then(|| Lesson::new(s, e));
        }
        self.occurs_on(d).then(|| Lesson::new(self.start_min, self.end_min))
    }

    /// `from` günü ya da sonrasında plana göre ilk sınav günü (bir yıl içinde).
    pub fn next_date(&self, from: NaiveDate) -> Option<NaiveDate> {
        (0..=366).map(|i| from + Duration::days(i)).find(|d| self.occurs_on(*d))
    }

    /// Artık hiç gerçekleşmeyecek (geçmiş) sınav mı? Bugün ve sonrası için `false`.
    pub fn is_over(&self, today: NaiveDate) -> bool {
        let run_today = self.run.as_ref().is_some_and(|r| r.date >= today || r.end.date() >= today);
        let last = if self.repeats() { self.until } else { self.date };
        !run_today && last.is_some_and(|d| d < today)
    }

    /// Panelden ya da telefondan gelen sınavın denetimi.
    pub fn check(&self) -> Result<(), String> {
        if self.title.trim().is_empty() || self.title.chars().count() > MAX_TITLE {
            return Err(crate::tr!("Sınav adı boş ya da çok uzun").into());
        }
        if self.start_min >= self.end_min || self.end_min >= 24 * 60 {
            return Err(crate::tr!("Sınavın bitiş saati başlangıçtan sonra olmalı").into());
        }
        if self.days.iter().any(|d| !(1..=7).contains(d)) {
            return Err(crate::tr!("Geçersiz tekrar günü").into());
        }
        if !self.repeats() && self.date.is_none() {
            return Err(crate::tr!("Tek seferlik sınavın tarihi seçilmeli").into());
        }
        if let (true, Some(s), Some(u)) = (self.repeats(), self.date, self.until) {
            if u < s {
                return Err(crate::tr!("Tekrarın son günü ilk günden önce olamaz").into());
            }
        }
        Ok(())
    }

    /// Kaydetmeden önce düzenler: başlık kırpılır, hedefler ve günler sıralanır.
    pub fn normalize(&mut self) {
        self.title = self.title.trim().to_string();
        self.groups = crate::bulut::clean_groups(&self.groups);
        self.days.sort_unstable();
        self.days.dedup();
        if !self.repeats() {
            self.until = None;
        }
    }
}

/// Şu an bu bilgisayarda süren sınav (birden çoksa en erken biteni; durdurulmuşlar sonra gelir).
pub fn current(exams: &[Exam], now: NaiveDateTime) -> Option<(&Exam, Active)> {
    exams
        .iter()
        .filter_map(|e| e.active(now).map(|a| (e, a)))
        .min_by_key(|(_, a)| (a.phase != Phase::Running, a.end))
}

/// "Sınavınız bitti" yazısının kilit ekranında kalma süresi.
pub const FINISHED_SHOWN: Duration = Duration::minutes(15);

impl Exam {
    /// Bugünkü oturum bittiyse ne zaman bittiği.
    pub fn ended_at(&self, now: NaiveDateTime) -> Option<NaiveDateTime> {
        if self.phase(now) != Phase::Finished {
            return None;
        }
        match self.run_at(now) {
            Some(r) => Some(r.end),
            None => self.planned(now.date()).map(|(_, end)| end),
        }
    }
}

/// Son [`FINISHED_SHOWN`] içinde biten sınav (en son biten).
pub fn just_finished(exams: &[Exam], now: NaiveDateTime) -> Option<&Exam> {
    exams
        .iter()
        .filter_map(|e| e.ended_at(now).filter(|t| *t <= now && now - *t < FINISHED_SHOWN).map(|t| (e, t)))
        .max_by_key(|(_, t)| *t)
        .map(|(e, _)| e)
}

/// Bu günün ders saatleri, sınav saatleri uygulanmış olarak: sınavla çakışan dersler çıkar, sınav aralıkları girer.
pub fn effective_lessons(lessons: &[Lesson], exams: &[Exam], d: NaiveDate) -> Vec<Lesson> {
    let windows: Vec<Lesson> = exams.iter().filter_map(|e| e.window_on(d)).collect();
    if windows.is_empty() {
        return lessons.to_vec();
    }
    let overlaps = |l: &Lesson| windows.iter().any(|w| l.start_min < w.end_min && w.start_min < l.end_min);
    let mut v: Vec<Lesson> = lessons.iter().filter(|l| !overlaps(l)).cloned().collect();
    for w in windows {
        if !v.contains(&w) {
            v.push(w);
        }
    }
    v.sort_by_key(|l| (l.start_min, l.end_min));
    v
}

/// Kalan süre "1:05:09" / "42:07" biçiminde.
pub fn remaining_text(secs: i64) -> String {
    let s = secs.max(0);
    let (h, m, s) = (s / 3600, s / 60 % 60, s % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m:02}:{s:02}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dt(d: NaiveDate, h: u32, m: u32) -> NaiveDateTime {
        d.and_hms_opt(h, m, 0).unwrap()
    }

    fn tue() -> NaiveDate {
        NaiveDate::from_ymd_opt(2027, 1, 5).unwrap() // salı
    }

    fn once() -> Exam {
        Exam { id: 1, title: "Matematik".into(), date: Some(tue()), start_min: 10 * 60, end_min: 11 * 60, ..Default::default() }
    }

    #[test]
    fn one_time_exam_follows_its_plan() {
        let e = once();
        let d = tue();
        assert_eq!(e.phase(dt(d, 9, 59)), Phase::Waiting);
        let a = e.active(dt(d, 10, 30)).unwrap();
        assert_eq!((a.phase, a.remaining), (Phase::Running, 30 * 60));
        assert_eq!(e.phase(dt(d, 11, 0)), Phase::Finished);
        assert_eq!(e.phase(dt(d.succ_opt().unwrap(), 10, 30)), Phase::Waiting);
        assert!(!e.is_over(d) && e.is_over(d.succ_opt().unwrap()));
    }

    #[test]
    fn weekly_exam_repeats_on_selected_days_within_range() {
        let e = Exam { days: vec![2, 3], date: Some(tue()), until: Some(tue() + Duration::days(8)), ..once() };
        let wed = tue() + Duration::days(1);
        assert!(e.occurs_on(tue()) && e.occurs_on(wed) && !e.occurs_on(tue() + Duration::days(2)));
        assert!(e.occurs_on(tue() + Duration::days(7)) && e.occurs_on(tue() + Duration::days(8)));
        assert!(!e.occurs_on(tue() + Duration::days(14)), "son günden sonra");
        assert!(!e.occurs_on(tue() - Duration::days(6)), "ilk günden önce");
        assert!(!e.is_over(tue() + Duration::days(8)) && e.is_over(tue() + Duration::days(9)));
    }

    #[test]
    fn pause_freezes_and_resume_extends() {
        let d = tue();
        let mut e = once();
        e.pause(dt(d, 10, 20));
        let a = e.active(dt(d, 10, 50)).unwrap();
        assert_eq!((a.phase, a.remaining), (Phase::Paused, 40 * 60));
        // Planlanan bitiş geçse de durdurulan sınav sürer.
        assert_eq!(e.phase(dt(d, 11, 30)), Phase::Paused);
        e.resume(dt(d, 10, 50));
        let a = e.active(dt(d, 10, 50)).unwrap();
        assert_eq!((a.phase, a.end), (Phase::Running, dt(d, 11, 30)));
        e.finish(dt(d, 11, 0));
        assert_eq!(e.phase(dt(d, 11, 0)), Phase::Finished);
        assert!(e.active(dt(d, 11, 10)).is_none());
        // Ertesi hafta (tekrar eden olsaydı) plan geçerlidir: oturum yalnızca o güne uygulanır.
        let w = Exam { days: vec![2], ..e };
        assert_eq!(w.active(dt(d + Duration::days(7), 10, 30)).unwrap().phase, Phase::Running);
    }

    #[test]
    fn start_early_keeps_planned_end_and_start_outside_plan_uses_duration() {
        let d = tue();
        let mut e = once();
        e.start(dt(d, 9, 40));
        assert_eq!(e.active(dt(d, 9, 41)).unwrap().end, dt(d, 11, 0));
        let mut e = once();
        let other = d + Duration::days(1);
        e.start(dt(other, 14, 0));
        let a = e.active(dt(other, 14, 1)).unwrap();
        assert_eq!(a.end, dt(other, 15, 0));
        // Bitirilen sınav yeniden başlatılabilir.
        e.finish(dt(other, 14, 10));
        assert!(e.active(dt(other, 14, 11)).is_none());
        e.start(dt(other, 14, 20));
        assert_eq!(e.active(dt(other, 14, 21)).unwrap().end, dt(other, 15, 20));
    }

    #[test]
    fn manual_run_past_midnight_still_applies() {
        let d = tue();
        let mut e = once();
        e.start(dt(d, 23, 30));
        let next = dt(d.succ_opt().unwrap(), 0, 10);
        assert_eq!(e.active(next).unwrap().remaining, 20 * 60);
    }

    #[test]
    fn exam_windows_replace_overlapping_lessons() {
        let lessons = vec![Lesson::new(510, 550), Lesson::new(560, 600), Lesson::new(610, 650), Lesson::new(660, 700)];
        let e = Exam { start_min: 590, end_min: 640, ..once() };
        let v = effective_lessons(&lessons, std::slice::from_ref(&e), tue());
        assert_eq!(v, vec![Lesson::new(510, 550), Lesson::new(590, 640), Lesson::new(660, 700)]);
        assert_eq!(effective_lessons(&lessons, &[e], tue() + Duration::days(1)), lessons);
    }

    #[test]
    fn current_prefers_running_exam_and_checks() {
        let d = tue();
        let a = Exam { id: 1, start_min: 600, end_min: 700, ..once() };
        let mut b = Exam { id: 2, start_min: 600, end_min: 650, ..once() };
        assert_eq!(current(&[a.clone(), b.clone()], dt(d, 10, 10)).unwrap().0.id, 2);
        b.pause(dt(d, 10, 5));
        assert_eq!(current(&[a.clone(), b], dt(d, 10, 10)).unwrap().0.id, 1);
        assert!(a.check().is_ok());
        assert!(Exam { end_min: 500, ..a.clone() }.check().is_err());
        assert!(Exam { date: None, ..a.clone() }.check().is_err());
        assert!(Exam { days: vec![8], ..a.clone() }.check().is_err());
        assert!(Exam { title: " ".into(), ..a }.check().is_err());
        assert_eq!(remaining_text(3909), "1:05:09");
        assert_eq!(remaining_text(127), "02:07");
    }

    #[test]
    fn finished_exam_is_shown_for_a_while() {
        let d = tue();
        let e = once();
        assert!(just_finished(std::slice::from_ref(&e), dt(d, 10, 59)).is_none());
        assert_eq!(just_finished(std::slice::from_ref(&e), dt(d, 11, 5)).map(|x| x.id), Some(1));
        assert!(just_finished(std::slice::from_ref(&e), dt(d, 11, 15)).is_none());
        let mut early = e;
        early.finish(dt(d, 10, 30));
        assert_eq!(early.ended_at(dt(d, 10, 31)), Some(dt(d, 10, 30)));
        assert!(just_finished(&[early], dt(d, 10, 40)).is_some());
    }

    #[test]
    fn json_round_trip_and_defaults() {
        let mut e = once();
        e.start(dt(tue(), 10, 0));
        let back: Exam = serde_json::from_str(&serde_json::to_string(&e).unwrap()).unwrap();
        assert_eq!(back, e);
        let plain: Exam = serde_json::from_str(r#"{"id":5,"title":"x","date":"2027-01-05","start_min":600,"end_min":640}"#).unwrap();
        assert!(plain.run.is_none() && plain.days.is_empty() && plain.groups.is_empty());
    }
}
