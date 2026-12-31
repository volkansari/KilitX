//! Mobil bulut (bkz. [`kilitx_common::bulut`]): telefonların komut ve değişikliklerini yönetim paneli
//! kapalıyken de doğrudan uygular ve bu bilgisayarın durumunu telefonlara bildirir.
//!
//! - `olay` düğümü canlı dinlenir (SSE). Kayıtları KilitX servisi mobil anahtarlarla doğrular.
//! - Panelin imzaladığı geçerli anahtar listesi (`olay/gecerli`) servise iletilir: panelde silinen
//!   anahtarın komutları ve kodları, bilgisayar panele bağlı olmasa da hemen reddedilir.
//! - Anlık komutlar (kilitle, kilidi aç, mesaj, zil, güç, uyandır, müzik / video oynat) son birkaç dakikadansa uygulanır.
//! - Yöneticinin kalıcı değişiklikleri (duyuru, medya, ayarlar…) paketin üzerine işlenir; panel
//!   açılıp bunları kendi verisine aldığında (`bulut.son`) yeni paketle zaten gelirler.
//! - Telefondan gönderilen dosyalar (öğretmen de gönderebilir) bu bilgisayarın sınıfını
//!   hedefliyorsa buluttan indirilip sınıfın Drive klasörüne (`~/KilitX/Drive/<sınıf>`) konur. Panel
//!   açılınca dosyayı Google Drive'a da koyar; eşitleme aynı yere aynı dosyayı yazar.
//! - Durum (`bilgisayarlar/{kimlik}`) değişince ve 5 dakikada bir okulun ortak anahtarıyla yazılır.

use std::collections::HashSet;
use std::fs;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::thread;
use std::time::{Duration, Instant};

use kilitx_common::bulut::{
    aad, apply_event, buyuk_mesaj_suresi, decode_key, download_parts, download_upload, id_time_ms, BilgisayarDurumu, ImzaliListe, Islem, IslemKaydi,
    Istek, Kayit, Komut, Rtdb, COMMAND_WINDOW_SECS,
};
use kilitx_common::models::{BundleCloud, MediaItem, DRIVE_ALL_FOLDER};
use kilitx_common::muzik::{gecerli_yanit, MuzikIslemi};
use kilitx_common::totp::unix_now;
use kilitx_common::tr;
use kilitx_common::VERSION;
use serde_json::Value;

use super::{lock, show_message, wake, AgentRef};
use crate::servis::{self, SvcReq, SvcResp};

/// Durum en geç bu aralıkla yenilenir (telefon 7 dakikadır yazılmamışsa kapalı sayar).
const STATUS_EVERY: Duration = Duration::from_secs(5 * 60);

pub fn start(me: &AgentRef) {
    let m = me.clone();
    thread::spawn(move || listen_loop(m));
    let m = me.clone();
    thread::spawn(move || status_loop(m));
}

fn cloud(me: &AgentRef) -> Option<BundleCloud> {
    lock(me).cfg.bundle.as_ref().and_then(|b| b.bulut.clone()).filter(|c| !c.sid.is_empty())
}

fn listen_loop(me: AgentRef) {
    let mut seen: HashSet<String> = HashSet::new();
    let mut keylist: Option<Value> = None;
    let mut last = (String::new(), String::new());
    loop {
        let Some(c) = cloud(&me) else {
            thread::sleep(Duration::from_secs(15));
            continue;
        };
        let (sid, host) = (c.sid, c.db);
        if last != (sid.clone(), host.clone()) {
            // Başka okul ya da veritabanı / köprü yeniden açıldı: eski kayıtlar geçersiz.
            seen.clear();
            keylist = None;
            lock(&me).cloud_ops.clear();
            last = (sid.clone(), host.clone());
        }
        let db = Rtdb::new(&sid, &host);
        let mut tree = Value::Null;
        let res = db.stream("olay", |event, path, data| {
            if cloud(&me).is_none_or(|c| c.sid != sid || c.db != host) {
                return false;
            }
            if event == "keep-alive" {
                return true;
            }
            apply_event(&mut tree, event, path, data);
            forward_keylist(&sid, &tree, &mut keylist);
            process(&me, &sid, &tree, &mut seen);
            true
        });
        if let Err(e) = res {
            eprintln!("[kilitx-istemci] Mobil bulut bağlantısı: {e}");
            thread::sleep(Duration::from_secs(20));
        }
    }
}

/// Panelin imzalı geçerli anahtar listesi değiştiyse servise iletir (servis imzayı doğrular).
/// Komutlardan önce çalışır: silinen anahtarın aynı anda gelen komutu da reddedilir.
fn forward_keylist(sid: &str, tree: &Value, last: &mut Option<Value>) {
    let Some(v) = tree.get("gecerli") else { return };
    if last.as_ref() == Some(v) {
        return;
    }
    let Ok(list) = serde_json::from_value::<ImzaliListe>(v.clone()) else {
        *last = Some(v.clone());
        return;
    };
    match servis::call(&SvcReq::CloudKeys { sid: sid.into(), list }) {
        Ok(SvcResp::Ok) => *last = Some(v.clone()),
        Ok(SvcResp::Error(e)) => {
            eprintln!("[kilitx-istemci] Buluttaki anahtar listesi reddedildi: {e}");
            *last = Some(v.clone());
        }
        // Servise ulaşılamadı: sonraki olayda yeniden denenir.
        _ => {}
    }
}

enum Opened {
    Ok { teacher: String, admin: bool, plain: Vec<u8> },
    Rejected(String),
    /// Servise ulaşılamadı: sonra yeniden denenir.
    NoService,
}

fn open(sid: &str, kind: &str, id: &str, v: &Value) -> Opened {
    let Ok(rec) = serde_json::from_value::<Kayit>(v.clone()) else { return Opened::Rejected(tr!("bozuk kayıt").into()) };
    let req = SvcReq::CloudOpen { sid: sid.into(), kind: kind.into(), id: id.into(), rec };
    match servis::call(&req) {
        Ok(SvcResp::CloudOpened { teacher, admin, plain, .. }) => Opened::Ok { teacher, admin, plain },
        Ok(SvcResp::Error(e)) => Opened::Rejected(e),
        Ok(_) | Err(_) => Opened::NoService,
    }
}

/// Akıştaki yeni komut ve işlemleri doğrulayıp uygular.
fn process(me: &AgentRef, sid: &str, tree: &Value, seen: &mut HashSet<String>) {
    let now = unix_now();
    let empty = serde_json::Map::new();
    let cmds = tree.get("komutlar").and_then(Value::as_object).unwrap_or(&empty);
    let ops = tree.get("islemler").and_then(Value::as_object).unwrap_or(&empty);

    let mut ids: Vec<&String> = cmds.keys().filter(|id| !seen.contains(*id)).collect();
    ids.sort();
    for id in ids {
        let fresh = id_time_ms(id).is_some_and(|t| (now * 1000 - t).abs() <= COMMAND_WINDOW_SECS * 1000);
        if !fresh {
            seen.insert(id.clone());
            continue;
        }
        match open(sid, "komut", id, &cmds[id]) {
            Opened::Ok { teacher, admin, plain } => {
                seen.insert(id.clone());
                match serde_json::from_slice::<Istek>(&plain) {
                    // Otomatik giriş: servis kaydı kendisi doğrulayıp uygular (şifre ajandan geçmesin diye
                    // ajan yalnızca iletir; yönetici olmayan anahtar `run_command`da reddedilir).
                    Ok(Istek { t, komut: k @ Komut::OtomatikGiris { .. } }) if admin && (now - t).abs() <= COMMAND_WINDOW_SECS => {
                        let my_id = lock(me).cfg.id.clone();
                        if k.targets("", &my_id) {
                            if let Ok(rec) = serde_json::from_value::<Kayit>(cmds[id].clone()) {
                                let (me, req) = (me.clone(), SvcReq::OtomatikGirisBulut { sid: sid.into(), id: id.clone(), rec });
                                lock(&me).log(tr!("🔑 {ogretmen} (telefon) otomatik girişi değiştiriyor", ogretmen = teacher));
                                thread::spawn(move || super::otomatik_giris_sonuc(&me, servis::call(&req)));
                            }
                        }
                    }
                    // Uygulama kaldırma: aynı yoldan servise gider (servis yetkiyi ve hedefi yeniden denetler).
                    Ok(Istek { t, komut: k @ Komut::UygulamaKaldir { .. } }) if admin && (now - t).abs() <= COMMAND_WINDOW_SECS => {
                        let my_id = lock(me).cfg.id.clone();
                        if k.targets("", &my_id) {
                            if let Ok(rec) = serde_json::from_value::<Kayit>(cmds[id].clone()) {
                                lock(me).log(tr!("🧹 {ogretmen} (telefon) uygulama kaldırıyor", ogretmen = teacher));
                                super::uygulama_kaldir(me, SvcReq::UygulamaKaldirBulut { sid: sid.into(), id: id.clone(), rec }, false);
                            }
                        }
                    }
                    Ok(istek) if (now - istek.t).abs() <= COMMAND_WINDOW_SECS => run_command(me, &teacher, admin, istek.komut),
                    Ok(_) => {}
                    Err(e) => eprintln!("[kilitx-istemci] Telefon komutu anlaşılamadı ({teacher}): {e}"),
                }
            }
            Opened::Rejected(e) => {
                seen.insert(id.clone());
                lock(me).log(tr!("📱 Telefon komutu reddedildi: {hata}", hata = e));
            }
            Opened::NoService => {}
        }
    }

    let son = cloud(me).map(|c| c.son).unwrap_or_default();
    let mut ids: Vec<&String> = ops.keys().filter(|id| !seen.contains(*id)).collect();
    ids.sort();
    let mut added = Vec::new();
    let mut files = Vec::new();
    for id in ids {
        // Panel uyguladıysa (`son`) değişiklik zaten pakettedir. Dosyalar yine de bakılır: bilgisayar
        // gönderildiğinde kapalıydıysa parçalar buluttayken (7 gün) indirir.
        let applied = id.as_str() <= son.as_str();
        let too_old = id_time_ms(id).is_none_or(|t| now * 1000 - t > FILE_KEEP_SECS * 1000);
        if applied && (too_old || lock(me).cfg.cloud_files.contains(id)) {
            seen.insert(id.clone());
            continue;
        }
        match open(sid, "islem", id, &ops[id]) {
            Opened::Ok { teacher, admin, plain } => {
                seen.insert(id.clone());
                let k = match serde_json::from_slice::<IslemKaydi>(&plain) {
                    Ok(k) => k,
                    Err(e) => {
                        eprintln!("[kilitx-istemci] Telefon değişikliği anlaşılamadı ({teacher}): {e}");
                        continue;
                    }
                };
                if !admin && !k.islem.teacher_allowed() {
                    if !applied {
                        lock(me).log(tr!(
                            "📱 {ogretmen}: yönetici olmayan anahtarın değişikliği reddedildi (öğretmen yalnızca tek bir sınıfa dosya gönderir)",
                            ogretmen = teacher
                        ));
                    }
                    continue;
                }
                if let Islem::DosyaGonder { .. } = k.islem {
                    files.push(FileJob { id: id.clone(), teacher, islem: k.islem });
                } else if !applied {
                    added.push((id.clone(), teacher, k.islem));
                }
            }
            Opened::Rejected(e) => {
                seen.insert(id.clone());
                eprintln!("[kilitx-istemci] Telefon değişikliği reddedildi: {e}");
            }
            Opened::NoService => {}
        }
    }
    // Silinen kayıtlar unutulur (bellek büyümesin).
    seen.retain(|id| cmds.contains_key(id) || ops.contains_key(id));

    if !added.is_empty() {
        let mut a = lock(me);
        for (id, teacher, islem) in added {
            a.log(tr!("📱 {ogretmen} (telefon): {islem}", ogretmen = teacher, islem = describe(&islem)));
            a.cloud_ops.insert(id, islem);
        }
        if let Some(b) = a.cfg.bundle.clone() {
            a.apply_bundle(b);
        }
        drop(a);
        start_media(me);
    }
    if !files.is_empty() {
        start_files(me, files);
    }
}

fn describe(islem: &Islem) -> String {
    match islem {
        Islem::Okul { .. } => tr!("okul bilgileri güncellendi").into(),
        Islem::DersSaatleri { .. } => tr!("ders saatleri güncellendi").into(),
        Islem::Ayarlar { .. } => tr!("ayarlar güncellendi").into(),
        Islem::Gruplar { .. } => tr!("gruplar güncellendi").into(),
        Islem::DuyuruEkle { duyuru } => tr!("duyuru: {baslik}", baslik = duyuru.title),
        Islem::DuyuruSil { .. } => tr!("duyuru silindi").into(),
        Islem::BildirimEkle { bildirim } => tr!("bildirim: {baslik}", baslik = bildirim.title),
        Islem::BildirimSil { .. } => tr!("bildirim silindi").into(),
        Islem::MedyaEkle { medya, .. } => tr!("kilit ekranı medyası: {baslik}", baslik = medya.title),
        Islem::MedyaDuzenle { .. } | Islem::MedyaSira { .. } => tr!("kilit ekranı medyası düzenlendi").into(),
        Islem::MedyaSil { .. } => tr!("kilit ekranı medyası silindi").into(),
        Islem::AnahtarEkle { .. } | Islem::AnahtarSil { .. } => tr!("anahtar değişikliği (panel açılınca uygulanır)").into(),
        Islem::DosyaGonder { ad, .. } => tr!("dosya: {ad}", ad = ad),
        Islem::SinavEkle { sinav } => tr!("sınav: {sinav}", sinav = sinav.title),
        Islem::SinavSil { .. } => tr!("sınav silindi").into(),
    }
}

fn run_command(me: &AgentRef, teacher: &str, admin: bool, komut: Komut) {
    let mut a = lock(me);
    if !admin && !komut.teacher_allowed() {
        a.log(tr!(
            "📱 {ogretmen}: öğretmen anahtarı bu komutu gönderemez (öğretmen yalnızca tek bir sınıfı ya da seçtiği bilgisayarları kilitler / açar, orada müzik / video oynatır)",
            ogretmen = teacher
        ));
        return;
    }
    if !komut.targets(&a.cfg.group, &a.cfg.id) {
        return;
    }
    let who = tr!("{ogretmen} (telefon)", ogretmen = teacher);
    match komut {
        Komut::Kilitle { .. } => {
            if !a.locked {
                if a.can_unlock_later() {
                    a.set_locked(me, true, None);
                    a.log(tr!("🔒 {kim} kilitledi", kim = who));
                } else {
                    a.log(tr!("{kim} kilitlemek istedi, ancak kilit açma anahtarı olmadığı için kilitlenmedi", kim = who));
                }
            }
        }
        Komut::KilidiAc { .. } => {
            if a.locked {
                a.set_locked(me, false, Some(who.clone()));
                a.log(tr!("🔓 Kilit açıldı: {kim}", kim = who));
            }
        }
        Komut::Mesaj { baslik, metin, buyuk, sure, .. } => {
            a.log(tr!("💬 {kim} mesaj gönderdi", kim = who));
            show_message(me, a, baslik, metin, buyuk.then(|| buyuk_mesaj_suresi(sure)));
        }
        Komut::Zil { .. } => {
            a.log(tr!("🔔 Zil çalındı ({kim})", kim = who));
            a.ring(kilitx_common::zil::EL, kilitx_common::zil::Zil::DersBitis, None);
        }
        Komut::Anons { metin, .. } => {
            a.log(tr!("📢 Sesli anons yapıldı ({kim})", kim = who));
            drop(a);
            crate::anons::oku(&metin);
        }
        Komut::Guc { islem, .. } => {
            a.log(tr!("{komut} komutu alındı ({kim})", komut = islem.label(), kim = who));
            crate::platform::power(islem);
        }
        Komut::Uyandir { macs } => wake(&a, &macs),
        Komut::Oynat { oge, ayar, bulut, .. } => {
            a.log(tr!("▶ {kim} oynatmak istedi: {dosya}", kim = who, dosya = oge.ad));
            drop(a);
            super::oynat::start(me, 0, oge, ayar, bulut, false);
        }
        Komut::Oynatici { islem, .. } => a.play_command(me, islem),
        Komut::Muzik { yanit, islem, .. } => {
            match &islem {
                MuzikIslemi::Cal { dosya, .. } => a.log(tr!("🎵 {kim} müzik çalıyor: {dosya}", kim = who, dosya = dosya)),
                MuzikIslemi::Durdur => a.log(tr!("🎵 {kim} müziği durdurdu", kim = who)),
                MuzikIslemi::KlasorSec { yol } => a.log(tr!("🎵 {kim} müzik klasörünü seçti: {klasor}", kim = who, klasor = yol)),
                _ => {}
            }
            drop(a);
            muzik(me, yanit, islem);
        }
        // Servise iletilir (bkz. `process`).
        Komut::OtomatikGiris { .. } | Komut::UygulamaKaldir { .. } => {}
    }
}

/// Müzik işlemini arka planda uygular ve yanıtını buluta yazar.
fn muzik(me: &AgentRef, yanit: String, islem: MuzikIslemi) {
    let Some(c) = cloud(me) else { return };
    let Some(kt) = decode_key(&c.kt).filter(|_| gecerli_yanit(&yanit)) else { return };
    thread::spawn(move || {
        let y = crate::muzik::calistir(islem);
        let kayit = Kayit::seal("", &kt, &aad("muzik", &c.sid, &yanit), &y);
        if let Err(e) = Rtdb::new(&c.sid, &c.db).put(&format!("parcalar/{yanit}/0"), &kayit) {
            eprintln!("[kilitx-istemci] Müzik yanıtı yazılamadı: {e}");
        }
    });
}

// ---------------------------------------------------------------- Medya

static MEDIA_RUNNING: AtomicBool = AtomicBool::new(false);
static MEDIA_AGAIN: AtomicBool = AtomicBool::new(false);

/// Telefonun yüklediği, henüz önbellekte olmayan kilit ekranı medyasını buluttan indirir.
pub fn start_media(me: &AgentRef) {
    if MEDIA_RUNNING.swap(true, Ordering::SeqCst) {
        MEDIA_AGAIN.store(true, Ordering::SeqCst);
        return;
    }
    let me = me.clone();
    thread::spawn(move || {
        loop {
            MEDIA_AGAIN.store(false, Ordering::SeqCst);
            for (item, upload, parts, digest, c, kt) in media_jobs(&me) {
                let dir = kilitx_common::util::media_cache_dir();
                let db = Rtdb::new(&c.sid, &c.db);
                let res = download_upload(&db, &c.sid, &[kt], &item, &upload, parts, &digest).and_then(|data| {
                    let path = crate::media_sync::local_path(&dir, &item);
                    let tmp = path.with_extension("bulut-part");
                    fs::write(&tmp, &data).and_then(|_| fs::rename(&tmp, &path)).map_err(|e| {
                        let _ = fs::remove_file(&tmp);
                        e.to_string()
                    })
                });
                let mut a = lock(&me);
                match res {
                    Ok(()) => {
                        a.log(tr!("🖼 Kilit ekranı medyası buluttan indirildi: {baslik}", baslik = item.title));
                        a.push_lock_state();
                    }
                    Err(e) => a.log(tr!("🖼 Buluttan medya indirilemedi ({baslik}): {hata}", baslik = item.title, hata = e)),
                }
            }
            if !MEDIA_AGAIN.load(Ordering::SeqCst) {
                break;
            }
        }
        MEDIA_RUNNING.store(false, Ordering::SeqCst);
    });
}

type MediaJob = (MediaItem, String, u32, String, BundleCloud, [u8; 32]);

fn media_jobs(me: &AgentRef) -> Vec<MediaJob> {
    let a = lock(me);
    let Some(b) = a.cfg.bundle.as_ref() else { return Vec::new() };
    let Some(c) = b.bulut.as_ref() else { return Vec::new() };
    let Some(kt) = decode_key(&c.kt) else { return Vec::new() };
    if !b.settings.show_media {
        return Vec::new();
    }
    let dir = kilitx_common::util::media_cache_dir();
    a.cloud_ops
        .values()
        .filter_map(|op| match op {
            Islem::MedyaEkle { medya, yukleme, parca, ozet } => {
                let item = b.media.iter().find(|m| m.id == medya.id)?;
                (!crate::media_sync::is_ready(&dir, item))
                    .then(|| (item.clone(), yukleme.clone(), *parca, ozet.clone(), c.clone(), kt))
            }
            _ => None,
        })
        .collect()
}

// ---------------------------------------------------------------- Dosyalar

/// Telefonun yüklediği dosya parçaları bulutta en az bu kadar kalır (panel 7 günde siler).
const FILE_KEEP_SECS: i64 = 7 * 86400;
/// Hatırlanan indirilmiş dosya kayıtları (en yeniler)
const FILE_IDS_KEEP: usize = 500;

struct FileJob {
    id: String,
    teacher: String,
    islem: Islem,
}

static FILE_QUEUE: Mutex<Vec<FileJob>> = Mutex::new(Vec::new());
static FILES_RUNNING: AtomicBool = AtomicBool::new(false);

/// Telefondan gönderilen dosyaları sırayla indirir (bu bilgisayarın sınıfına gidenler).
fn start_files(me: &AgentRef, jobs: Vec<FileJob>) {
    FILE_QUEUE.lock().unwrap_or_else(|e| e.into_inner()).extend(jobs);
    if FILES_RUNNING.swap(true, Ordering::SeqCst) {
        return;
    }
    let me = me.clone();
    thread::spawn(move || {
        loop {
            let job = { let mut q = FILE_QUEUE.lock().unwrap_or_else(|e| e.into_inner()); (!q.is_empty()).then(|| q.remove(0)) };
            let Some(job) = job else { break };
            receive_file(&me, job);
        }
        FILES_RUNNING.store(false, Ordering::SeqCst);
        // Bu arada kuyruğa eklenen olduysa
        if !FILE_QUEUE.lock().unwrap_or_else(|e| e.into_inner()).is_empty() {
            start_files(&me, Vec::new());
        }
    });
}

/// Dosyanın yazılacağı klasör: tüm sınıflara gidiyorsa "Tüm Sınıflar", değilse bu bilgisayarın
/// sınıfı (panelin Drive'da açtığı klasörlerle aynı adlar; Drive eşitlemesi aynı dosyayı aynı yere yazar).
fn file_dir(gruplar: &[String], group: &str) -> std::path::PathBuf {
    let folder = if gruplar.is_empty() || group.trim().is_empty() { DRIVE_ALL_FOLDER } else { group.trim() };
    kilitx_common::util::drive_dir().join(kilitx_common::transfer::sanitize_file_name(folder))
}

fn receive_file(me: &AgentRef, job: FileJob) {
    let Islem::DosyaGonder { ad, boyut, gruplar, yukleme, parca, ozet, tahta } = job.islem else { return };
    let (group, id, sid, host, kt) = {
        let a = lock(me);
        if a.cfg.cloud_files.contains(&job.id) {
            return;
        }
        let Some(c) = a.cfg.bundle.as_ref().and_then(|b| b.bulut.clone()) else { return };
        let Some(kt) = decode_key(&c.kt) else { return };
        (a.cfg.group.clone(), a.cfg.id.clone(), c.sid, c.db, kt)
    };
    let done = |a: &mut super::Agent| {
        a.cfg.cloud_files.push(job.id.clone());
        let n = a.cfg.cloud_files.len();
        if n > FILE_IDS_KEEP {
            a.cfg.cloud_files.drain(..n - FILE_IDS_KEEP);
        }
        a.cfg.save();
    };
    if !kilitx_common::models::targets(&gruplar, &group, &id) {
        done(&mut lock(me));
        return;
    }
    let name = Islem::file_name(&ad);
    let dir = file_dir(&gruplar, &group);
    let res = Islem::check_file(&ad, boyut, &yukleme, parca)
        .and_then(|_| download_parts(&Rtdb::new(&sid, &host), &sid, &[kt], boyut, &yukleme, parca, &ozet))
        .and_then(|data| {
            fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
            let path = dir.join(&name);
            let tmp = dir.join(format!(".{name}.indiriliyor"));
            fs::write(&tmp, &data).and_then(|_| fs::rename(&tmp, &path)).map_err(|e| {
                let _ = fs::remove_file(&tmp);
                e.to_string()
            })?;
            Ok(path)
        });
    let mut a = lock(me);
    match res {
        Ok(path) => {
            done(&mut a);
            let from = match &tahta {
                Some(t) if !t.is_empty() => tr!("{ogretmen} ({tahta} tahtasından)", ogretmen = job.teacher, tahta = t),
                _ => job.teacher.clone(),
            };
            a.log(tr!("📱 {kim} dosya gönderdi: {dosya}", kim = from, dosya = name));
            let body = tr!(
                "{kim} bu bilgisayara dosya gönderdi:\n\n• {dosya}\n\nKlasör: {klasor}",
                kim = from,
                dosya = name,
                klasor = path.parent().unwrap_or(&dir).display()
            );
            show_message(me, a, tr!("Öğretmenden yeni dosya").into(), body, None);
        }
        // Parçalar silinmişse (7 günden eski) dosya Drive eşitlemesiyle gelir; yeniden denenmez.
        Err(e) if e.contains("bulunamadı") => {
            done(&mut a);
            a.log(tr!("📱 {dosya}: buluttaki dosya artık yok ({hata})", dosya = name, hata = e));
        }
        // Ağ hatası vb.: kayıt işaretlenmez, sonraki açılışta yeniden denenir.
        Err(e) => a.log(tr!("📱 Telefondan gelen dosya indirilemedi ({dosya}): {hata}", dosya = name, hata = e)),
    }
}

// ---------------------------------------------------------------- Durum

fn status_loop(me: AgentRef) {
    // (okul, ortak anahtar, durum, zaman)
    let mut last: Option<(String, String, BilgisayarDurumu, Instant)> = None;
    loop {
        // Müzik değişince beklenmez: uygulama durumu buradan izler.
        for _ in 0..5 {
            thread::sleep(Duration::from_secs(1));
            if crate::muzik::degisti() {
                break;
            }
        }
        let Some(c) = cloud(&me) else {
            last = None;
            continue;
        };
        let Some(kt) = decode_key(&c.kt) else { continue };
        let anons = Some(crate::anons::turkce_var());
        let (cid, durum) = {
            let a = lock(&me);
            let durum = BilgisayarDurumu {
                ad: a.hostname.clone(),
                grup: a.cfg.group.clone(),
                kilitli: a.locked,
                acan: if a.locked { None } else { a.unlocked_by.clone() },
                surum: VERSION.into(),
                nics: a.nics.clone(),
                otomatik_giris: a.svc_otomatik(),
                uygulamalar: a.svc_uygulamalar().map(|l| kilitx_common::uygulama::bulut_listesi(l)),
                muzik: Some(crate::muzik::durum()),
                anons,
                t: 0,
            };
            (a.cfg.id.clone(), durum)
        };
        let due = last.as_ref().is_none_or(|(sid, k, d, at)| *sid != c.sid || *k != c.kt || *d != durum || at.elapsed() >= STATUS_EVERY);
        if !due {
            continue;
        }
        let rec = BilgisayarDurumu { t: unix_now(), ..durum.clone() };
        let kayit = Kayit::seal("", &kt, &aad("bilgisayar", &c.sid, &cid), &rec);
        match Rtdb::new(&c.sid, &c.db).put(&format!("bilgisayarlar/{cid}"), &kayit) {
            Ok(()) => last = Some((c.sid, c.kt, durum, Instant::now())),
            Err(e) => {
                eprintln!("[kilitx-istemci] Mobil bulut durumu yazılamadı: {e}");
                thread::sleep(Duration::from_secs(30));
            }
        }
    }
}
