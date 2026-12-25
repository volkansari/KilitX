//! Mobil bulut köprüsünün panel tarafı (Firebase Realtime Database; bkz. [`kilitx_common::bulut`]).
//!
//! Öğrenci bilgisayarları telefon komutlarını panel olmadan da uygular. Panel açıkken:
//! - her mobil anahtara okulun ortak anahtarlarını yazar (`anahtarlar/{no}`),
//! - yönetici telefonları için ayarların ve listelerin anlık görüntüsünü yayınlar (`durum/yonetici`),
//! - telefonlardan gelen kalıcı işlemleri (`olay/islemler`) kendi verisine işler; böylece panel
//!   kapalıyken yapılan değişiklikler de kaybolmaz ve sonraki paketlerle tüm bilgisayarlara gider,
//! - eski komutları, işlemleri ve yarım kalan yüklemeleri temizler.

use std::collections::BTreeMap;
use std::sync::Mutex;
use std::thread;
use std::time::{Duration, Instant};

use chrono::{DateTime, Local};
use kilitx_common::b64;
use kilitx_common::bulut::*;
use kilitx_common::models::*;
use kilitx_common::{totp, tr};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::state::{lock, Shared, SharedRef};

/// Yönetici durumu en fazla bu sıklıkla yazılır.
const STATE_MIN_INTERVAL: Duration = Duration::from_secs(15);

/// Diskte saklanan bulut ayarları (`yonetim.json`).
#[derive(Serialize, Deserialize, Default, Clone)]
#[serde(default)]
pub struct BulutConfig {
    /// Köprü açık
    pub enabled: bool,
    /// Okul kimliği (QR kodlarına ve bilgisayarlara gider)
    pub school_id: String,
    /// Ortak anahtarlar (base64): öğretmen/okul (`kt`) ve yönetici (`ka`)
    pub teacher_key: String,
    pub admin_key: String,
    /// Önceki ortak anahtarlar (yenilemeden önce yüklenen medya parçaları için)
    pub old_teacher_keys: Vec<String>,
    /// Ortak anahtarların verildiği mobil anahtarlar: no -> yönetici mi
    pub published: BTreeMap<u64, bool>,
    /// Panelin uyguladığı son işlem kimliği
    pub son: String,
    /// Okulun kendi Firebase veritabanı (sunucu adı). Boşken köprü çalışmaz.
    pub db: String,
    /// İşlem günlüğünün ve telefondan gönderilen dosyaların bulutta saklandığı gün (0: varsayılan)
    pub log_days: i64,
    pub file_days: i64,
    /// Web uygulamasının yayınlandığı kendi Firebase Hosting sitesi ve yayınlanan sürüm (bkz. `web_yayin`)
    pub web_site: String,
    pub web_version: String,
    /// Verisi silinecek yerler (adres ya da okul kimliği değişti, kullanıcı silmek istedi)
    pub to_wipe: Vec<CloudPlace>,
}

/// Bir okulun buluttaki yeri.
#[derive(Serialize, Deserialize, Default, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct CloudPlace {
    pub db: String,
    pub sid: String,
}

/// Saklama süreleri (gün). Öğrenci bilgisayarları 7 günden eski dosyayı zaten aramaz.
pub const LOG_DAYS: std::ops::RangeInclusive<i64> = 7..=90;
pub const FILE_DAYS: std::ops::RangeInclusive<i64> = 1..=7;

impl BulutConfig {
    /// Okul kimliğini ve ortak anahtarları gerekirse üretir; değişiklik olduysa `true`.
    pub fn ensure_ids(&mut self) -> bool {
        let mut changed = false;
        if self.school_id.is_empty() {
            self.school_id = new_school_id();
            changed = true;
        }
        for k in [&mut self.teacher_key, &mut self.admin_key] {
            if decode_key(k).is_none() {
                *k = b64::encode(&random_key());
                changed = true;
            }
        }
        changed
    }

    pub fn log_days(&self) -> i64 {
        if self.log_days == 0 { LOG_KEEP_DAYS } else { self.log_days.clamp(*LOG_DAYS.start(), *LOG_DAYS.end()) }
    }

    pub fn file_days(&self) -> i64 {
        if self.file_days == 0 { *FILE_DAYS.end() } else { self.file_days.clamp(*FILE_DAYS.start(), *FILE_DAYS.end()) }
    }

    /// Öğretmenlere verilecek web uygulaması adresi.
    pub fn web_address(&self) -> String {
        if self.web_site.is_empty() { "labkilit.web.app".into() } else { format!("{}.web.app", self.web_site) }
    }

    pub fn place(&self) -> CloudPlace {
        CloudPlace { db: self.db.clone(), sid: self.school_id.clone() }
    }

    /// Köprü açık ve okulun veritabanı bağlı mı? (1.21'de ortak veritabanını kullanan okulda adres boştur.)
    pub fn active(&self) -> bool {
        self.enabled && !self.db.is_empty()
    }

    /// Şimdiki yerdeki verinin silinmesini ister (`Publisher` siler; olmazsa yeniden dener).
    pub fn wipe_current(&mut self) {
        let p = self.place();
        if !p.sid.is_empty() && !self.to_wipe.contains(&p) {
            self.to_wipe.push(p);
        }
    }

    /// Başka bir veritabanına geçer; eskisindeki veri silinir.
    pub fn move_to(&mut self, host: String) {
        if host == self.db {
            return;
        }
        // Adresi elle yazılan eski ortak veritabanı aynı yerdir; kullanılmakta olan veri silinmez.
        if db_root(&host) != db_root(&self.db) {
            self.wipe_current();
        }
        self.db = host;
        self.after_move();
    }

    /// Yeni okul kimliği ve ortak anahtarlar üretir: eski QR kodların bulut erişimi biter.
    pub fn renew_school(&mut self) {
        self.wipe_current();
        self.school_id.clear();
        self.teacher_key.clear();
        self.admin_key.clear();
        self.ensure_ids();
        self.after_move();
    }

    fn after_move(&mut self) {
        let p = self.place();
        self.to_wipe.retain(|w| w.sid != p.sid || db_root(&w.db) != db_root(&p.db));
        if !self.enabled {
            // Yeni yerde henüz kayıt yok; kapalı köprü orada silecek bir şey aramasın.
            self.published.clear();
        }
    }

    /// QR koduna yazılacak bulut bilgisi.
    pub fn cloud_ref(&self, key_id: u64, admin: bool) -> Option<totp::CloudRef<'_>> {
        (!self.school_id.is_empty() && !self.db.is_empty()).then_some(totp::CloudRef { school_id: &self.school_id, key_id, admin, db: &self.db })
    }

    /// Telefonlara bulut ayarlarını veren QR bağlantısı (köprü çalışmıyorsa yok).
    pub fn connection_uri(&self) -> Option<String> {
        (self.active() && !self.school_id.is_empty()).then(|| totp::connection_uri(&self.school_id, &self.db))
    }

    /// Öğrenci bilgisayarına giden bulut bilgisi (köprü çalışmıyorsa yok).
    pub fn for_bundle(&self) -> Option<BundleCloud> {
        (self.active() && !self.school_id.is_empty()).then(|| BundleCloud {
            sid: self.school_id.clone(),
            kt: self.teacher_key.clone(),
            son: self.son.clone(),
            db: self.db.clone(),
        })
    }
}

/// Panelde gösterilen çalışma durumu.
#[derive(Clone, Default)]
pub struct Status {
    pub last_ok: Option<DateTime<Local>>,
    pub error: Option<String>,
    pub applied: u64,
    pub last_change: Option<String>,
    /// Silinmeyi bekleyen bulut verisi silinemedi
    pub wipe_error: Option<String>,
}

static STATUS: Mutex<Status> = Mutex::new(Status { last_ok: None, error: None, applied: 0, last_change: None, wipe_error: None });

pub fn status() -> Status {
    STATUS.lock().map(|s| s.clone()).unwrap_or_default()
}

fn set_status(f: impl FnOnce(&mut Status)) {
    if let Ok(mut s) = STATUS.lock() {
        f(&mut s);
    }
}

pub fn start(sh: SharedRef) {
    {
        let sh = sh.clone();
        thread::spawn(move || {
            let mut p = Publisher::default();
            loop {
                let wait = p.step(&sh);
                thread::sleep(wait);
            }
        });
    }
    thread::spawn(move || listen_loop(sh));
}

// ---------------------------------------------------------------- Yayınlama

#[derive(Default)]
struct Publisher {
    place: CloudPlace,
    /// Silme en son bu zaman denendi ve başarısız oldu
    wipe_failed: Option<Instant>,
    /// Anahtar kayıtları en son bu anahtar kümesi ve ortak anahtarlarla yazıldı
    keys_written: Option<(BTreeMap<u64, bool>, String, String)>,
    /// Silinecek anahtar kayıtları
    to_delete: Vec<u64>,
    /// Yönetici durumunun özeti ve yazılma zamanı
    written: Option<(String, Instant)>,
    last_cleanup: Option<Instant>,
}

impl Publisher {
    fn step(&mut self, sh: &SharedRef) -> Duration {
        self.wipe(sh);
        let (cfg, keys, admin_state, panel_id) = {
            let mut s = lock(sh);
            if !s.data.bulut.active() {
                drop(s);
                self.disable(sh);
                return Duration::from_secs(10);
            }
            if s.data.bulut.ensure_ids() {
                s.save();
            }
            self.rotate_if_needed(&mut s);
            let keys: BTreeMap<u64, (String, String, bool)> = s
                .data
                .keys
                .iter()
                .filter_map(|k| match &k.kind {
                    KeyKind::Mobile { secret } => Some((k.id, (k.teacher.clone(), secret.clone(), k.admin))),
                    _ => None,
                })
                .collect();
            (s.data.bulut.clone(), keys, admin_state(&s), s.panel_id.clone())
        };
        if self.place != cfg.place() {
            self.place = cfg.place();
            self.keys_written = None;
            self.written = None;
        }
        let db = Rtdb::new(&cfg.school_id, &cfg.db);
        match self.publish(&db, &cfg, &keys, &admin_state, &panel_id) {
            Ok(()) => {
                set_status(|st| {
                    st.last_ok = Some(Local::now());
                    st.error = None;
                });
                Duration::from_secs(10)
            }
            Err(e) => {
                set_status(|st| st.error = Some(e));
                Duration::from_secs(30)
            }
        }
    }

    /// Silinmesi istenen bulut verisini siler. Ulaşılamayan (ör. kapatılmış) eski veritabanı köprüyü durdurmaz;
    /// 10 dakikada bir yeniden denenir.
    fn wipe(&mut self, sh: &SharedRef) {
        let (places, current, son) = {
            let s = lock(sh);
            let b = &s.data.bulut;
            (b.to_wipe.clone(), b.place(), b.son.clone())
        };
        if places.is_empty() {
            self.wipe_failed = None;
            set_status(|st| st.wipe_error = None);
            return;
        }
        if self.wipe_failed.is_some_and(|t| t.elapsed() < Duration::from_secs(600)) {
            return;
        }
        self.wipe_failed = None;
        let mut error = None;
        for p in places {
            // Kullanılmakta olan yerde panelin henüz işlemediği telefon değişiklikleri korunur.
            let keep_after = (p == current).then_some(son.as_str());
            match wipe_place(&Rtdb::new(&p.sid, &p.db), keep_after) {
                Ok(()) => {
                    let mut s = lock(sh);
                    s.data.bulut.to_wipe.retain(|w| *w != p);
                    s.save();
                    s.log(tr!("📱 Buluttaki veriler silindi"));
                    if p == current {
                        // Açık köprü kayıtları hemen yeniden yazsın.
                        self.keys_written = None;
                        self.written = None;
                    }
                }
                Err(e) => error = Some(e),
            }
        }
        if error.is_some() {
            self.wipe_failed = Some(Instant::now());
        }
        set_status(|st| st.wipe_error = error);
    }

    /// Bir mobil anahtar silindiyse ya da yöneticilikten çıktıysa ortak anahtarlar yenilenir; böylece
    /// eski anahtarın sahibi bundan sonraki durumları okuyamaz.
    fn rotate_if_needed(&mut self, s: &mut Shared) {
        let current: BTreeMap<u64, bool> =
            s.data.keys.iter().filter(|k| matches!(k.kind, KeyKind::Mobile { .. })).map(|k| (k.id, k.admin)).collect();
        let cfg = &mut s.data.bulut;
        if cfg.published == current {
            return;
        }
        let removed: Vec<u64> = cfg.published.keys().filter(|id| !current.contains_key(id)).copied().collect();
        let admin_lost = cfg.published.iter().any(|(id, a)| *a && current.get(id) != Some(&true));
        if !removed.is_empty() {
            let old = std::mem::replace(&mut cfg.teacher_key, b64::encode(&random_key()));
            cfg.old_teacher_keys.insert(0, old);
            cfg.old_teacher_keys.truncate(3);
        }
        if !removed.is_empty() || admin_lost {
            cfg.admin_key = b64::encode(&random_key());
        }
        cfg.published = current;
        self.to_delete.extend(removed);
        if cfg.enabled {
            // Bilgisayarlar yeni ortak anahtarı alsın.
            s.save();
            s.push_bundles();
        } else {
            s.save();
        }
    }

    fn publish(
        &mut self,
        db: &Rtdb,
        cfg: &BulutConfig,
        keys: &BTreeMap<u64, (String, String, bool)>,
        admin: &Value,
        panel_id: &kilitx_common::sign::Identity,
    ) -> Result<(), String> {
        let sid = &cfg.school_id;
        let akey = decode_key(&cfg.admin_key).ok_or(tr!("yönetici anahtarı bozuk"))?;

        // 1. Her mobil anahtara ortak anahtarlar
        let current: BTreeMap<u64, bool> = keys.iter().map(|(id, (_, _, a))| (*id, *a)).collect();
        let mark = (current.clone(), cfg.teacher_key.clone(), cfg.admin_key.clone());
        if self.keys_written.as_ref() != Some(&mark) {
            // Önce imzalı geçerli anahtar listesi: silinen / yöneticilikten çıkarılan anahtarın komutlarını
            // ve kodlarını panele bağlı olmayan bilgisayarlar da hemen reddeder.
            let list = GecerliAnahtarlar { t: Local::now().timestamp(), anahtarlar: current.iter().map(|(k, a)| (*k, *a)).collect() };
            db.put("olay/gecerli", &ImzaliListe::sign(panel_id, sid, &list))?;
            for (id, (teacher, secret, is_admin)) in keys {
                let rec = AnahtarKaydi {
                    t: cfg.teacher_key.clone(),
                    a: is_admin.then(|| cfg.admin_key.clone()),
                    y: *is_admin,
                    ad: teacher.clone(),
                };
                let no = id.to_string();
                db.put(&format!("anahtarlar/{no}"), &Kayit::seal(&no, &key_from_secret(secret), &aad("anahtar", sid, &no), &rec))?;
            }
            self.keys_written = Some(mark);
            self.written = None;
        }
        while let Some(id) = self.to_delete.last().copied() {
            db.delete(&format!("anahtarlar/{id}"))?;
            self.to_delete.pop();
        }

        // 2. Yönetici durumu (değiştiyse, en fazla 15 saniyede bir)
        let hash = kilitx_common::crypto::sha256_hex(admin.to_string().as_bytes());
        let due = match &self.written {
            None => true,
            Some((h, t)) => *h != hash && t.elapsed() >= STATE_MIN_INTERVAL,
        };
        if due {
            let mut v = admin.clone();
            v["zaman"] = json!(Local::now().format("%d.%m.%Y %H:%M:%S").to_string());
            db.put("durum/yonetici", &Kayit::seal("", &akey, &aad("durum", sid, "yonetici"), &v))?;
            self.written = Some((hash, Instant::now()));
        }

        // 3. Saatte bir temizlik: eski komutlar, işlemler ve yarım kalan yüklemeler
        if self.last_cleanup.is_none_or(|t| t.elapsed() > Duration::from_secs(3600)) {
            let now_ms = Local::now().timestamp_millis();
            let old = |id: &str, max_secs: i64| id_time_ms(id).is_none_or(|t| now_ms - t > max_secs * 1000);
            for id in db.keys("olay/komutlar")? {
                if old(&id, 600) {
                    db.delete(&format!("olay/komutlar/{id}"))?;
                }
            }
            for id in db.keys("olay/islemler")? {
                if old(&id, cfg.log_days() * 86400) {
                    db.delete(&format!("olay/islemler/{id}"))?;
                }
            }
            for id in db.keys("parcalar")? {
                if old(&id, cfg.file_days() * 86400) {
                    db.delete(&format!("parcalar/{id}"))?;
                }
            }
            for id in duplicate_computers(db, cfg)? {
                db.delete(&format!("bilgisayarlar/{id}"))?;
            }
            self.last_cleanup = Some(Instant::now());
        }
        Ok(())
    }

    /// Köprü kapatıldı: Firebase'deki anahtar ve durum kayıtları silinir.
    fn disable(&mut self, sh: &SharedRef) {
        let (sid, host, published) = {
            let s = lock(sh);
            let b = &s.data.bulut;
            (b.school_id.clone(), b.db.clone(), b.published.clone())
        };
        if published.is_empty() || sid.is_empty() {
            return;
        }
        // Adres boşsa 1.21 ve öncesinden kalan kayıtlar eski ortak veritabanındadır.
        let db = Rtdb::new(&sid, &host);
        let mut res = Ok(());
        for id in published.keys().chain(self.to_delete.iter()) {
            res = res.and_then(|_| db.delete(&format!("anahtarlar/{id}")));
        }
        // Kurallar yalnızca tek tek kayıtların silinmesine izin verir.
        res = res.and_then(|_| db.delete("durum/yonetici"));
        match res {
            Ok(()) => {
                let mut s = lock(sh);
                s.data.bulut.published.clear();
                // Yeniden açıldığında eski telefonlar eski ortak anahtarla okuyamasın.
                s.data.bulut.teacher_key.clear();
                s.data.bulut.admin_key.clear();
                if host.is_empty() {
                    s.data.bulut.wipe_current();
                }
                s.save();
                s.push_bundles();
                self.to_delete.clear();
                self.keys_written = None;
                self.written = None;
                set_status(|st| st.error = None);
            }
            Err(e) => set_status(|st| st.error = Some(e)),
        }
    }
}

/// Bir okulun buluttaki tüm kayıtlarını siler. Kurallar yalnızca tek tek kayıtların silinmesine izin verir.
/// `keep_after`: bu işlem kimliğinden sonraki telefon değişiklikleri kalır.
fn wipe_place(db: &Rtdb, keep_after: Option<&str>) -> Result<(), String> {
    // Firebase art arda hızlı gelen isteklere 429 döndürür: aralıklı silinir, sınırda beklenip yeniden denenir.
    fn calm<T>(f: impl Fn() -> Result<T, String>) -> Result<T, String> {
        for secs in [2, 5, 15, 30] {
            match f() {
                Err(e) if e.starts_with("Firebase 429") => thread::sleep(Duration::from_secs(secs)),
                res => {
                    thread::sleep(Duration::from_millis(150));
                    return res;
                }
            }
        }
        f()
    }
    for path in ["anahtarlar", "durum", "bilgisayarlar", "olay/komutlar", "olay/islemler", "parcalar"] {
        for id in calm(|| db.keys(path))? {
            let pending = matches!(path, "olay/islemler") && keep_after.is_some_and(|son| id.as_str() > son);
            if !pending {
                calm(|| db.delete(&format!("{path}/{id}")))?;
            }
        }
    }
    calm(|| db.delete("olay/gecerli"))
}

/// Aynı bilgisayarın eski kimlikle kalmış durum kayıtları (bkz. `eski_kopyalar`). Okunamayan kayıtlara
/// (yenilenmeden önceki ortak anahtar) dokunulmaz; telefonlar da onları göremez.
fn duplicate_computers(db: &Rtdb, cfg: &BulutConfig) -> Result<Vec<String>, String> {
    let sid = &cfg.school_id;
    let keys: Vec<[u8; 32]> =
        std::iter::once(&cfg.teacher_key).chain(&cfg.old_teacher_keys).filter_map(|k| decode_key(k)).collect();
    let records: BTreeMap<String, Kayit> = db.get("bilgisayarlar")?.unwrap_or_default();
    let states: Vec<(String, BilgisayarDurumu)> = records
        .into_iter()
        .filter_map(|(id, rec)| {
            let ad = aad("bilgisayar", sid, &id);
            let state = keys.iter().find_map(|k| rec.open::<BilgisayarDurumu>(k, &ad).ok())?;
            Some((id, state))
        })
        .collect();
    Ok(kilitx_common::bulut::eski_kopyalar(&states))
}

/// Veritabanı kullanılabilir mi? Deneme kaydı yazar, okur ve siler; güvenlik kurallarını da denetler.
pub fn test_db(host: &str) -> Result<(), String> {
    let rules = || tr!("Güvenlik kuralları yüklenmemiş ya da farklı. Kuralları kopyalayıp Firebase'e yapıştırın.").to_string();
    let explain = |e: String| if e.starts_with("Firebase 401") || e.starts_with("Firebase 403") { rules() } else { e };
    let sid = new_school_id();
    let db = Rtdb::new(&sid, host);
    let key = random_key();
    let ad = aad("anahtar", &sid, "1");
    db.put("anahtarlar/1", &Kayit::seal("1", &key, &ad, &json!({ "deneme": true }))).map_err(explain)?;
    let read = db.get::<Kayit>("anahtarlar/1").map_err(explain);
    let _ = db.delete("anahtarlar/1");
    if read?.and_then(|r| r.open::<Value>(&key, &ad).ok()).is_none() {
        return Err(tr!("Yazılan deneme kaydı geri okunamadı.").into());
    }
    // Kurallar açık bırakılmışsa ("test modu") bu okuma başarılı olur.
    if db.get::<Value>("").is_ok() {
        return Err(rules());
    }
    Ok(())
}

/// Yönetici telefonlarının gördüğü durum: paneldeki ayarlar ve listeler.
fn admin_state(s: &Shared) -> Value {
    let computers: Vec<Value> = s
        .clients
        .values()
        .map(|c| json!({ "no": c.id, "ad": c.hostname, "grup": c.group, "acik": c.online, "kilitli": c.locked, "surum": c.version }))
        .collect();
    let keys: Vec<Value> = s
        .data
        .keys
        .iter()
        .map(|k| {
            json!({
                "no": k.id, "ad": k.teacher, "tur": k.kind_label(),
                "mobil": matches!(k.kind, KeyKind::Mobile { .. }), "yonetici": k.admin,
                "olusturma": k.created.format("%d.%m.%Y").to_string(),
            })
        })
        .collect();
    let acks: BTreeMap<String, &Vec<String>> = s.data.acks.iter().map(|(k, v)| (k.to_string(), v)).collect();
    json!({
        "panel": kilitx_common::VERSION,
        "son": s.data.bulut.son,
        "okul": s.data.school.name,
        "gruplar_hepsi": s.all_groups(),
        "bilgisayarlar": computers,
        "okul_bilgi": s.data.school,
        "dersler": s.data.lessons,
        // Her zaman yazılır: telefon bu alan varsa günlere göre düzenlemeyi gösterir (eski panel yazmaz).
        "gun_dersleri": s.data.day_lessons,
        // Her zaman yazılır: telefon bu alan varsa sınav saatlerini gösterir (eski panel yazmaz).
        "sinavlar": s.data.exams,
        "ayarlar": s.data.settings,
        "gruplar": s.data.groups,
        // Biçimli içerik (gömülü resimler) buluta gönderilmez; telefon başlığı ve düz metni gösterir.
        "duyurular": s.data.announcements.iter().map(|a| kilitx_common::models::Announcement { html: String::new(), ..a.clone() }).collect::<Vec<_>>(),
        "bildirimler": s.data.notifications,
        "onaylar": acks,
        "medya": s.data.media,
        // Yalnızca dosya adı ve numarası; bilgisayardaki yolu gönderilmez.
        "oynatma": s.data.oynatma.iter().filter(|d| d.oge.boyut > 0).map(|d| &d.oge).collect::<Vec<_>>(),
        "anahtarlar": keys,
    })
}

// ---------------------------------------------------------------- İşlem günlüğü

/// İşlem günlüğünü canlı dinler; yeni işlemleri panelin verisine işler.
fn listen_loop(sh: SharedRef) {
    loop {
        let (enabled, place) = {
            let s = lock(&sh);
            (s.data.bulut.active(), s.data.bulut.place())
        };
        let sid = place.sid.clone();
        if !enabled || sid.is_empty() {
            thread::sleep(Duration::from_secs(10));
            continue;
        }
        let db = Rtdb::new(&sid, &place.db);
        let mut tree = Value::Null;
        let res = db.stream("olay/islemler", |event, path, data| {
            let still = {
                let s = lock(&sh);
                s.data.bulut.active() && s.data.bulut.place() == place
            };
            if still && event != "keep-alive" {
                apply_event(&mut tree, event, path, data);
                process_log(&sh, &db, &sid, &tree);
            }
            still
        });
        if let Err(e) = res {
            set_status(|st| st.error = Some(e));
            thread::sleep(Duration::from_secs(15));
        }
    }
}

/// Henüz uygulanmamış işlemleri sırayla uygular.
fn process_log(sh: &SharedRef, db: &Rtdb, sid: &str, tree: &Value) {
    let Some(entries) = tree.as_object() else { return };
    let son = lock(sh).data.bulut.son.clone();
    let mut ids: Vec<&String> = entries.keys().filter(|id| id.as_str() > son.as_str()).collect();
    ids.sort();
    if ids.is_empty() {
        return;
    }
    for id in ids {
        let rec: Option<Kayit> = serde_json::from_value(entries[id].clone()).ok();
        let msg = match rec {
            Some(rec) => apply_record(sh, db, sid, id, &rec),
            None => tr!("geçersiz kayıt atlandı").into(),
        };
        let mut s = lock(sh);
        s.data.bulut.son = id.clone();
        s.save();
        s.log(format!("📱 {msg}"));
        set_status(|st| {
            st.applied += 1;
            st.last_change = Some(format!("{} — {msg}", Local::now().format("%H:%M")));
        });
    }
    lock(sh).push_bundles();
}

/// Bir işlem kaydını doğrular ve uygular; günlüğe yazılacak metni döndürür.
fn apply_record(sh: &SharedRef, db: &Rtdb, sid: &str, id: &str, rec: &Kayit) -> String {
    let Ok(key_id) = rec.k.parse::<u64>() else { return tr!("anahtar numarası olmayan işlem atlandı").into() };
    let found = {
        let s = lock(sh);
        s.data.keys.iter().find(|k| k.id == key_id).and_then(|k| match &k.kind {
            KeyKind::Mobile { secret } => Some((k.teacher.clone(), secret.clone(), k.admin)),
            _ => None,
        })
    };
    let Some((who, secret, admin)) = found else { return tr!("bilinmeyen anahtardan (#{no}) işlem atlandı", no = key_id) };
    let kayit: IslemKaydi = match rec.open(&key_from_secret(&secret), &aad("islem", sid, id)) {
        Ok(k) => k,
        Err(e) => return tr!("{ogretmen}: işlem doğrulanamadı ({hata})", ogretmen = who, hata = e),
    };
    if !admin && !kayit.islem.teacher_allowed() {
        return tr!("{ogretmen}: yönetici olmayan anahtarın işlemi reddedildi", ogretmen = who);
    }
    match apply_islem(sh, db, sid, key_id, kayit.islem) {
        Ok(what) => tr!("{ogretmen} (telefon): {islem}", ogretmen = who, islem = what),
        Err(e) => tr!("{ogretmen} (telefon): uygulanamadı — {hata}", ogretmen = who, hata = e),
    }
}

fn apply_islem(sh: &SharedRef, db: &Rtdb, sid: &str, sender: u64, islem: Islem) -> Result<String, String> {
    if let Islem::MedyaEkle { medya, yukleme, parca, ozet } = &islem {
        return add_media(sh, db, sid, medya, yukleme, *parca, ozet);
    }
    if let Islem::DosyaGonder { ad, boyut, gruplar, yukleme, parca, ozet, tahta } = &islem {
        let file = SentFile { ad, boyut: *boyut, gruplar, yukleme, parca: *parca, ozet, tahta: tahta.as_deref() };
        return send_file(sh, db, sid, &file);
    }
    if let Islem::MedyaSil { no } = islem {
        let title = lock(sh).data.media.iter().find(|m| m.id == no).map(|m| m.title.clone());
        crate::media::remove(sh, no);
        return Ok(tr!("medya silindi: {dosya}", dosya = title.unwrap_or_default()));
    }
    let mut s = lock(sh);
    let what = match islem {
        Islem::Okul { okul } => {
            s.data.school = okul;
            tr!("okul bilgileri güncellendi").to_string()
        }
        Islem::DersSaatleri { mut dersler, gunler } => {
            let gecersiz = |v: &[kilitx_common::models::Lesson]| v.iter().any(|l| l.start_min >= l.end_min || l.end_min >= 24 * 60);
            if gecersiz(&dersler) || gunler.as_ref().is_some_and(|g| g.iter().any(|(d, v)| !kilitx_common::models::is_day_key(d) || gecersiz(v))) {
                return Err(tr!("ders saatleri geçersiz").into());
            }
            dersler.sort_by_key(|l| l.start_min);
            s.data.lessons = dersler;
            if let Some(mut g) = gunler {
                for v in g.values_mut() {
                    v.sort_by_key(|l| l.start_min);
                }
                s.data.day_lessons = g;
            }
            s.data.lessons_initialized = true;
            tr!("ders saatleri güncellendi").into()
        }
        Islem::Ayarlar { ayarlar } => {
            s.data.settings = ayarlar;
            tr!("ayarlar güncellendi").into()
        }
        Islem::Gruplar { gruplar } => {
            s.data.groups = clean_groups(&gruplar);
            tr!("gruplar güncellendi").into()
        }
        Islem::DuyuruEkle { mut duyuru } => {
            duyuru.groups = clean_groups(&duyuru.groups);
            // Biçimli içerik yalnızca süzülmüş hâliyle saklanır (istemci de ayrıca süzer).
            if !duyuru.html.is_empty() {
                duyuru.html = kilitx_common::html::sanitize(&duyuru.html);
                if duyuru.html.len() > kilitx_common::html::MAX_HTML_BYTES {
                    duyuru.html.clear();
                }
            }
            let t = duyuru.title.clone();
            // Aynı numaralı duyuru varsa sırası korunarak güncellenir.
            match s.data.announcements.iter_mut().find(|a| a.id == duyuru.id) {
                Some(a) => *a = duyuru,
                None => s.data.announcements.push(duyuru),
            }
            tr!("duyuru eklendi: {baslik}", baslik = t)
        }
        Islem::DuyuruSil { no } => {
            s.data.announcements.retain(|a| a.id != no);
            tr!("duyuru silindi").into()
        }
        Islem::BildirimEkle { mut bildirim } => {
            bildirim.groups = clean_groups(&bildirim.groups);
            s.data.notifications.retain(|n| n.id != bildirim.id);
            let t = bildirim.title.clone();
            s.data.notifications.push(bildirim);
            tr!("bildirim eklendi: {baslik}", baslik = t)
        }
        Islem::BildirimSil { no } => {
            s.data.notifications.retain(|n| n.id != no);
            s.data.acks.remove(&no);
            tr!("bildirim silindi").into()
        }
        Islem::MedyaDuzenle { no, etkin, sure, gruplar } => {
            let Some(m) = s.data.media.iter_mut().find(|m| m.id == no) else { return Err(tr!("medya bulunamadı").into()) };
            if let Some(e) = etkin {
                m.enabled = e;
            }
            if let Some(x) = sure {
                m.seconds = x.clamp(1, 3600);
            }
            if let Some(g) = gruplar {
                m.groups = clean_groups(&g);
            }
            tr!("medya güncellendi: {dosya}", dosya = m.title)
        }
        Islem::MedyaSira { sira } => {
            s.data.media.sort_by_key(|m| sira.iter().position(|id| *id == m.id).unwrap_or(usize::MAX));
            tr!("medya sırası değişti").into()
        }
        Islem::AnahtarEkle { no, ogretmen, anahtar, yonetici } => {
            // Telefondan yalnızca öğretmen anahtarı eklenebilir; yönetici anahtarını panel oluşturur.
            if yonetici {
                return Err(tr!("yönetici anahtarı telefondan eklenemez (yalnızca yönetim panelinden)").into());
            }
            let secret = totp::normalize_secret(&anahtar);
            if secret.len() != 16 || s.data.keys.iter().any(|k| k.id == no) {
                return Err(tr!("anahtar geçersiz ya da zaten var").into());
            }
            s.data.keys.push(KeyEntry {
                id: no,
                teacher: ogretmen.trim().into(),
                kind: KeyKind::Mobile { secret: totp::format_secret(&secret) },
                created: Local::now().naive_local(),
                admin: false,
            });
            tr!("öğretmen anahtarı eklendi: {ogretmen}", ogretmen = ogretmen.trim())
        }
        Islem::AnahtarSil { no } => {
            if no == sender {
                return Err(tr!("kendi anahtarını silemez").into());
            }
            // Telefondan yalnızca öğretmen anahtarları silinebilir.
            if s.data.keys.iter().any(|k| k.id == no && k.admin) {
                return Err(tr!("yönetici anahtarı telefondan silinemez (yalnızca yönetim panelinden)").into());
            }
            s.data.keys.retain(|k| k.id != no);
            tr!("anahtar silindi").into()
        }
        Islem::SinavEkle { mut sinav } => {
            sinav.normalize();
            sinav.check()?;
            let t = sinav.title.clone();
            match s.data.exams.iter_mut().find(|e| e.id == sinav.id) {
                Some(e) => *e = sinav,
                None => s.data.exams.push(sinav),
            }
            tr!("sınav güncellendi: {sinav}", sinav = t)
        }
        Islem::SinavSil { no } => {
            s.data.exams.retain(|e| e.id != no);
            tr!("sınav silindi").into()
        }
        Islem::MedyaEkle { .. } | Islem::MedyaSil { .. } | Islem::DosyaGonder { .. } => unreachable!(),
    };
    s.save();
    Ok(what)
}

/// Telefondan sınıflara gönderilen dosya.
struct SentFile<'a> {
    ad: &'a str,
    boyut: u64,
    gruplar: &'a [String],
    yukleme: &'a str,
    parca: u32,
    ozet: &'a str,
    tahta: Option<&'a str>,
}

/// Drive'da dosyanın konacağı klasörler: tüm sınıflara gidiyorsa "Tüm Sınıflar", değilse her
/// sınıfın kendi klasörü. Klasörü olmayan sınıflar ikinci listede döner.
fn file_folders<'a>(folders: &'a [crate::drive::DriveFolder], gruplar: &[String]) -> (Vec<&'a crate::drive::DriveFolder>, Vec<String>) {
    if gruplar.is_empty() {
        return (folders.iter().filter(|f| f.groups.is_empty()).take(1).collect(), Vec::new());
    }
    let mut found: Vec<&crate::drive::DriveFolder> = Vec::new();
    let mut missing = Vec::new();
    for g in gruplar.iter().filter(|g| target_computer(g).is_none()) {
        let f = folders.iter().find(|f| f.groups.iter().any(|x| x.trim().eq_ignore_ascii_case(g.trim())));
        match f {
            Some(f) if !found.iter().any(|x| x.id == f.id) => found.push(f),
            Some(_) => {}
            None => missing.push(g.clone()),
        }
    }
    (found, missing)
}

/// Telefonun gönderdiği dosya: öğrenci bilgisayarları buluttan zaten indirir; panel dosyayı
/// sınıfların Google Drive klasörlerine de koyar (sonradan açılan bilgisayarlar ve öğretmenler için).
fn send_file(sh: &SharedRef, db: &Rtdb, sid: &str, f: &SentFile<'_>) -> Result<String, String> {
    Islem::check_file(f.ad, f.boyut, f.yukleme, f.parca)?;
    let name = Islem::file_name(f.ad);
    let target = if f.gruplar.is_empty() { tr!("tüm sınıflar").to_string() } else { crate::widgets::groups_text(f.gruplar) };
    let sent = match f.tahta.filter(|t| !t.is_empty()) {
        Some(t) => tr!("dosya gönderildi ({tahta} tahtasından)", tahta = t),
        None => tr!("dosya gönderildi").to_string(),
    };
    let cfg = lock(sh).data.drive.clone();
    if !(cfg.enabled && cfg.connected()) {
        return Ok(tr!(
            "{gonderildi}: {dosya} → {hedef} (Google Drive bağlı değil; bilgisayarlar buluttan indirir)",
            gonderildi = sent,
            dosya = name,
            hedef = target
        ));
    }
    if !f.gruplar.is_empty() && f.gruplar.iter().all(|g| target_computer(g).is_some()) {
        return Ok(tr!("{gonderildi}: {dosya} → {hedef} (yalnızca bu bilgisayarlar; buluttan indirir)", gonderildi = sent, dosya = name, hedef = target));
    }
    let (folders, missing) = file_folders(&cfg.folders, f.gruplar);
    if folders.is_empty() {
        return Ok(tr!(
            "{gonderildi}: {dosya} → {hedef} (Drive'da bu sınıfların klasörü yok)",
            gonderildi = sent,
            dosya = name,
            hedef = target
        ));
    }
    let keys: Vec<[u8; 32]> = {
        let s = lock(sh);
        std::iter::once(&s.data.bulut.teacher_key).chain(&s.data.bulut.old_teacher_keys).filter_map(|k| decode_key(k)).collect()
    };
    let data = download_parts(db, sid, &keys, f.boyut, f.yukleme, f.parca, f.ozet)?;
    let mut api = crate::drive::DriveApi::new(&cfg);
    let mut put = Vec::new();
    for folder in folders {
        api.put_file(&folder.id, &name, &data).map_err(|e| tr!("{klasor} klasörüne konamadı: {hata}", klasor = folder.name, hata = e))?;
        put.push(folder.name.clone());
    }
    lock(sh).drive_status.sync_now = true;
    let mut msg = tr!("{gonderildi}: {dosya} → Drive: {klasorler}", gonderildi = sent, dosya = name, klasorler = put.join(", "));
    if !missing.is_empty() {
        msg.push(' ');
        msg.push_str(&tr!("(Drive klasörü olmayan sınıflar: {siniflar})", siniflar = missing.join(", ")));
    }
    Ok(msg)
}

/// Telefonun parça parça yüklediği resim / videoyu indirir, doğrular ve kilit ekranı medyasına ekler.
fn add_media(sh: &SharedRef, db: &Rtdb, sid: &str, medya: &MediaItem, upload: &str, parts: u32, digest: &str) -> Result<String, String> {
    let item = Islem::media_item(medya);
    if lock(sh).data.media.iter().any(|m| m.id == item.id) {
        return Ok(tr!("medya zaten var: {dosya}", dosya = item.title));
    }
    let keys: Vec<[u8; 32]> = {
        let s = lock(sh);
        std::iter::once(&s.data.bulut.teacher_key).chain(&s.data.bulut.old_teacher_keys).filter_map(|k| decode_key(k)).collect()
    };
    let data = download_upload(db, sid, &keys, &item, upload, parts, digest)?;
    let dir = kilitx_common::util::media_source_dir();
    let tmp = dir.join(format!("{}.yaziliyor", item.file));
    std::fs::write(&tmp, &data).and_then(|_| std::fs::rename(&tmp, dir.join(&item.file))).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        tr!("kaydedilemedi: {hata}", hata = e)
    })?;
    let title = item.title.clone();
    let mut s = lock(sh);
    s.data.media.retain(|m| m.id != item.id);
    s.data.media.push(item);
    s.save();
    Ok(tr!("kilit ekranı medyası eklendi: {dosya}", dosya = title))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::drive::DriveFolder;

    fn folder(id: &str, groups: &[&str]) -> DriveFolder {
        DriveFolder { id: id.into(), name: id.into(), groups: groups.iter().map(|g| g.to_string()).collect(), files: Vec::new() }
    }

    /// Gerçek veritabanına bağlanır: `cargo test -p kilitx-yonetim -- --ignored live_database`
    #[test]
    #[ignore]
    fn live_database() {
        test_db("").unwrap();
        // Silme: yalnızca deneme okulunun kayıtları.
        let db = Rtdb::new(&new_school_id(), "");
        let rec = Kayit::seal("1", &random_key(), "x", &json!({}));
        for p in ["anahtarlar/1", "olay/islemler/100", "olay/islemler/200", "olay/komutlar/1", "parcalar/1/0", "durum/yonetici"] {
            db.put(p, &rec).unwrap();
        }
        wipe_place(&db, Some("150")).unwrap();
        thread::sleep(Duration::from_secs(5));
        assert_eq!(db.keys("olay/islemler").unwrap(), ["200"]);
        wipe_place(&db, None).unwrap();
        for p in ["anahtarlar", "durum", "olay", "parcalar"] {
            thread::sleep(Duration::from_secs(2));
            assert!(db.keys(p).unwrap().is_empty(), "{p}");
        }
        assert!(test_db("kilitx-olmayan-veritabani-0.firebaseio.com").is_err());
    }

    #[test]
    fn moving_and_renewing() {
        let mut c = BulutConfig { enabled: true, ..Default::default() };
        c.ensure_ids();
        let first = c.place();
        // Veritabanı bağlanmadan köprü çalışmaz: bilgisayarlara ve QR kodlara bulut bilgisi gitmez.
        assert!(!c.active() && c.for_bundle().is_none() && c.cloud_ref(1, false).is_none() && c.connection_uri().is_none());
        c.move_to("okulum.firebaseio.com".into());
        // 1.21'de ortak veritabanına yazılanlar silinir.
        assert_eq!(c.to_wipe, [first.clone()]);
        assert_eq!(c.for_bundle().unwrap().db, "okulum.firebaseio.com");
        // Geri dönülünce artık kullanılan yer silinmez.
        c.move_to("baska.firebaseio.com".into());
        c.move_to("okulum.firebaseio.com".into());
        assert_eq!(c.to_wipe, [first.clone(), CloudPlace { db: "baska.firebaseio.com".into(), sid: first.sid.clone() }]);
        let key = c.teacher_key.clone();
        c.renew_school();
        assert!(c.school_id != first.sid && c.teacher_key != key && c.to_wipe.contains(&first));
        assert_eq!((c.log_days(), c.file_days()), (30, 7));
        // Eski ortak veritabanının sahibi adresi elle yazarsa aynı yerdeki veriler silinmez.
        let mut c = BulutConfig { enabled: true, ..Default::default() };
        c.ensure_ids();
        c.wipe_current();
        c.move_to(clean_db_host(LEGACY_DATABASE_URL).unwrap());
        assert!(c.active() && c.to_wipe.is_empty());
    }

    #[test]
    fn file_goes_to_class_folders() {
        let folders = [folder("tum", &[]), folder("10a", &["10-A"]), folder("11b", &["11-B"])];
        let (f, missing) = file_folders(&folders, &[]);
        assert_eq!(f.iter().map(|f| f.id.as_str()).collect::<Vec<_>>(), ["tum"]);
        assert!(missing.is_empty());
        let (f, missing) = file_folders(&folders, &["10-a".into(), "11-B".into(), "12-C".into()]);
        assert_eq!(f.iter().map(|f| f.id.as_str()).collect::<Vec<_>>(), ["10a", "11b"]);
        assert_eq!(missing, ["12-C"]);
    }
}
