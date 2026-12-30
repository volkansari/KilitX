use std::fs;
use std::path::{Path, PathBuf};

use chrono::{Datelike, Local, NaiveDate, Timelike};
use serde::{de::DeserializeOwned, Serialize};

use crate::models::Lesson;

/// Ay adları (görüntülerken `crate::i18n::t` ile çevrilir).
pub const AYLAR: [&str; 12] = [
    crate::tr_noop!("Ocak"),
    crate::tr_noop!("Şubat"),
    crate::tr_noop!("Mart"),
    crate::tr_noop!("Nisan"),
    crate::tr_noop!("Mayıs"),
    crate::tr_noop!("Haziran"),
    crate::tr_noop!("Temmuz"),
    crate::tr_noop!("Ağustos"),
    crate::tr_noop!("Eylül"),
    crate::tr_noop!("Ekim"),
    crate::tr_noop!("Kasım"),
    crate::tr_noop!("Aralık"),
];
/// Gün adları, pazartesiden başlayarak (görüntülerken `crate::i18n::t` ile çevrilir).
pub const GUNLER: [&str; 7] = [
    crate::tr_noop!("Pazartesi"),
    crate::tr_noop!("Salı"),
    crate::tr_noop!("Çarşamba"),
    crate::tr_noop!("Perşembe"),
    crate::tr_noop!("Cuma"),
    crate::tr_noop!("Cumartesi"),
    crate::tr_noop!("Pazar"),
];

/// Veri klasörü. `KILITX_DATA` ortam değişkeniyle değiştirilebilir
/// (ör. Windows'ta yalnızca yöneticinin yazabildiği C:\ProgramData\KilitX).
pub fn data_dir() -> PathBuf {
    // Eski ad (LABKILIT_DATA) 1.20 ve öncesinde ayarlanmış bilgisayarlar içindir.
    let dir = std::env::var_os("KILITX_DATA").or_else(|| std::env::var_os("LABKILIT_DATA")).map(PathBuf::from).unwrap_or_else(|| {
        let base = dirs::config_dir().unwrap_or_else(|| PathBuf::from("."));
        adopt_data_dir(&base.join("lab-kilit"), &base.join("kilitx"))
    });
    let _ = fs::create_dir_all(&dir);
    dir
}

/// Bağlantı (symlink / junction) olmayan gerçek bir klasör mü?
pub fn is_real_dir(p: &Path) -> bool {
    fs::symlink_metadata(p).is_ok_and(|m| m.is_dir() && !m.file_type().is_symlink())
}

/// 1.20 ve öncesinin veri klasörünü yeni adına taşır; kullanılacak klasörü döndürür. Taşınamazsa (ör. Windows'ta
/// içinden bir dosya açık) eskisi kullanılır, sonraki açılışta yeniden denenir. Eski adla bir bağlantı bırakılır:
/// aynı bilgisayarda henüz güncellenmemiş panel ya da istemci varsa ayarlarını ve anahtarını bulmaya devam eder.
fn adopt_data_dir(old: &Path, new: &Path) -> PathBuf {
    if !new.exists() && is_real_dir(old) && fs::rename(old, new).is_ok() {
        link_dir(old, new);
    }
    // Başka bir süreç aynı anda taşımış olabilir: önce yeni ada bakılır.
    if !new.exists() && is_real_dir(old) {
        return old.to_path_buf();
    }
    new.to_path_buf()
}

#[cfg(unix)]
fn link_dir(link: &Path, target: &Path) {
    let _ = std::os::unix::fs::symlink(target, link);
}

#[cfg(windows)]
fn link_dir(link: &Path, target: &Path) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    // Junction, symlink'in aksine yönetici yetkisi istemez.
    let _ = std::process::Command::new("cmd")
        .args(["/c", "mklink", "/J"])
        .args([link, target])
        .creation_flags(CREATE_NO_WINDOW)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status();
}

/// Öğrenci bilgisayarındaki KilitX klasörünün varsayılan adı (panelde Ayarlar → Genel'den değiştirilir).
pub const DEFAULT_USER_FOLDER: &str = "KilitX";
/// 1.19 ve öncesinin klasörü
const OLD_USER_FOLDER: &str = "LabKilit";
const USER_SUBDIRS: [&str; 2] = ["Gelen", "Drive"];

/// Ayardaki klasör adını güvenli tek bir klasör adına çevirir (yol ayırıcı içeremez; boşsa varsayılan).
pub fn clean_folder_name(name: &str) -> String {
    let name = crate::transfer::sanitize_file_name(if name.trim().is_empty() { DEFAULT_USER_FOLDER } else { name });
    name.chars().take(60).collect::<String>().trim().to_string()
}

/// Kullanılmakta olan klasörün adı burada saklanır: ad değişince dosyaların nereden taşınacağı bilinir ve
/// istemcinin ayrı süreçleri (menü, bildirim) aynı klasörü açar.
fn folder_mark() -> PathBuf {
    data_dir().join("kullanici-klasoru.txt")
}

fn home_dir() -> PathBuf {
    dirs::home_dir().unwrap_or_else(|| PathBuf::from("."))
}

/// Kullanıcının KilitX klasörü: ~/KilitX (adı ayarlanabilir). İçinde `Gelen` (dosya transferi) ve `Drive`
/// (sınıf klasörleri) bulunur.
pub fn user_dir() -> PathBuf {
    let dir = home_dir().join(clean_folder_name(&fs::read_to_string(folder_mark()).unwrap_or_default()));
    for sub in USER_SUBDIRS {
        let _ = fs::create_dir_all(dir.join(sub));
    }
    dir
}

/// Klasörün adını ayarlar. Ad değiştiyse `Gelen` ve `Drive` yeni klasöre taşınır.
pub fn set_user_folder(name: &str) {
    let current = fs::read_to_string(folder_mark()).ok().filter(|s| !s.trim().is_empty()).map(|s| clean_folder_name(&s));
    let used = move_user_dirs(&home_dir(), current.as_deref(), &clean_folder_name(name));
    if current.as_deref() != Some(used.as_str()) {
        let _ = fs::write(folder_mark(), used);
    }
}

/// Alt klasörleri `target` adlı klasöre taşır; kullanılacak klasörün adını döndürür. Yalnızca KilitX'in kendi alt
/// klasörleri taşınır: ayara "Masaüstü" gibi var olan bir klasör yazılmışsa içindeki diğer dosyalara dokunulmaz.
fn move_user_dirs(home: &Path, current: Option<&str>, target: &str) -> String {
    let new = home.join(target);
    for old_name in [current, Some(OLD_USER_FOLDER)].into_iter().flatten().filter(|o| *o != target) {
        let old = home.join(old_name);
        let mut moved: Vec<&str> = Vec::new();
        for sub in USER_SUBDIRS {
            let (from, to) = (old.join(sub), new.join(sub));
            if !from.is_dir() || to.exists() {
                continue;
            }
            if fs::create_dir_all(&new).and_then(|_| fs::rename(&from, &to)).is_err() {
                // Taşınamadı (ör. Windows'ta içinden bir dosya açık): geri alınır, eski klasör kullanılır;
                // bir sonraki açılışta yeniden denenir.
                for m in moved {
                    let _ = fs::rename(new.join(m), old.join(m));
                }
                let _ = fs::remove_dir(&new);
                return old_name.to_string();
            }
            moved.push(sub);
        }
        // Boşaldıysa eski klasör de kalkar (doluysa başarısız olur, sorun değil).
        let _ = fs::remove_dir(&old);
    }
    target.to_string()
}

/// Gelen dosyaların kaydedildiği klasör: ~/KilitX/Gelen
pub fn incoming_dir() -> PathBuf {
    let dir = user_dir().join("Gelen");
    let _ = fs::create_dir_all(&dir);
    dir
}

/// Google Drive'dan eşitlenen klasörlerin yeri: ~/KilitX/Drive
pub fn drive_dir() -> PathBuf {
    let dir = user_dir().join("Drive");
    let _ = fs::create_dir_all(&dir);
    dir
}

/// Yönetim bilgisayarında kilit ekranı medyasının (resim/video) saklandığı klasör.
pub fn media_source_dir() -> PathBuf {
    let dir = data_dir().join("medya");
    let _ = fs::create_dir_all(&dir);
    dir
}

/// Öğrenci bilgisayarında yönetimden çekilen kilit ekranı medyasının önbelleği.
/// Yönetimle aynı bilgisayarda (tam kurulum) karışmasın diye ayrı klasördür.
pub fn media_cache_dir() -> PathBuf {
    let dir = data_dir().join("medya-onbellek");
    let _ = fs::create_dir_all(&dir);
    dir
}

/// Öğrenci bilgisayarında oynatılan müzik / video dosyalarının önbelleği.
pub fn play_cache_dir() -> PathBuf {
    let dir = data_dir().join("oynatma-onbellek");
    let _ = fs::create_dir_all(&dir);
    dir
}

/// Yönetim bilgisayarında yüklenen zil melodilerinin saklandığı klasör.
pub fn zil_source_dir() -> PathBuf {
    let dir = data_dir().join("ziller");
    let _ = fs::create_dir_all(&dir);
    dir
}

/// Öğrenci bilgisayarında yönetimden çekilen zil melodileri.
pub fn zil_cache_dir() -> PathBuf {
    let dir = data_dir().join("zil-onbellek");
    let _ = fs::create_dir_all(&dir);
    dir
}

pub fn load_json<T: DeserializeOwned>(path: &Path) -> Option<T> {
    let text = fs::read_to_string(path).ok()?;
    // Windows araçlarının (ör. Inno Setup, Not Defteri) eklediği UTF-8 BOM'u atla.
    serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()
}

/// Önce geçici dosyaya yazıp sonra yeniden adlandırır (yarım yazılmış dosya kalmaz).
pub fn save_json<T: Serialize>(path: &Path, value: &T) -> std::io::Result<()> {
    let text = serde_json::to_string_pretty(value).map_err(std::io::Error::other)?;
    let tmp = path.with_extension("tmp");
    let mut f = fs::File::create(&tmp)?;
    std::io::Write::write_all(&mut f, text.as_bytes())?;
    // Ad değişmeden önce içerik diske insin: elektrik kesilirse boş / bozuk dosya kalmasın.
    f.sync_all()?;
    drop(f);
    fs::rename(tmp, path)
}

pub fn hm(min: u32) -> String {
    format!("{:02}:{:02}", min / 60, min % 60)
}

pub fn now_min() -> u32 {
    let t = Local::now();
    t.hour() * 60 + t.minute()
}

pub fn tr_date(d: NaiveDate) -> String {
    // Tarih sırası dile göre değişebilir; çevirmen yer tutucuların sırasını değiştirebilir.
    crate::tr!(
        "{gun} {ay} {yil} {hafta_gunu}",
        gun = d.day(),
        ay = crate::i18n::t(AYLAR[d.month0() as usize]),
        yil = d.year(),
        hafta_gunu = crate::i18n::t(GUNLER[d.weekday().num_days_from_monday() as usize])
    )
}

pub fn tr_short_date(d: NaiveDate) -> String {
    format!("{}.{}.{}", d.day(), d.month(), d.year())
}

#[derive(Clone, Debug, PartialEq)]
pub enum LessonStatus {
    Lesson { no: usize, start: u32, end: u32 },
    Break { next_no: usize, next_start: u32 },
    BeforeSchool { first_start: u32 },
    AfterSchool,
    NoSchedule,
}

impl LessonStatus {
    pub fn text(&self) -> String {
        match self {
            LessonStatus::Lesson { no, start, end } => {
                crate::tr!("{no}. Ders  ({baslangic} - {bitis})", no = no, baslangic = hm(*start), bitis = hm(*end))
            }
            LessonStatus::Break { next_no, next_start } => {
                crate::tr!("Teneffüs — {no}. ders {saat} saatinde başlayacak", no = next_no, saat = hm(*next_start))
            }
            LessonStatus::BeforeSchool { first_start } => crate::tr!("İlk ders {saat} saatinde başlayacak", saat = hm(*first_start)),
            LessonStatus::AfterSchool => crate::tr!("Dersler sona erdi").into(),
            LessonStatus::NoSchedule => String::new(),
        }
    }
}

pub fn lesson_status(lessons: &[Lesson], now: u32) -> LessonStatus {
    if lessons.is_empty() {
        return LessonStatus::NoSchedule;
    }
    for (i, l) in lessons.iter().enumerate() {
        if now >= l.start_min && now < l.end_min {
            return LessonStatus::Lesson { no: i + 1, start: l.start_min, end: l.end_min };
        }
    }
    if now < lessons[0].start_min {
        return LessonStatus::BeforeSchool { first_start: lessons[0].start_min };
    }
    for (i, l) in lessons.iter().enumerate() {
        if l.start_min > now {
            return LessonStatus::Break { next_no: i + 1, next_start: l.start_min };
        }
    }
    LessonStatus::AfterSchool
}

/// Gece yarısından beri geçen saniye (yerel saat).
pub fn now_secs() -> u32 {
    Local::now().num_seconds_from_midnight()
}

/// Ders sayacı: şu anki dersin bitimine ya da teneffüste sonraki derse kalan süre.
#[derive(Clone, Debug, PartialEq)]
pub struct Countdown {
    /// "3. Ders" veya "Teneffüs"
    pub title: String,
    /// "Dersin bitimine" veya "4. derse"
    pub label: String,
    /// Kalan saniye
    pub remaining: u32,
    pub in_lesson: bool,
}

impl Countdown {
    /// Kilit ekranı gibi tek satırlık yerler için: "3. Ders — dersin bitimine 12:34"
    pub fn text(&self) -> String {
        format!("{} — {} {}", self.title, self.label.to_lowercase(), fmt_remaining(self.remaining))
    }
}

/// Okul saatleri dışında (ilk dersten önce, son dersten sonra) veya ders programı yoksa `None`.
pub fn countdown(lessons: &[Lesson], now_secs: u32) -> Option<Countdown> {
    match lesson_status(lessons, now_secs / 60) {
        LessonStatus::Lesson { no, end, .. } => Some(Countdown {
            title: crate::tr!("{no}. Ders", no = no),
            label: crate::tr!("Dersin bitimine").into(),
            remaining: (end * 60).saturating_sub(now_secs),
            in_lesson: true,
        }),
        LessonStatus::Break { next_no, next_start } => Some(Countdown {
            title: crate::tr!("Teneffüs").into(),
            label: crate::tr!("{no}. derse", no = next_no),
            remaining: (next_start * 60).saturating_sub(now_secs),
            in_lesson: false,
        }),
        _ => None,
    }
}

/// 754 -> "12:34", 3725 -> "1:02:05"
pub fn fmt_remaining(secs: u32) -> String {
    let (h, m, s) = (secs / 3600, secs / 60 % 60, secs % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m:02}:{s:02}")
    }
}

pub fn human_size(n: u64) -> String {
    const U: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut v = n as f64;
    let mut i = 0;
    while v >= 1024.0 && i < U.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    if i == 0 {
        format!("{n} B")
    } else {
        format!("{v:.1} {}", U[i])
    }
}

/// Klasörü dosya yöneticisinde açar.
pub fn open_path(p: &Path) {
    let program = if cfg!(windows) {
        "explorer"
    } else if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    match std::process::Command::new(program).arg(p).spawn() {
        Ok(child) => reap(child),
        Err(e) => eprintln!("{program}: {e}"),
    }
}

/// Başlatılan programın bitmesini arka planda bekler (Linux'ta ölü süreç kaydı birikmesin).
pub fn reap(mut child: std::process::Child) {
    std::thread::spawn(move || {
        let _ = child.wait();
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::default_lessons;

    #[test]
    fn data_dir_rename() {
        let base = std::env::temp_dir().join(format!("kilitx-veri-{}", crate::crypto::random_token(4)));
        let (old, new) = (base.join("lab-kilit"), base.join("kilitx"));
        // Yeni kurulum: eski klasör yok.
        assert_eq!(adopt_data_dir(&old, &new), new);
        fs::create_dir_all(&old).unwrap();
        fs::write(old.join("panel.key"), "a").unwrap();
        assert_eq!(adopt_data_dir(&old, &new), new);
        assert_eq!(fs::read_to_string(new.join("panel.key")).unwrap(), "a");
        // Eski ad yeni klasörü gösterir: güncellenmemiş program aynı dosyaları okur ve yazar.
        assert!(!is_real_dir(&old));
        fs::write(old.join("panel.key"), "b").unwrap();
        assert_eq!(adopt_data_dir(&old, &new), new);
        assert_eq!(fs::read_to_string(new.join("panel.key")).unwrap(), "b");
        // İki gerçek klasör varsa yenisi kullanılır, üzerine yazılmaz.
        let (old2, new2) = (base.join("e"), base.join("y"));
        fs::create_dir_all(&old2).unwrap();
        fs::create_dir_all(&new2).unwrap();
        assert_eq!(adopt_data_dir(&old2, &new2), new2);
        assert!(is_real_dir(&old2));
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn user_folder_rename() {
        let home = std::env::temp_dir().join(format!("kilitx-ev-{}", crate::crypto::random_token(4)));
        let put = |p: &str| {
            let p = home.join(p);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, "x").unwrap();
        };
        let has = |p: &str| home.join(p).exists();
        // 1.19 ve öncesinin klasörü varsayılan ada taşınır.
        put("LabKilit/Gelen/odev.txt");
        assert_eq!(move_user_dirs(&home, None, "KilitX"), "KilitX");
        assert!(has("KilitX/Gelen/odev.txt") && !has("LabKilit"));
        // Ad ayardan değişince dosyalar birlikte gider; var olan bir klasördeki diğer dosyalara dokunulmaz.
        put("Masaustu/kendi.txt");
        assert_eq!(move_user_dirs(&home, Some("KilitX"), "Masaustu"), "Masaustu");
        assert!(has("Masaustu/Gelen/odev.txt") && !has("KilitX"));
        assert_eq!(move_user_dirs(&home, Some("Masaustu"), "Ders"), "Ders");
        assert!(has("Ders/Gelen/odev.txt") && has("Masaustu/kendi.txt") && !has("Masaustu/Gelen"));
        // Hedefte aynı adlı klasör varsa üzerine yazılmaz.
        put("KilitX/Gelen/baska.txt");
        assert_eq!(move_user_dirs(&home, Some("Ders"), "KilitX"), "KilitX");
        assert!(has("Ders/Gelen/odev.txt") && has("KilitX/Gelen/baska.txt"));
        let _ = fs::remove_dir_all(&home);

        assert_eq!(clean_folder_name("  "), "KilitX");
        assert_eq!(clean_folder_name("../../etc"), "etc");
        assert_eq!(clean_folder_name("Ders Dosyaları"), "Ders Dosyaları");
    }

    #[test]
    fn countdown_values() {
        let l = default_lessons(); // 1. ders 08:30-09:10, 2. ders 09:20-10:00
        assert_eq!(countdown(&l, 500 * 60), None);
        let c = countdown(&l, 515 * 60 + 30).unwrap();
        assert!(c.in_lesson);
        assert_eq!(c.title, "1. Ders");
        assert_eq!(c.remaining, (550 - 515) * 60 - 30);
        assert_eq!(c.text(), "1. Ders — dersin bitimine 34:30");
        let c = countdown(&l, 552 * 60).unwrap();
        assert!(!c.in_lesson);
        assert_eq!(c.label, "2. derse");
        assert_eq!(c.remaining, 8 * 60);
        assert_eq!(countdown(&l, 23 * 3600), None);
        assert_eq!(fmt_remaining(754), "12:34");
        assert_eq!(fmt_remaining(3725), "1:02:05");
    }

    #[test]
    fn status() {
        let l = default_lessons();
        assert_eq!(l[0].start_min, 510);
        assert!(matches!(lesson_status(&l, 500), LessonStatus::BeforeSchool { .. }));
        assert!(matches!(lesson_status(&l, 515), LessonStatus::Lesson { no: 1, .. }));
        assert!(matches!(lesson_status(&l, 552), LessonStatus::Break { next_no: 2, .. }));
        assert!(matches!(lesson_status(&l, 23 * 60), LessonStatus::AfterSchool));
        assert_eq!(tr_date(NaiveDate::from_ymd_opt(2026, 12, 2).unwrap()), "2 Aralık 2026 Çarşamba");
    }
}
