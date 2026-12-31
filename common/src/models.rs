use chrono::{NaiveDate, NaiveDateTime};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Okul bilgileri (kilit ekranında gösterilir).
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct SchoolInfo {
    pub name: String,
    pub il: String,
    pub ilce: String,
    pub adres: String,
    pub telefon: String,
    pub faks: String,
}

/// Bir ders saati. Değerler gece yarısından itibaren dakika cinsindendir.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Lesson {
    pub start_min: u32,
    pub end_min: u32,
}

impl Lesson {
    pub fn new(start_min: u32, end_min: u32) -> Self {
        Self { start_min, end_min }
    }
}

/// Varsayılan ders programı: 08:30'da başlayan 8 ders, 40 dk ders, 10 dk teneffüs,
/// 4. dersten sonra 40 dk öğle arası.
pub fn default_lessons() -> Vec<Lesson> {
    generate_lessons(8 * 60 + 30, 40, 10, 8, Some(4), 40)
}

pub fn generate_lessons(
    first_start: u32,
    lesson_len: u32,
    break_len: u32,
    count: u32,
    lunch_after: Option<u32>,
    lunch_len: u32,
) -> Vec<Lesson> {
    let mut v = Vec::new();
    let mut t = first_start;
    for i in 1..=count {
        let end = t + lesson_len;
        if end >= 24 * 60 {
            break;
        }
        v.push(Lesson::new(t, end));
        t = end
            + if lunch_after == Some(i) {
                lunch_len
            } else {
                break_len
            };
    }
    v
}

/// Haftanın günlerine göre ders saatleri. Anahtar metin olarak gün numarasıdır: "1" Pazartesi … "7" Pazar
/// (JSON nesnesi anahtarı; telefonla aynı biçim).
/// Kaydı olmayan günde genel ders saatleri geçerlidir; boş liste o gün ders yok demektir.
pub type DayLessons = BTreeMap<String, Vec<Lesson>>;

/// Gün numarasının (1 … 7) [`DayLessons`] anahtarı.
pub fn day_key(gun: u8) -> String {
    gun.to_string()
}

/// Geçerli bir [`DayLessons`] anahtarı mı ("1" … "7")?
pub fn is_day_key(k: &str) -> bool {
    matches!(k, "1" | "2" | "3" | "4" | "5" | "6" | "7")
}

/// `gun` (1 Pazartesi … 7 Pazar) için geçerli ders saatleri.
pub fn lessons_on<'a>(general: &'a [Lesson], days: &'a DayLessons, gun: u8) -> &'a [Lesson] {
    days.get(&day_key(gun)).map_or(general, Vec::as_slice)
}

/// Bugünün gün numarası (1 Pazartesi … 7 Pazar).
pub fn today_number() -> u8 {
    use chrono::Datelike;
    chrono::Local::now().weekday().number_from_monday() as u8
}

/// Kilit ekranında gösterilen duyuru.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Announcement {
    pub id: u64,
    pub title: String,
    pub summary: String,
    pub body: String,
    pub start: NaiveDateTime,
    pub end: NaiveDate,
    /// Boş ise tüm sınıflar/gruplar.
    pub groups: Vec<String>,
    /// Biçimli içerik (panelin görsel editörü; [`crate::html::sanitize`] ile temizlenmiş). Boşsa
    /// `summary` ve `body` düz metin olarak gösterilir. Eski istemciler bu alanı bilmez; onlar için
    /// `body` HTML'in düz metin karşılığıdır.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub html: String,
    /// Kilit ekranında gösterim süresi (saniye); 0: varsayılan ([`ANNOUNCEMENT_SECONDS`]).
    /// İçerik ekrana sığmazsa süre kaydırmaya yetecek kadar uzar.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub seconds: u32,
}

fn is_zero(v: &u32) -> bool {
    *v == 0
}

/// Duyuruların varsayılan gösterim süresi (saniye).
pub const ANNOUNCEMENT_SECONDS: u32 = 15;

impl Announcement {
    /// Kilit ekranında gösterilecek HTML: biçimli içerik ya da düz metinden üretilen paragraflar.
    pub fn content_html(&self) -> String {
        if !self.html.trim().is_empty() {
            return self.html.clone();
        }
        let mut out = String::new();
        if !self.summary.trim().is_empty() {
            out.push_str("<p><i>");
            out.push_str(&crate::html::escape(self.summary.trim()).replace('\n', "<br>"));
            out.push_str("</i></p>");
        }
        out.push_str(&crate::html::text_to_html(&self.body));
        out
    }

    /// Gösterim süresi (saniye, en az 3).
    pub fn display_seconds(&self) -> u32 {
        if self.seconds == 0 {
            ANNOUNCEMENT_SECONDS
        } else {
            self.seconds.clamp(3, 600)
        }
    }

    pub fn is_active(&self, now: NaiveDateTime) -> bool {
        now >= self.start && now.date() <= self.end
    }
    pub fn is_expired(&self, now: NaiveDateTime) -> bool {
        now.date() > self.end
    }
    pub fn targets(&self, group: &str, id: &str) -> bool {
        targets(&self.groups, group, id)
    }
}

/// Hedef listesinde tek bir bilgisayar: `@pc:<kimlik>|<ad>` (mobil/lib/hedef.dart ile aynı). Diğer öğeler
/// sınıf (grup) adıdır. Eski sürümler bunu hiçbir gruba uymayan bir ad sayar, yani yanlış bilgisayara gitmez.
const COMPUTER_PREFIX: &str = "@pc:";

/// Tek bir bilgisayarın hedef öğesi (`@pc:<kimlik>|<ad>`).
pub fn computer_target(id: &str, name: &str) -> String {
    format!("{COMPUTER_PREFIX}{id}|{name}")
}

/// Hedef öğesi bir bilgisayarsa `(kimlik, ad)`
pub fn target_computer(target: &str) -> Option<(&str, &str)> {
    let t = target.trim().strip_prefix(COMPUTER_PREFIX)?;
    Some(t.split_once('|').unwrap_or((t, t)))
}

/// Hedefin gösterilecek adı: sınıf ya da bilgisayar adı.
pub fn target_name(target: &str) -> &str {
    target_computer(target).map_or(target, |(_, ad)| ad)
}

/// Hedef öğesi (sınıf ya da bilgisayar) bu bilgisayarı kapsıyor mu?
pub fn target_matches(target: &str, group: &str, id: &str) -> bool {
    match target_computer(target) {
        Some((pc, _)) => !pc.is_empty() && pc == id,
        None => target.trim().eq_ignore_ascii_case(group.trim()),
    }
}

/// Liste bu bilgisayarı kapsıyor mu? (boşsa tüm bilgisayarlar)
pub fn targets(list: &[String], group: &str, id: &str) -> bool {
    list.is_empty() || list.iter().any(|t| target_matches(t, group, id))
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum PopupSize {
    #[default]
    Small,
    Medium,
    Full,
}

impl PopupSize {
    pub const ALL: [PopupSize; 3] = [PopupSize::Small, PopupSize::Medium, PopupSize::Full];
    pub fn label(&self) -> &'static str {
        match self {
            PopupSize::Small => crate::tr!("Küçük (800x600)"),
            PopupSize::Medium => crate::tr!("Orta (1024x768)"),
            PopupSize::Full => crate::tr!("Tam ekran"),
        }
    }
    pub fn dims(&self) -> Option<[f32; 2]> {
        match self {
            PopupSize::Small => Some([800.0, 600.0]),
            PopupSize::Medium => Some([1024.0, 768.0]),
            PopupSize::Full => None,
        }
    }
}

/// Kilit açıkken öğrenci ekranında açılan bildirim penceresi.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Notification {
    pub id: u64,
    pub title: String,
    pub body: String,
    pub end: NaiveDate,
    pub size: PopupSize,
    /// Öğretmen "okudum/onaylıyorum" düğmesine basmalı ve onay sunucuya bildirilir.
    pub require_approval: bool,
    pub groups: Vec<String>,
}

impl Notification {
    pub fn is_active(&self, today: NaiveDate) -> bool {
        today <= self.end
    }
    pub fn targets(&self, group: &str, id: &str) -> bool {
        targets(&self.groups, group, id)
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum IdleAction {
    #[default]
    KeepRunning,
    Shutdown,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct ShutdownTime {
    pub enabled: bool,
    pub hour: u32,
    pub minute: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Settings {
    /// Kilitli durumda bu kadar dakika anahtar kullanılmazsa `idle_action` uygulanır.
    pub idle_minutes: u32,
    pub idle_action: IdleAction,
    /// Günlük otomatik kapanma saatleri.
    pub shutdown_times: Vec<ShutdownTime>,
    /// Günün son dersi bitince bilgisayar kapansın (istemci kendi ders programıyla, yönetim
    /// bağlantısı olmadan da uygular).
    pub shutdown_after_last_lesson: bool,
    /// Son ders bitiminden kaç dakika sonra kapansın (0–120).
    pub last_lesson_shutdown_delay: u32,
    /// Bilgisayar açıldığında (istemci başladığında) kilitli başlasın.
    pub lock_on_start: bool,
    /// Her ders bitiminde (teneffüste) kilitlensin.
    pub lock_at_lesson_end: bool,
    /// USB anahtarla açıldıysa, USB çıkarılınca tekrar kilitlensin.
    pub lock_on_usb_removal: bool,
    /// Kilitliyken Görev Yöneticisi engellensin (Windows).
    pub disable_task_manager: bool,
    /// Kilitlenince ses veren programlar duraklatılsın; durmazsa kapatılsın.
    pub stop_sound_on_lock: bool,
    /// Kilit ekranı ayarları.
    pub lock_message: String,
    pub lock_bg: [u8; 3],
    pub show_clock: bool,
    pub show_announcements: bool,
    pub show_lesson_status: bool,
    /// Ders bitiş zili (bkz. [`crate::zil`]).
    pub bell_at_lesson_end: bool,
    /// Öğretmen giriş zili: ders başlarken.
    pub bell_at_lesson_start: bool,
    /// Öğrenci giriş zili: dersten `student_entry_minutes` dakika önce.
    pub bell_at_student_entry: bool,
    pub student_entry_minutes: u32,
    /// Zillerin melodileri: hazır melodinin kimliği ya da `dosya:<ad>` (boş: klasik zil).
    pub melody_student: String,
    pub melody_teacher: String,
    pub melody_end: String,
    /// Derslere özel melodiler (sırası ders numarasıdır); boş olanlarda yukarıdaki melodi çalar.
    pub lesson_melodies: Vec<crate::zil::DersMelodisi>,
    /// Panele yüklenmiş melodi dosyaları (istemciler yönetimden çeker).
    pub melodies: Vec<crate::zil::Melodi>,
    /// Kilit açıkken ekranın köşesinde dersin bitimine kalan süre gösterilsin.
    pub show_lesson_timer: bool,
    /// Çalışması engellenen programlar (ör. "steam.exe").
    pub blocked_processes: Vec<String>,
    /// Kilit ekranında tam ekran resim / video gösterisi (medya listesi boş değilse).
    pub show_media: bool,
    /// Arayüz dili (ör. "en"). Boş: işletim sisteminin dili. Panel ve öğrenci bilgisayarları
    /// (kilit ekranı, bildirimler) bu dili kullanır; bkz. [`crate::i18n`].
    pub dil: String,
    /// Öğrenci bilgisayarında gelen dosyaların ve Drive klasörlerinin konduğu, kullanıcının ev dizinindeki
    /// klasörün adı (bkz. [`crate::util::user_dir`]).
    pub user_folder: String,
}

/// 1.5 ve öncesinin varsayılan kilit mesajı (artık olmayan öğretmen şifresinden söz eder).
const OLD_LOCK_MESSAGE: &str =
    "Bu bilgisayar kilitlidir. Kullanmak için öğretmen şifresini girin veya USB anahtarı takın.";

impl Settings {
    /// "Son ders bitince kapan" açıksa kapanmanın başlayacağı an (gün içindeki dakika).
    /// Ders programı boşsa `None`.
    pub fn last_lesson_shutdown_minute(&self, lessons: &[Lesson]) -> Option<u32> {
        if !self.shutdown_after_last_lesson {
            return None;
        }
        let last = lessons.iter().map(|l| l.end_min).max()?;
        Some((last + self.last_lesson_shutdown_delay.min(120)) % (24 * 60))
    }

    /// Eski sürümlerden kalan kayıtlı ayarları günceller. Değişiklik olduysa `true` döner.
    pub fn migrate(&mut self) -> bool {
        if self.lock_message.trim() == OLD_LOCK_MESSAGE {
            self.lock_message = Settings::default().lock_message;
            return true;
        }
        false
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            idle_minutes: 20,
            idle_action: IdleAction::KeepRunning,
            shutdown_times: vec![
                ShutdownTime { enabled: true, hour: 17, minute: 30 },
                ShutdownTime { enabled: false, hour: 17, minute: 30 },
                ShutdownTime { enabled: false, hour: 17, minute: 30 },
            ],
            shutdown_after_last_lesson: false,
            last_lesson_shutdown_delay: 0,
            lock_on_start: true,
            lock_at_lesson_end: false,
            lock_on_usb_removal: true,
            disable_task_manager: true,
            stop_sound_on_lock: true,
            lock_message: "Bu bilgisayar kilitlidir. Kullanmak için öğretmenin telefonundaki 5 haneli kodu girin.".into(),
            lock_bg: [18, 52, 96],
            show_clock: true,
            show_announcements: true,
            show_lesson_status: true,
            bell_at_lesson_end: true,
            bell_at_lesson_start: false,
            bell_at_student_entry: false,
            student_entry_minutes: 2,
            melody_student: String::new(),
            melody_teacher: String::new(),
            melody_end: String::new(),
            lesson_melodies: Vec::new(),
            melodies: Vec::new(),
            show_lesson_timer: true,
            blocked_processes: Vec::new(),
            show_media: true,
            dil: String::new(),
            user_folder: crate::util::DEFAULT_USER_FOLDER.into(),
        }
    }
}

/// İstemcinin eklenti klasöründe kurulu bir eklenti (ör. AKAC anfi); istemci panele bildirir.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct YerelEklenti {
    pub id: String,
    pub ad: String,
    pub surum: String,
    pub aciklama: String,
    /// Zil çalarken çalışır
    pub zil: bool,
}

/// Tek bir bilgisayara özel ayarlar: `None` olanlarda genel ayar ([`Settings`]) geçerlidir. Panel, bilgisayara
/// giden ayarları bunlarla birleştirip gönderir; bu yüzden eski istemcilerde de çalışır.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct BilgisayarAyari {
    pub lock_on_start: Option<bool>,
    pub lock_at_lesson_end: Option<bool>,
    pub lock_on_usb_removal: Option<bool>,
    pub disable_task_manager: Option<bool>,
    pub stop_sound_on_lock: Option<bool>,
    pub bell_at_lesson_end: Option<bool>,
    pub bell_at_lesson_start: Option<bool>,
    pub bell_at_student_entry: Option<bool>,
    pub student_entry_minutes: Option<u32>,
    pub melody_student: Option<String>,
    pub melody_teacher: Option<String>,
    pub melody_end: Option<String>,
    /// Bu bilgisayarda derslere özel melodiler (bkz. [`Settings::lesson_melodies`]).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub lesson_melodies: Vec<crate::zil::DersMelodisi>,
    pub show_lesson_timer: Option<bool>,
    pub show_media: Option<bool>,
    /// `Some(false)`: bilgisayar kendiliğinden kapanmaz (saatli, son ders ve boşta kapanma). `Some(true)`
    /// genel ayarla aynıdır.
    pub auto_shutdown: Option<bool>,
    /// Panel açılınca bu bilgisayar kapalıysa Wake on LAN / WLAN ile uyandırılır. Genel ayarı yoktur; yalnızca
    /// panel kullanır.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub auto_wake: bool,
    /// Bu bilgisayarda çalışmayacak eklentilerin kimlikleri. Listede olmayan kurulu eklenti çalışır.
    #[serde(skip_serializing_if = "BTreeSet::is_empty")]
    pub kapali_eklentiler: BTreeSet<String>,
}

impl BilgisayarAyari {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// Genel ayarların bu bilgisayarda geçerli hâli.
    pub fn apply(&self, general: &Settings) -> Settings {
        let mut s = general.clone();
        for (own, target) in [
            (self.lock_on_start, &mut s.lock_on_start),
            (self.lock_at_lesson_end, &mut s.lock_at_lesson_end),
            (self.lock_on_usb_removal, &mut s.lock_on_usb_removal),
            (self.disable_task_manager, &mut s.disable_task_manager),
            (self.stop_sound_on_lock, &mut s.stop_sound_on_lock),
            (self.bell_at_lesson_end, &mut s.bell_at_lesson_end),
            (self.bell_at_lesson_start, &mut s.bell_at_lesson_start),
            (self.bell_at_student_entry, &mut s.bell_at_student_entry),
            (self.show_lesson_timer, &mut s.show_lesson_timer),
            (self.show_media, &mut s.show_media),
        ] {
            if let Some(v) = own {
                *target = v;
            }
        }
        if self.auto_shutdown == Some(false) {
            s.shutdown_times.iter_mut().for_each(|t| t.enabled = false);
            s.shutdown_after_last_lesson = false;
            s.idle_action = IdleAction::KeepRunning;
        }
        self.apply_bells(&mut s);
        s
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub enum KeyKind {
    /// Argon2 PHC biçiminde şifre özeti.
    Password { hash: String },
    /// USB bellekteki anahtar dosyasının içeriğinin SHA-256 özeti.
    Usb { token_hash: String, disk: String },
    /// Mobil uygulamanın 5 haneli kod ürettiği gizli anahtar.
    /// Yalnızca yönetim bilgisayarında saklanır, istemcilere gönderilmez.
    Mobile { secret: String },
}

/// Bir öğretmen anahtarı. Düz şifre hiçbir yerde saklanmaz.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct KeyEntry {
    pub id: u64,
    pub teacher: String,
    pub kind: KeyKind,
    pub created: NaiveDateTime,
    /// Yönetici anahtarı (mobil): telefondan duyuru, medya ve ayar yönetimi de yapılabilir.
    /// Öğretmen anahtarı yalnızca kilit açar / kilitler.
    #[serde(default)]
    pub admin: bool,
}

impl KeyEntry {
    pub fn kind_label(&self) -> String {
        match &self.kind {
            KeyKind::Password { .. } => crate::tr!("Şifre").into(),
            KeyKind::Usb { disk, .. } => format!("USB ({disk})"),
            KeyKind::Mobile { .. } if self.admin => crate::tr!("Mobil kod (yönetici)").into(),
            KeyKind::Mobile { .. } => crate::tr!("Mobil kod (öğretmen)").into(),
        }
    }
}

/// Sunucunun bir istemciye gönderdiği yapılandırma paketi.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct ClientBundle {
    pub school: SchoolInfo,
    pub lessons: Vec<Lesson>,
    /// Günlere göre farklı ders saatleri (bkz. [`DayLessons`]). Eski istemciler bilmez, `lessons` ile devam eder.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub day_lessons: DayLessons,
    /// Bu bilgisayarı ilgilendiren sınav saatleri (bkz. [`crate::sinav`]). Eski istemciler bilmez.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub exams: Vec<crate::sinav::Exam>,
    pub announcements: Vec<Announcement>,
    pub notifications: Vec<Notification>,
    /// Bu bilgisayarda geçerli ayarlar (genel ayarlar ve `ozel` birleştirilmiş)
    pub settings: Settings,
    /// Bu bilgisayara özel ayarlar: panel kapalıyken telefondan genel ayar değişirse yeniden uygulanır.
    #[serde(skip_serializing_if = "BilgisayarAyari::is_empty")]
    pub ozel: BilgisayarAyari,
    pub keys: Vec<KeyEntry>,
    pub lab_secret: String,
    pub group: String,
    /// Sunucuda mobil anahtar var: kilit ekranında 5 haneli kod alanı gösterilir.
    /// (Mobil anahtarların kendisi istemcilere gönderilmez; kodu sunucu doğrular.)
    pub mobile_unlock: bool,
    /// Bu bilgisayarda eşitlenecek Google Drive klasörleri (dosyalar yönetimden çekilir).
    pub drive: Vec<DriveFolderSync>,
    /// Kilit ekranında sırayla gösterilecek resim ve videolar (dosyalar yönetimden çekilir).
    pub media: Vec<MediaItem>,
    /// Paneli gönderen yönetim programının sürümü (eski paneller boş bırakır).
    pub panel_version: String,
    /// Mobil anahtarların sürümü (özet). İstemcideki servisin anahtarları farklıysa servis,
    /// panelden şifreli yeni anahtarları ister (çevrimdışı mobil kod için). Mobil anahtar yoksa boş.
    pub mobile_rev: String,
    /// Bu bilgisayarın grubunun Drive hesabının sürümü (özet). Servisteki farklıysa servis panelden
    /// şifreli yetkiyi ister ve klasörü kendisi eşitler. Grubun hesabı yoksa `Some("")`; eski paneller
    /// göndermez (`None`), o zaman servise teklif yapılmaz.
    pub drive_rev: Option<String>,
    /// Mobil bulut köprüsü açıksa okul kimliği ve ortak anahtar (eski paneller göndermez).
    pub bulut: Option<BundleCloud>,
    /// Panel `ToServer::Oynatma` mesajını anlıyor (eski paneller bilmedikleri mesajda bağlantıyı keser).
    pub oynatma: bool,
}

/// Öğrenci bilgisayarının mobil bulut bilgisi (bkz. [`crate::bulut`]).
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct BundleCloud {
    /// Okul kimliği
    pub sid: String,
    /// Okulun ortak anahtarı (base64): durum ve medya parçaları
    pub kt: String,
    /// Panelin uyguladığı son işlem kimliği; bilgisayar yalnızca sonrakileri kendisi uygular
    pub son: String,
    /// Okulun kendi Firebase veritabanı (sunucu adı); 1.21 ve öncesi panellerde boş olabilir
    pub db: String,
}

impl ClientBundle {
    /// Eski panel ortak veritabanını kullanıyorsa (adres boş) mobil bulut kapalı sayılır.
    pub fn drop_shared_cloud(&mut self) {
        self.bulut.take_if(|b| b.db.is_empty());
    }
}

/// İstemcilerin medya dosyalarını çekerken kullandığı klasör adı (`transfer::fetch_file`).
pub const MEDIA_FETCH_FOLDER: &str = "__medya__";

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum MediaKind {
    #[default]
    Image,
    Video,
}

impl MediaKind {
    /// Dosya uzantısından tür; desteklenmeyen uzantıda `None`.
    pub fn of(name: &str) -> Option<MediaKind> {
        let ext = name.rsplit_once('.')?.1.to_ascii_lowercase();
        match ext.as_str() {
            "png" | "jpg" | "jpeg" | "gif" | "bmp" | "webp" => Some(MediaKind::Image),
            "mp4" | "m4v" | "webm" | "mkv" | "avi" | "mov" | "mpg" | "mpeg" | "wmv" | "ogv" | "flv" => Some(MediaKind::Video),
            _ => None,
        }
    }
    pub fn label(&self) -> &'static str {
        match self {
            MediaKind::Image => crate::tr!("Resim"),
            MediaKind::Video => crate::tr!("Video"),
        }
    }
}

/// Kilit ekranında gösterilen bir resim veya video.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct MediaItem {
    pub id: u64,
    /// Diskteki benzersiz dosya adı (ör. "12-tanitim.mp4"); istemci bu adla çeker.
    pub file: String,
    /// Kullanıcının gördüğü ad (eklenen dosyanın özgün adı).
    pub title: String,
    pub kind: MediaKind,
    pub size: u64,
    /// Resmin ekranda kalma süresi (saniye). Videolar sonuna kadar oynatılır.
    pub seconds: u32,
    /// Boş ise tüm sınıflar/gruplar.
    pub groups: Vec<String>,
    pub enabled: bool,
    /// Videonun sesi çalınsın mı (varsayılan: sessiz).
    pub sound: bool,
    /// Boş değilse dosya yerine bu adresteki video (http/https) oynatılır; `file` boş, `size` 0'dır.
    /// İstemciler indirmez, ffmpeg ile doğrudan akıtır.
    pub url: String,
}

impl MediaItem {
    pub fn targets(&self, group: &str, id: &str) -> bool {
        targets(&self.groups, group, id)
    }

    /// Dosya değil, video linki mi?
    pub fn is_link(&self) -> bool {
        !self.url.is_empty()
    }
}

/// YouTube video linki mi (youtube.com, youtu.be…)? Bunlar yt-dlp ile oynatılabilir adrese çevrilir.
pub fn is_youtube(url: &str) -> bool {
    let lower = url.trim().to_ascii_lowercase();
    let Some(rest) = lower.strip_prefix("https://").or_else(|| lower.strip_prefix("http://")) else { return false };
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host = host.rsplit_once('@').map_or(host, |(_, h)| h);
    let host = host.split(':').next().unwrap_or("");
    let host = ["www.", "m.", "music."].iter().find_map(|p| host.strip_prefix(p)).unwrap_or(host);
    matches!(host, "youtube.com" | "youtu.be" | "youtube-nocookie.com")
}

/// Kilit ekranına eklenebilecek video linki mi (http / https, boşluksuz)? Kırpılmış adresi döndürür.
pub fn video_url(s: &str) -> Option<String> {
    let s = s.trim();
    let lower = s.to_ascii_lowercase();
    let rest = lower.strip_prefix("https://").or_else(|| lower.strip_prefix("http://"))?;
    let ok = !rest.is_empty() && !rest.starts_with('/') && s.len() <= 2048 && !s.chars().any(|c| c.is_whitespace() || c.is_control());
    ok.then(|| s.to_string())
}

/// Panelin Drive'da tüm bilgisayarlar için açtığı klasörün adı (sınıf klasörleri sınıf adını taşır).
pub const DRIVE_ALL_FOLDER: &str = "Tüm Sınıflar";

/// İstemcide eşitlenen bir Drive klasörünün içeriği.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct DriveFolderSync {
    /// Drive klasör kimliği
    pub id: String,
    /// Klasör adı (istemcide ~/KilitX/Drive/<ad>)
    pub name: String,
    pub files: Vec<DriveFileInfo>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct DriveFileInfo {
    /// Klasör içinde benzersiz, temizlenmiş dosya adı
    pub name: String,
    pub size: u64,
    /// Değişiklik etiketi (Drive md5 özeti veya değiştirilme zamanı)
    pub version: String,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum PowerAction {
    Shutdown,
    Restart,
    Logoff,
}

impl PowerAction {
    pub fn label(&self) -> &'static str {
        match self {
            PowerAction::Shutdown => crate::tr!("Kapat"),
            PowerAction::Restart => crate::tr!("Yeniden Başlat"),
            PowerAction::Logoff => crate::tr!("Oturumu Kapat"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn media_kind_from_extension() {
        assert_eq!(MediaKind::of("afis.PNG"), Some(MediaKind::Image));
        assert_eq!(MediaKind::of("foto.jpeg"), Some(MediaKind::Image));
        assert_eq!(MediaKind::of("anim.gif"), Some(MediaKind::Image));
        assert_eq!(MediaKind::of("tanitim.mp4"), Some(MediaKind::Video));
        assert_eq!(MediaKind::of("klip.WebM"), Some(MediaKind::Video));
        assert_eq!(MediaKind::of("belge.pdf"), None);
        assert_eq!(MediaKind::of("uzantisiz"), None);
    }

    #[test]
    fn media_targets_and_old_bundles() {
        let m = MediaItem { groups: vec!["10-A".into()], enabled: true, ..Default::default() };
        assert!(m.targets("10-a", "pc1"));
        assert!(!m.targets("11-B", "pc1"));
        // Eski sürüm yönetimden gelen paket (medya alanı yok) sorunsuz okunur.
        let b: ClientBundle = serde_json::from_str(r#"{"group":"10-A"}"#).unwrap();
        assert!(b.media.is_empty());
        assert!(b.settings.show_media);
        // Eski kayıtlarda ses ve link alanı yok: sessiz dosya.
        let m: MediaItem = serde_json::from_str(r#"{"id":1,"file":"1-a.mp4","kind":"Video"}"#).unwrap();
        assert!(!m.sound && !m.is_link());
    }

    #[test]
    fn video_urls() {
        assert_eq!(video_url(" https://ornek.com/a.mp4 ").as_deref(), Some("https://ornek.com/a.mp4"));
        assert!(video_url("HTTP://ornek.com/canli.m3u8").is_some());
        assert!(video_url("ftp://ornek.com/a.mp4").is_none());
        assert!(video_url("https://").is_none());
        assert!(video_url("https://ornek.com/a b.mp4").is_none());
        assert!(video_url("C:\\video.mp4").is_none());
    }

    #[test]
    fn youtube_links() {
        for u in [
            "https://www.youtube.com/watch?v=abc",
            "https://youtu.be/abc?t=3",
            "http://m.youtube.com/watch?v=abc",
            "https://music.youtube.com/watch?v=abc",
            "https://www.youtube.com/shorts/abc",
            "https://YOUTUBE.com:443/live/abc",
        ] {
            assert!(is_youtube(u), "{u}");
        }
        for u in ["https://ornek.com/youtube.com/a.mp4", "https://notyoutube.com/x", "https://youtube.com.ornek.com/", "youtube.com/watch"] {
            assert!(!is_youtube(u), "{u}");
        }
    }
}

#[cfg(test)]
mod settings_migrate_tests {
    use super::*;

    #[test]
    fn day_lessons() {
        let general = default_lessons();
        let mut days = DayLessons::new();
        days.insert(day_key(5), vec![Lesson::new(510, 550)]);
        days.insert(day_key(6), Vec::new());
        assert_eq!(lessons_on(&general, &days, 1), general.as_slice());
        assert_eq!(lessons_on(&general, &days, 5), [Lesson::new(510, 550)].as_slice());
        assert!(lessons_on(&general, &days, 6).is_empty());
        // Günlere özel program yoksa paket eskisiyle aynı yazılır; eski paket de okunur.
        let b = ClientBundle { lessons: general.clone(), ..Default::default() };
        let json = serde_json::to_string(&b).unwrap();
        assert!(!json.contains("day_lessons"));
        let b = ClientBundle { day_lessons: days.clone(), ..Default::default() };
        let back: ClientBundle = serde_json::from_str(&serde_json::to_string(&b).unwrap()).unwrap();
        assert_eq!(back.day_lessons, days);
    }

    #[test]
    fn last_lesson_shutdown() {
        let lessons = [Lesson::new(8 * 60 + 30, 9 * 60 + 10), Lesson::new(15 * 60 + 20, 16 * 60), Lesson::new(9 * 60 + 20, 10 * 60)];
        let mut s = Settings::default();
        assert_eq!(s.last_lesson_shutdown_minute(&lessons), None);
        s.shutdown_after_last_lesson = true;
        assert_eq!(s.last_lesson_shutdown_minute(&lessons), Some(16 * 60));
        s.last_lesson_shutdown_delay = 15;
        assert_eq!(s.last_lesson_shutdown_minute(&lessons), Some(16 * 60 + 15));
        assert_eq!(s.last_lesson_shutdown_minute(&[]), None);
        // Gece yarısını geçerse ertesi günün dakikası
        s.last_lesson_shutdown_delay = 500;
        assert_eq!(s.last_lesson_shutdown_minute(&[Lesson::new(23 * 60, 23 * 60 + 30)]), Some(90));
        // Eski ayar dosyasında alan yoksa kapalıdır.
        let old: Settings = serde_json::from_str(r#"{"idle_minutes":10}"#).unwrap();
        assert!(!old.shutdown_after_last_lesson);
    }

    #[test]
    fn replaces_old_default_lock_message() {
        let mut s = Settings { lock_message: OLD_LOCK_MESSAGE.into(), ..Settings::default() };
        assert!(s.migrate());
        assert_eq!(s.lock_message, Settings::default().lock_message);
    }

    #[test]
    fn keeps_custom_lock_message() {
        let mut s = Settings { lock_message: "Okulumuzun kendi mesajı".into(), ..Settings::default() };
        assert!(!s.migrate());
        assert_eq!(s.lock_message, "Okulumuzun kendi mesajı");
    }
}
