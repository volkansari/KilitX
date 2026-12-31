use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, MutexGuard};

use chrono::Local;
use kilitx_common::crypto::random_token;
use kilitx_common::models::*;
use kilitx_common::protocol::{ClientInfo, MobileSecret, ToClient, PROTOCOL_V2};
use kilitx_common::util::{data_dir, load_json, save_json};
use kilitx_common::tr;
use serde::{Deserialize, Serialize};

/// Diskte saklanan yönetim verisi.
#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
pub struct ServerData {
    pub school: SchoolInfo,
    pub lessons: Vec<Lesson>,
    /// Günlere göre farklı ders saatleri (bkz. `DayLessons`)
    pub day_lessons: kilitx_common::models::DayLessons,
    /// Sınav saatleri (bkz. `kilitx_common::sinav`)
    pub exams: Vec<kilitx_common::sinav::Exam>,
    pub announcements: Vec<Announcement>,
    pub notifications: Vec<Notification>,
    pub settings: Settings,
    pub keys: Vec<KeyEntry>,
    pub lab_secret: String,
    pub groups: Vec<String>,
    /// Yöneticinin atadığı grup (istemci kimliği -> grup)
    pub client_groups: HashMap<String, String>,
    /// Yöneticinin verdiği ad (istemci kimliği -> ad); yoksa bilgisayarın kendi adı görünür
    pub client_names: HashMap<String, String>,
    /// Bilgisayara özel ayarlar (istemci kimliği -> genel ayarlardan farkları)
    pub client_settings: HashMap<String, kilitx_common::models::BilgisayarAyari>,
    /// İstemci kimliği -> uygulanmış son kurulum adının kimliği
    pub setup_ids: HashMap<String, String>,
    pub known: BTreeMap<String, KnownClient>,
    /// Bildirim kimliği -> onaylayan bilgisayarlar
    pub acks: HashMap<u64, Vec<String>>,
    pub next_id: u64,
    pub lessons_initialized: bool,
    /// Google Drive ortak paylaşım ayarları
    pub drive: crate::drive::DriveConfig,
    /// Kilit ekranı medyası (sırası gösterim sırasıdır)
    pub media: Vec<MediaItem>,
    /// Müzik / video oynatma listesi ve son kullanılan oynatma ayarları
    pub oynatma: Vec<crate::oynat::OynatmaDosyasi>,
    pub oynatma_ayar: kilitx_common::oynat::OynatmaAyari,
    /// Panel açılışında GitHub'da yeni sürüm denetlenmesin
    pub skip_update_check: bool,
    /// Bilgisayar kartlarında ekran önizlemesi gösterilmesin
    pub hide_thumbs: bool,
    /// İstemci kimliği -> KilitX servisinin sabitlenmiş kimlik anahtarı (base64). Mobil kod
    /// anahtarları yalnızca bu anahtara şifrelenir; anahtar değişirse yönetici onayı gerekir.
    pub service_keys: HashMap<String, String>,
    /// Yönetim paneli girişi: yönetici şifresinin Argon2id özeti (boş: henüz belirlenmedi)
    pub admin_password: String,
    /// Panel açılırken şifre sorulmasın (bu bilgisayarda otomatik giriş)
    pub auto_login: bool,
    /// Mobil bulut köprüsü (Firebase): telefondan kilit açma ve yönetim
    pub bulut: crate::bulut::BulutConfig,
    /// Eklenti kimliği -> öğrenci bilgisayarlarına kurulumda uygulanan ayar (Pano: kanal kodu, grup, tam ekran)
    pub eklenti_ayarlari: BTreeMap<String, kilitx_common::eklenti::Eslestirme>,
    /// Eklentilerin ADB ile yönetilen Android ekranları (TV kutusu, tablet)
    pub android_cihazlari: Vec<crate::android::AndroidCihaz>,
}

#[derive(Serialize, Deserialize, Default, Clone)]
pub struct KnownClient {
    pub hostname: String,
    pub ip: String,
    pub os: String,
    pub group: String,
    /// Ağ kartları (MAC adresleri): bilgisayar kapalıyken Wake on LAN / WLAN ile uyandırmak için
    #[serde(default)]
    pub nics: Vec<kilitx_common::wol::NetIface>,
    /// Bir eklenti bu bilgisayarda tam ekran gösteriyor (ör. Pano kiosku): ana ekranda ayrı bölümde
    /// gösterilir. Bilgisayar kapalıyken de bilinsin diye saklanır.
    #[serde(default)]
    pub kiosk: bool,
    /// Bilgisayarın eklenti klasöründeki uygulamalar: bilgisayar kapalıyken de ayarlanabilsin.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub yerel_eklentiler: Vec<kilitx_common::models::YerelEklenti>,
}

/// Uyandırma sonucu.
#[derive(Default)]
pub struct WakeReport {
    /// Sihirli paket gönderilen bilgisayar sayısı
    pub computers: usize,
    /// Paketi kendi ağına yayan çevrimiçi bilgisayar sayısı
    pub relays: usize,
    /// MAC adresi bilinmeyen bilgisayarlar
    pub missing: Vec<String>,
}

impl WakeReport {
    pub fn text(&self) -> String {
        let mut t = if self.relays > 0 {
            tr!(
                "⏰ {n} bilgisayara uyandırma paketi gönderildi ({araci} bilgisayar aracılık etti)",
                n = self.computers,
                araci = self.relays
            )
        } else {
            tr!("⏰ {n} bilgisayara uyandırma paketi gönderildi", n = self.computers)
        };
        if !self.missing.is_empty() {
            t.push_str(". ");
            t.push_str(&tr!(
                "MAC adresi bilinmiyor (1.9+ istemciyle en az bir kez bağlanmalı): {liste}",
                liste = self.missing.join(", ")
            ));
        }
        t
    }
}

/// Çalışma anındaki istemci bilgisi.
pub struct ClientConn {
    pub id: String,
    pub hostname: String,
    pub ip: String,
    pub os: String,
    pub version: String,
    pub group: String,
    pub file_port: u16,
    pub locked: bool,
    pub unlocked_by: Option<String>,
    pub online: bool,
    pub tx: Option<Sender<ToClient>>,
    pub conn_no: u64,
    pub ext: ClientExt,
}

/// 1.6+ istemcilerin bildirdiği ek bilgiler ve panelin istemciyle ilgili durumu.
#[derive(Clone, Default)]
pub struct ClientExt {
    pub info: ClientInfo,
    /// Gönderilen son ekran görüntüsü isteği (aralık, genişlik, kalite)
    pub screen_sent: Option<(u32, u32, u8)>,
    /// Uzaktan güncellemenin durumu
    pub update: Option<UpdateState>,
    /// Müzik / video oynatmanın son durumu
    pub oynatma: Option<kilitx_common::oynat::OynatmaDurumu>,
    /// İstemcinin bağlanırken bildirdiği ad (panelden verilen ad kaldırılınca eski istemcilerde kullanılır)
    pub reported_name: String,
    /// Eklenti kimliği -> son eklenti işleminin durumu
    pub eklenti: BTreeMap<String, UpdateState>,
    /// Servisin teklifini bekleyen otomatik giriş ayarı (şifre teklif gelince şifrelenip silinir)
    pub otomatik_bekleyen: Option<kilitx_common::otomatik_giris::Ayar>,
    /// Son otomatik giriş ayarının durumu
    pub otomatik: Option<UpdateState>,
    /// Son uygulama kaldırma işleminin durumu
    pub uygulama: Option<UpdateState>,
    /// Uzak terminal: çıktı, süren komut ve çalışma klasörü
    pub terminal: TerminalDurum,
}

/// Bir bilgisayarın uzak terminali (panel açık kaldıkça tutulur).
#[derive(Clone, Default)]
pub struct TerminalDurum {
    pub cikti: String,
    /// Süren komutun kimliği
    pub calisan: Option<String>,
    /// Sonraki komutun çalışacağı klasör (boş: varsayılan)
    pub klasor: String,
}

impl TerminalDurum {
    /// Panelde en fazla bu kadar çıktı tutulur (eskiler silinir).
    const EN_FAZLA: usize = 1024 * 1024;

    pub fn ekle(&mut self, metin: &str) {
        self.cikti.push_str(metin);
        if self.cikti.len() > Self::EN_FAZLA {
            let mut kes = self.cikti.len() - Self::EN_FAZLA * 3 / 4;
            while !self.cikti.is_char_boundary(kes) {
                kes += 1;
            }
            self.cikti.drain(..kes);
        }
    }
}

#[derive(Clone, Debug)]
pub struct UpdateState {
    pub done: bool,
    pub ok: bool,
    pub message: String,
}

impl ClientConn {
    /// İstemci yeni mesajları (ekran önizlemesi, uzaktan kontrol, güncelleme) anlıyor mu?
    pub fn v2(&self) -> bool {
        kilitx_common::release::at_least(&self.version, PROTOCOL_V2)
    }
}

/// Önizleme kartları için ekran görüntüsü aralığı ve boyutu
pub const THUMB_INTERVAL_MS: u32 = 3000;
pub const THUMB_WIDTH: u32 = 400;

#[derive(Clone)]
pub enum TStatus {
    Running,
    Done,
    Failed(String),
}

#[derive(Clone)]
pub struct TransferJob {
    pub target: String,
    pub file: String,
    pub sent: u64,
    pub total: u64,
    pub status: TStatus,
}

/// Bir istemciden gelen son ekran görüntüsü (ağ iş parçacığında çözülmüş).
#[derive(Clone, Default)]
pub struct ScreenImage {
    pub image: Option<Arc<eframe::egui::ColorImage>>,
    /// Ekranın gerçek boyutu
    pub width: u32,
    pub height: u32,
    /// Her yeni görüntüde artar (doku yalnızca değişince yüklenir)
    pub seq: u64,
    pub error: Option<String>,
}

pub struct Shared {
    pub data: ServerData,
    pub clients: BTreeMap<String, ClientConn>,
    pub log: VecDeque<String>,
    pub transfers: Vec<TransferJob>,
    pub ctx: Option<eframe::egui::Context>,
    pub listen_error: Option<String>,
    pub echo_log: bool,
    pub screens: HashMap<String, ScreenImage>,
    pub screen_seq: u64,
    /// Servis kimliği değişen istemciler: kimlik -> yeni anahtar (onay bekliyor)
    pub key_conflicts: BTreeMap<String, String>,
    /// IP adresine göre son hatalı mobil kod denemeleri (kaba kuvvet sınırı).
    pub mobile_fails: HashMap<String, Vec<std::time::Instant>>,
    pub drive_status: crate::drive::DriveStatus,
    /// Panelin kalıcı imza kimliği (`panel.key`): öğrenci bilgisayarlarındaki servis yalnızca bu
    /// kimliğin imzaladığı anahtar paketlerini kabul eder.
    pub panel_id: Arc<kilitx_common::sign::Identity>,
    /// Bilgisayarların dosyayı indirmesi beklenen oynatma
    pub play_wait: Option<crate::oynat::PlayWait>,
    path: PathBuf,
    conn_counter: u64,
}

pub type SharedRef = Arc<Mutex<Shared>>;

pub fn lock(s: &SharedRef) -> MutexGuard<'_, Shared> {
    s.lock().unwrap_or_else(|e| e.into_inner())
}

impl Shared {
    pub fn load() -> SharedRef {
        let path = data_dir().join("yonetim.json");
        Self::load_from(path, load_panel_identity())
    }

    #[cfg(test)]
    pub fn for_test(path: PathBuf) -> SharedRef {
        use kilitx_common::sign::Identity;
        let key = Identity::generate_pkcs8().unwrap();
        Self::load_from(path, Identity::from_pkcs8(&key).unwrap())
    }

    fn load_from(path: PathBuf, panel_id: kilitx_common::sign::Identity) -> SharedRef {
        let mut data: ServerData = load_json(&path).unwrap_or_default();
        if data.lab_secret.is_empty() {
            data.lab_secret = random_token(16);
        }
        data.settings.migrate();
        // Okul kimliği QR kodlarına yazılır; köprü kapalıyken de bulunur.
        data.bulut.ensure_ids();
        if !data.lessons_initialized {
            data.lessons = default_lessons();
            data.lessons_initialized = true;
        }
        let clients = data
            .known
            .iter()
            .map(|(id, k)| {
                (
                    id.clone(),
                    ClientConn {
                        id: id.clone(),
                        hostname: k.hostname.clone(),
                        ip: k.ip.clone(),
                        os: k.os.clone(),
                        version: String::new(),
                        group: k.group.clone(),
                        file_port: kilitx_common::CLIENT_FILE_PORT,
                        locked: false,
                        unlocked_by: None,
                        online: false,
                        tx: None,
                        conn_no: 0,
                        ext: ClientExt::default(),
                    },
                )
            })
            .collect();
        let s = Shared {
            data,
            clients,
            log: VecDeque::new(),
            transfers: Vec::new(),
            ctx: None,
            listen_error: None,
            echo_log: false,
            screens: HashMap::new(),
            screen_seq: 0,
            key_conflicts: BTreeMap::new(),
            mobile_fails: HashMap::new(),
            drive_status: Default::default(),
            panel_id: Arc::new(panel_id),
            play_wait: None,
            path,
            conn_counter: 0,
        };
        s.save();
        Arc::new(Mutex::new(s))
    }

    pub fn save(&self) {
        if let Err(e) = save_json(&self.path, &self.data) {
            eprintln!("{}", tr!("Kaydedilemedi: {hata}", hata = e));
        }
    }

    pub fn data_path(&self) -> &PathBuf {
        &self.path
    }

    pub fn next_id(&mut self) -> u64 {
        self.data.next_id += 1;
        self.data.next_id
    }

    pub fn next_conn(&mut self) -> u64 {
        self.conn_counter += 1;
        self.conn_counter
    }

    pub fn log(&mut self, msg: impl Into<String>) {
        let line = format!("{}  {}", Local::now().format("%H:%M:%S"), msg.into());
        if self.echo_log {
            println!("[günlük] {line}");
        }
        self.log.push_back(line);
        while self.log.len() > 500 {
            self.log.pop_front();
        }
        self.repaint();
    }

    pub fn repaint(&self) {
        if let Some(ctx) = &self.ctx {
            ctx.request_repaint();
        }
    }

    pub fn bundle_for(&self, group: &str, id: &str) -> ClientBundle {
        let now = Local::now().naive_local();
        let today = now.date();
        let ozel = self.data.client_settings.get(id).cloned().unwrap_or_default();
        ClientBundle {
            school: self.data.school.clone(),
            lessons: self.data.lessons.clone(),
            day_lessons: self.data.day_lessons.clone(),
            exams: self.data.exams.iter().filter(|e| e.targets(group, id) && !e.is_over(today)).cloned().collect(),
            announcements: self
                .data
                .announcements
                .iter()
                .filter(|a| a.targets(group, id) && !a.is_expired(now))
                .cloned()
                .collect(),
            notifications: self
                .data
                .notifications
                .iter()
                .filter(|n| n.targets(group, id) && n.is_active(today))
                .cloned()
                .collect(),
            settings: ozel.apply(&self.data.settings),
            ozel,
            // Mobil anahtarların gizli değeri öğrenci bilgisayarlarına gönderilmez.
            keys: self.data.keys.iter().filter(|k| !matches!(k.kind, KeyKind::Mobile { .. })).cloned().collect(),
            lab_secret: self.data.lab_secret.clone(),
            group: group.to_string(),
            mobile_unlock: self.data.keys.iter().any(|k| matches!(k.kind, KeyKind::Mobile { .. })),
            drive: crate::drive::bundle_folders(&self.data.drive, group),
            media: self.data.media.iter().filter(|m| m.enabled && m.targets(group, id)).cloned().collect(),
            panel_version: kilitx_common::VERSION.to_string(),
            mobile_rev: self.mobile_rev(),
            drive_rev: Some(self.data.drive.direct_rev(group)),
            bulut: self.data.bulut.for_bundle(),
            oynatma: true,
        }
    }

    /// Mobil kod anahtarları (çevrimdışı doğrulama için istemcilerdeki servise şifreli gönderilir).
    pub fn mobile_secrets(&self) -> Vec<MobileSecret> {
        let mut v: Vec<MobileSecret> = self
            .data
            .keys
            .iter()
            .filter_map(|k| match &k.kind {
                KeyKind::Mobile { secret } => {
                    Some(MobileSecret { id: k.id, teacher: k.teacher.clone(), secret: secret.clone(), admin: k.admin })
                }
                _ => None,
            })
            .collect();
        v.sort_by_key(|m| m.id);
        v
    }

    /// USB anahtarlarının özetleri (sıralı); servise imzalı paketle gider.
    pub fn usb_hashes(&self) -> Vec<String> {
        let mut v: Vec<String> = self
            .data
            .keys
            .iter()
            .filter_map(|k| match &k.kind {
                KeyKind::Usb { token_hash, .. } => Some(token_hash.clone()),
                _ => None,
            })
            .collect();
        v.sort();
        v.dedup();
        v
    }

    /// Servise giden anahtarların (mobil + USB) sürümü (özet); anahtar yoksa boş.
    pub fn mobile_rev(&self) -> String {
        let keys = self.mobile_secrets();
        let usb = self.usb_hashes();
        if keys.is_empty() && usb.is_empty() {
            return String::new();
        }
        let json = serde_json::to_vec(&(&keys, &usb)).unwrap_or_default();
        kilitx_common::crypto::sha256_hex(&json)[..16].to_string()
    }

    /// İstemcilerden istenen ekran görüntüsü akışını ayarlar: uzak masaüstü penceresindeki
    /// bilgisayar hızlı ve büyük, diğerleri (önizleme açıksa) birkaç saniyede bir küçük görüntü gönderir.
    pub fn sync_screens(&mut self, full: Option<(&str, u8)>, thumbs: bool) {
        for c in self.clients.values_mut() {
            if !c.online || !c.v2() {
                continue;
            }
            let want = match full {
                Some((id, fps)) if id == c.id => (1000 / fps.clamp(1, 15) as u32, 1920, 70),
                _ if thumbs => (THUMB_INTERVAL_MS, THUMB_WIDTH, 55),
                _ => (0, 0, 0),
            };
            if c.ext.screen_sent != Some(want) {
                if let Some(tx) = &c.tx {
                    if tx.send(ToClient::Screen { interval_ms: want.0, max_width: want.1, quality: want.2 }).is_ok() {
                        c.ext.screen_sent = Some(want);
                    }
                }
            }
        }
    }

    /// Tüm çevrimiçi istemcilere güncel yapılandırmayı gönderir.
    pub fn push_bundles(&self) {
        for c in self.clients.values() {
            if let Some(tx) = &c.tx {
                let _ = tx.send(ToClient::Bundle(self.bundle_for(&c.group, &c.id)));
            }
        }
    }

    /// Verilen istemcilere mesaj gönderir; gönderilebilen sayısını döndürür.
    pub fn send_to<'a>(&self, ids: impl IntoIterator<Item = &'a String>, msg: ToClient) -> usize {
        let mut n = 0;
        for id in ids {
            if let Some(tx) = self.clients.get(id).and_then(|c| c.tx.as_ref()) {
                if tx.send(msg.clone()).is_ok() {
                    n += 1;
                }
            }
        }
        n
    }

    /// Seçilen bilgisayarlarda otomatik giriş hesabını değiştirir (`ayar.hesap` boş: kapatır). Her bilgisayarın
    /// servisinden tek kullanımlık bir teklif istenir; ayar gelen teklife şifrelenip imzalanır (`net::handle_otomatik_teklif`).
    /// Dönen: (gönderilen sayısı, atlananlar: "ad: neden").
    pub fn otomatik_giris(&mut self, ids: &[String], ayar: &kilitx_common::otomatik_giris::Ayar) -> (usize, Vec<String>) {
        let mut sent = 0;
        let mut skipped = Vec::new();
        for id in ids {
            let Some(c) = self.clients.get_mut(id) else { continue };
            let why = otomatik_engel(c, &ayar.hesap);
            if let Some(why) = why {
                skipped.push(format!("{}: {why}", c.hostname));
                continue;
            }
            if c.tx.as_ref().is_some_and(|tx| tx.send(ToClient::OtomatikGirisIste).is_ok()) {
                c.ext.otomatik_bekleyen = Some(ayar.clone());
                c.ext.otomatik = Some(UpdateState { done: false, ok: true, message: tr!("Gönderildi").into() });
                sent += 1;
            }
        }
        let what = if ayar.hesap.is_empty() { tr!("kapatma").to_string() } else { ayar.hesap.clone() };
        self.log(tr!("🔑 {n} bilgisayara otomatik giriş ayarı gönderildi ({hesap})", n = sent, hesap = what));
        (sent, skipped)
    }

    /// Seçilen uygulamaları bilgisayarlardan arka planda kaldırır. Her bilgisayara yalnızca orada kurulu
    /// olanlar, kendi servis kimliğine ve zamana bağlı, panel anahtarıyla imzalı bir komutla gider
    /// (bkz. `kilitx_common::uygulama`). Dönen: (gönderilen sayısı, gönderilemeyenler ve nedeni)
    pub fn uygulama_kaldir(&mut self, ids: &[String], adlar: &[String]) -> (usize, Vec<String>) {
        use kilitx_common::uygulama::{komut_mesaji, KaldirKomut};
        let now = kilitx_common::totp::unix_now();
        let mut gonderilen = Vec::new();
        let mut skipped = Vec::new();
        for id in ids {
            let Some(c) = self.clients.get(id) else { continue };
            let kurulu: Vec<String> = c
                .ext
                .info
                .uygulamalar
                .as_ref()
                .map(|l| adlar.iter().filter(|a| l.iter().any(|u| u.ad == **a)).cloned().collect())
                .unwrap_or_default();
            let why = if !c.online || c.tx.is_none() {
                Some(tr!("çevrimdışı").to_string())
            } else if c.ext.info.uygulamalar.is_none() {
                Some(tr!("KilitX servisi çalışmıyor ya da istemci eski (1.29 gerekir)").to_string())
            } else if c.ext.info.service_pub.len() != 32 {
                Some(tr!("KilitX servisi çalışmıyor").to_string())
            } else if self
                .data
                .service_keys
                .get(id)
                .is_some_and(|k| *k != kilitx_common::b64::encode(&c.ext.info.service_pub))
            {
                Some(tr!("servis kimliği değişmiş (Anahtarlar penceresinden onaylayın)").to_string())
            } else if kurulu.is_empty() {
                Some(tr!("seçilen uygulamalar kurulu değil").to_string())
            } else {
                None
            };
            if let Some(why) = why {
                skipped.push(format!("{}: {why}", c.hostname));
                continue;
            }
            let komut = KaldirKomut { uygulamalar: kurulu.into_iter().take(100).collect(), unix: now };
            let sig = self.panel_id.sign(&komut_mesaji(&c.ext.info.service_pub, &komut));
            if c.tx.as_ref().is_some_and(|tx| tx.send(ToClient::UygulamaKaldir { komut, sig }).is_ok()) {
                gonderilen.push(id.clone());
            }
        }
        for id in &gonderilen {
            if let Some(c) = self.clients.get_mut(id) {
                c.ext.uygulama = Some(UpdateState { done: false, ok: true, message: tr!("Komut gönderildi").into() });
            }
        }
        self.log(tr!("🧹 {n} bilgisayara uygulama kaldırma komutu gönderildi: {uygulamalar}", n = gonderilen.len(), uygulamalar = adlar.join(", ")));
        (gonderilen.len(), skipped)
    }

    /// Terminal komutunu seçilen bilgisayarlarda çalıştırır. Her bilgisayara kendi servis kimliğine ve zamana
    /// bağlı, panel anahtarıyla imzalı, tek kullanımlık bir komut gider (bkz. `kilitx_common::terminal`).
    /// Dönen: (gönderilen sayısı, gönderilemeyenler ve nedeni)
    pub fn terminal_komutu(&mut self, ids: &[String], satir: &str) -> (usize, Vec<String>) {
        use kilitx_common::terminal::{komut_mesaji, TerminalKomut};
        let now = kilitx_common::totp::unix_now();
        let mut sent = 0;
        let mut skipped = Vec::new();
        for id in ids {
            let why = match self.clients.get(id) {
                None => continue,
                Some(c) if !c.online || c.tx.is_none() => Some(tr!("çevrimdışı").to_string()),
                Some(c) if c.ext.info.terminal.is_none() || c.ext.info.service_pub.len() != 32 => {
                    Some(tr!("KilitX servisi çalışmıyor ya da istemci eski (1.29 gerekir)").to_string())
                }
                Some(c) if self.data.service_keys.get(id).is_some_and(|k| *k != kilitx_common::b64::encode(&c.ext.info.service_pub)) => {
                    Some(tr!("servis kimliği değişmiş (Anahtarlar penceresinden onaylayın)").to_string())
                }
                Some(c) if c.ext.terminal.calisan.is_some() => Some(tr!("önceki komut sürüyor").to_string()),
                Some(_) => None,
            };
            let Some(c) = self.clients.get_mut(id) else { continue };
            if let Some(why) = why {
                skipped.push(format!("{}: {why}", c.hostname));
                continue;
            }
            let no = format!("{}-{}", now, kilitx_common::crypto::sha256_hex(format!("{id}{satir}{:?}", std::time::Instant::now()).as_bytes()).get(..12).unwrap_or(""));
            let komut = TerminalKomut { no: no.clone(), satir: satir.to_string(), klasor: c.ext.terminal.klasor.clone(), unix: now };
            let sig = self.panel_id.sign(&komut_mesaji(&c.ext.info.service_pub, &komut));
            if c.tx.as_ref().is_some_and(|tx| tx.send(ToClient::Terminal { komut, sig }).is_ok()) {
                let istem = istem(c);
                c.ext.terminal.ekle(&format!("{istem}{satir}
"));
                c.ext.terminal.calisan = Some(no);
                sent += 1;
            }
        }
        if sent > 0 {
            let ilk = satir.lines().next().unwrap_or("").chars().take(120).collect::<String>();
            self.log(tr!("⌨ {n} bilgisayarda terminal komutu: {komut}", n = sent, komut = ilk));
        }
        (sent, skipped)
    }

    /// Seçilen bilgisayarlarda süren terminal komutunu durdurur.
    pub fn terminal_durdur(&mut self, ids: &[String]) {
        for id in ids {
            if let Some(c) = self.clients.get(id) {
                if let (Some(no), Some(tx)) = (&c.ext.terminal.calisan, &c.tx) {
                    let _ = tx.send(ToClient::TerminalDurdur { no: no.clone() });
                }
            }
        }
    }

    /// KilitX'i seçilen bilgisayarlardan kaldırır. Her bilgisayara, kendi servis kimliğine ve zamana
    /// bağlı, panel anahtarıyla imzalı bir komut gider; servis yalnızca sabitlediği panelin imzasını
    /// kabul eder. Dönen: (gönderilen sayısı, gönderilemeyenler ve nedeni)
    pub fn uninstall(&mut self, ids: &[String]) -> (usize, Vec<String>) {
        let now = kilitx_common::totp::unix_now();
        let mut sent = 0;
        let mut skipped = Vec::new();
        for id in ids {
            let Some(c) = self.clients.get(id) else { continue };
            let why = if !c.online || c.tx.is_none() {
                Some(tr!("çevrimdışı"))
            } else if !kilitx_common::release::at_least(&c.version, kilitx_common::protocol::PROTOCOL_V3) {
                Some(tr!("istemci eski sürüm; önce güncelleyin"))
            } else if c.ext.info.service_pub.len() != 32 {
                Some(tr!("KilitX servisi çalışmıyor"))
            } else if self
                .data
                .service_keys
                .get(id)
                .is_some_and(|k| *k != kilitx_common::b64::encode(&c.ext.info.service_pub))
            {
                Some(tr!("servis kimliği değişmiş (Anahtarlar penceresinden onaylayın)"))
            } else {
                None
            };
            if let Some(why) = why {
                skipped.push(format!("{}: {why}", c.hostname));
                continue;
            }
            let sig = self.panel_id.sign(&kilitx_common::sign::uninstall_message(&c.ext.info.service_pub, now));
            if c.tx.as_ref().is_some_and(|tx| tx.send(ToClient::Uninstall { unix: now, sig }).is_ok()) {
                sent += 1;
                let host = c.hostname.clone();
                self.log(tr!("🗑 {bilgisayar}: KilitX kaldırma komutu gönderildi", bilgisayar = host));
            }
        }
        (sent, skipped)
    }

    /// Bilgisayarda bir eklenti tam ekran (kiosk) gösteriyor mu: bağlıysa kendi bildirdiği, değilse son bilinen.
    pub fn kiosk(&self, id: &str) -> bool {
        match self.clients.get(id).filter(|c| c.online).and_then(|c| c.ext.info.eklentiler.as_ref()) {
            Some(v) => v.iter().any(|k| k.tam_ekran),
            None => self.data.known.get(id).is_some_and(|k| k.kiosk),
        }
    }

    /// Eklenti komutunu seçilen bilgisayarlara gönderir. Her bilgisayara kendi servis kimliğine ve zamana
    /// bağlı, panel anahtarıyla imzalı bir komut gider (bkz. `kilitx_common::eklenti`).
    /// `islem`: bilgisayara göre yapılacak işlem. Dönen: (gönderilen sayısı, gönderilemeyenler ve nedeni)
    pub fn eklenti_komutu(
        &mut self,
        ids: &[String],
        eklenti: &str,
        islem: impl Fn(&ClientConn) -> kilitx_common::eklenti::Islem,
    ) -> (usize, Vec<String>) {
        use kilitx_common::eklenti::{komut_mesaji, Komut};
        let now = kilitx_common::totp::unix_now();
        let mut gonderilen = Vec::new();
        let mut skipped = Vec::new();
        for id in ids {
            let Some(c) = self.clients.get(id) else { continue };
            let why = if !c.online || c.tx.is_none() {
                Some(tr!("çevrimdışı"))
            } else if c.ext.info.eklentiler.is_none() {
                Some(tr!("KilitX eski sürüm ya da servis çalışmıyor; önce güncelleyin"))
            } else if c.ext.info.service_pub.len() != 32 {
                Some(tr!("KilitX servisi çalışmıyor"))
            } else if self
                .data
                .service_keys
                .get(id)
                .is_some_and(|k| *k != kilitx_common::b64::encode(&c.ext.info.service_pub))
            {
                Some(tr!("servis kimliği değişmiş (Anahtarlar penceresinden onaylayın)"))
            } else {
                None
            };
            if let Some(why) = why {
                skipped.push(format!("{}: {why}", c.hostname));
                continue;
            }
            let komut = Komut { eklenti: eklenti.to_string(), islem: islem(c), unix: now };
            let sig = self.panel_id.sign(&komut_mesaji(&c.ext.info.service_pub, &komut));
            if c.tx.as_ref().is_some_and(|tx| tx.send(ToClient::Eklenti { komut, sig }).is_ok()) {
                gonderilen.push(id.clone());
            }
        }
        for id in &gonderilen {
            if let Some(c) = self.clients.get_mut(id) {
                c.ext.eklenti.insert(eklenti.to_string(), UpdateState { done: false, ok: true, message: tr!("Komut gönderildi").into() });
            }
        }
        (gonderilen.len(), skipped)
    }

    /// Eklenti klasörüne kurma ya da oradan silme komutunu seçilen bilgisayarlara gönderir (bkz.
    /// `kilitx_common::yerel_eklenti`). Dönen: (gönderilen sayısı, gönderilemeyenler ve nedeni)
    pub fn yerel_eklenti_komutu(&mut self, ids: &[String], eklenti: &str, islem: &kilitx_common::yerel_eklenti::YerelIslem) -> (usize, Vec<String>) {
        use kilitx_common::yerel_eklenti::{komut_mesaji, YerelKomut};
        let unix = kilitx_common::totp::unix_now();
        let (mut gonderilen, mut atlanan) = (0, Vec::new());
        for id in ids {
            let Some(c) = self.clients.get(id) else { continue };
            let kimlik_degisti =
                self.data.service_keys.get(id).is_some_and(|k| *k != kilitx_common::b64::encode(&c.ext.info.service_pub));
            let neden = match &c.tx {
                Some(_) if !c.online => Some(tr!("çevrimdışı")),
                None => Some(tr!("çevrimdışı")),
                _ if !c.ext.info.yerel_kurulum || c.ext.info.service_pub.len() != 32 => {
                    Some(tr!("KilitX eski sürüm ya da servis çalışmıyor; önce güncelleyin"))
                }
                _ if kimlik_degisti => Some(tr!("servis kimliği değişmiş (Anahtarlar penceresinden onaylayın)")),
                _ => None,
            };
            if let Some(neden) = neden {
                atlanan.push(format!("{}: {neden}", c.hostname));
                continue;
            }
            let komut = YerelKomut { id: eklenti.to_string(), islem: islem.clone(), unix };
            let sig = self.panel_id.sign(&komut_mesaji(&c.ext.info.service_pub, &komut));
            if c.tx.as_ref().is_some_and(|tx| tx.send(ToClient::YerelEklenti { komut, sig }).is_ok()) {
                gonderilen += 1;
                if let Some(c) = self.clients.get_mut(id) {
                    c.ext.eklenti.insert(format!("yerel:{eklenti}"), UpdateState { done: false, ok: true, message: tr!("Komut gönderildi").into() });
                }
            }
        }
        (gonderilen, atlanan)
    }

    /// Bilgisayarın bulunduğu ağlar (yayın adresi, önek). Panele bağlandığı kartın adresi bilinmiyorsa o ağ,
    /// bağlandığı IP adresinden bulunur.
    fn networks(&self, k: &KnownClient) -> Vec<(std::net::Ipv4Addr, u8)> {
        use kilitx_common::wol;
        let mut nets: Vec<_> = k.nics.iter().filter_map(|n| Some((n.broadcast()?, n.prefix))).collect();
        if let Ok(ip) = k.ip.parse() {
            if !nets.iter().any(|(b, prefix)| wol::same_subnet(ip, *b, *prefix)) {
                nets.extend(wol::network_of(ip, self.data.known.values().flat_map(|k| &k.nics)));
            }
        }
        nets
    }

    /// Seçilen bilgisayarları Wake on LAN / WLAN ile uyandırır: sihirli paket panelden genel yayına ve
    /// bilgisayarların ağlarının yayın adreslerine gider. Panel başka bir ağdaysa (yönlendiriciler yayını
    /// geçirmez) aynı ağdaki çevrimiçi 1.9+ bilgisayarlardan en fazla ikisi paketi kendi ağına yayar.
    pub fn wake(&mut self, ids: &[String]) -> WakeReport {
        use kilitx_common::wol;
        use std::net::Ipv4Addr;
        let mut rep = WakeReport::default();
        let mut macs: Vec<[u8; 6]> = Vec::new();
        // (yayın adresi, önek)
        let mut nets: Vec<(Ipv4Addr, u8)> = Vec::new();
        for id in ids {
            let Some(k) = self.data.known.get(id) else { continue };
            for net in self.networks(k) {
                if !nets.contains(&net) {
                    nets.push(net);
                }
            }
            let mut any = false;
            for n in &k.nics {
                if let Some(m) = wol::parse_mac(&n.mac) {
                    any = true;
                    if !macs.contains(&m) {
                        macs.push(m);
                    }
                }
            }
            if any {
                rep.computers += 1;
            } else {
                rep.missing.push(k.hostname.clone());
            }
        }
        if macs.is_empty() {
            return rep;
        }
        let mut relays: Vec<String> = Vec::new();
        for (b, prefix) in &nets {
            let near = self
                .clients
                .values()
                .filter(|c| c.online && kilitx_common::release::at_least(&c.version, kilitx_common::protocol::PROTOCOL_V4))
                .filter(|c| c.ip.parse::<Ipv4Addr>().is_ok_and(|ip| wol::same_subnet(ip, *b, *prefix)))
                .filter(|c| !relays.contains(&c.id))
                .take(2)
                .map(|c| c.id.clone())
                .collect::<Vec<_>>();
            relays.extend(near);
        }
        let mac_text: Vec<String> = macs.iter().map(wol::format_mac).collect();
        rep.relays = self.send_to(&relays, ToClient::Wake { macs: mac_text });
        // Yayını geçirmeyen yönlendirici, bilgisayarın son adresine giden paketi geçirebilir.
        let mut targets: Vec<Ipv4Addr> = nets.iter().map(|x| x.0).collect();
        targets.extend(ids.iter().filter_map(|id| self.data.known.get(id)?.ip.parse::<Ipv4Addr>().ok()));
        std::thread::spawn(move || {
            wol::send(&macs, &targets);
        });
        self.log(rep.text());
        rep
    }

    /// "Kapalıyken otomatik uyandırılsın" ayarı açık olan ve şu an bağlı olmayan bilgisayarlar.
    fn auto_wake_targets(&self) -> Vec<String> {
        let mut ids: Vec<String> = self
            .data
            .client_settings
            .iter()
            .filter(|(id, a)| a.auto_wake && self.data.known.contains_key(*id) && !self.clients.get(*id).is_some_and(|c| c.online))
            .map(|(id, _)| id.clone())
            .collect();
        ids.sort();
        ids
    }

    /// Panel açılınca bir kez çağrılır: otomatik uyandırılacak kapalı bilgisayarları uyandırır.
    pub fn auto_wake(&mut self) {
        let ids = self.auto_wake_targets();
        if ids.is_empty() {
            return;
        }
        self.log(tr!("Panel açıldı: kapalı {n} bilgisayar otomatik uyandırılıyor", n = ids.len()));
        let rep = self.wake(&ids);
        // Hiçbirinin MAC adresi bilinmiyorsa `wake` günlüğe yazmaz.
        if rep.computers == 0 {
            self.log(rep.text());
        }
    }

    pub fn all_groups(&self) -> Vec<String> {
        let mut set: BTreeSet<String> = self.data.groups.iter().cloned().collect();
        for c in self.clients.values() {
            if !c.group.is_empty() {
                set.insert(c.group.clone());
            }
        }
        set.into_iter().collect()
    }

    /// Bilgisayarı panelin kayıtlarından siler.
    pub fn forget(&mut self, id: &str) {
        self.clients.remove(id);
        self.data.known.remove(id);
        self.data.client_groups.remove(id);
        self.data.client_names.remove(id);
        self.data.client_settings.remove(id);
        self.data.setup_ids.remove(id);
        self.data.service_keys.remove(id);
        self.key_conflicts.remove(id);
        self.screens.remove(id);
        self.save();
    }

    /// Bilgisayarlar ağ kartlarının MAC adresiyle tanınır: aynı fiziksel kartı taşıyan başka kayıt aynı
    /// bilgisayardır (eski sürümlerde her kullanıcı hesabı, servis yokken ya da yeniden kurulunca yeni kimlik).
    /// Bu kayıtlar `id` kaydına katılır; panelde verilmiş ad ve grup, `id` kaydında yoksa taşınır. Çevrimiçi
    /// kayıtlara dokunulmaz. Dönen: birleştirildiyse bilgisayarın adı.
    pub fn merge_same_machine(&mut self, id: &str) -> Option<String> {
        let macs: Vec<[u8; 6]> =
            self.data.known.get(id)?.nics.iter().filter_map(|n| kilitx_common::wol::burned_in(&n.mac)).collect();
        if macs.is_empty() {
            return None;
        }
        let mut dups: Vec<String> = self
            .data
            .known
            .iter()
            .filter(|(other, k)| {
                other.as_str() != id
                    && !self.clients.get(other.as_str()).is_some_and(|c| c.online)
                    && k.nics.iter().any(|n| kilitx_common::wol::burned_in(&n.mac).is_some_and(|m| macs.contains(&m)))
            })
            .map(|(other, _)| other.clone())
            .collect();
        if dups.is_empty() {
            return None;
        }
        dups.sort();
        for old in dups {
            let name = self.data.client_names.get(&old).cloned().filter(|_| !self.data.client_names.contains_key(id));
            let group = self.data.client_groups.get(&old).cloned().filter(|_| !self.data.client_groups.contains_key(id));
            let ozel = self.data.client_settings.get(&old).cloned().filter(|_| !self.data.client_settings.contains_key(id));
            self.forget(&old);
            if let Some(o) = ozel {
                self.data.client_settings.insert(id.to_string(), o);
            }
            if let Some(n) = name {
                self.set_name(id, &n);
            }
            if let Some(g) = group {
                self.set_group(id, &g);
            }
        }
        self.save();
        self.data.known.get(id).map(|k| k.hostname.clone())
    }

    /// Kurulumda bilgisayara verilen adı bir kez uygular: paneldeki eski adın yerine geçer, sonra panelden
    /// yapılan değişiklik geçerli kalır. Dönen: uygulandıysa yeni ad.
    pub fn apply_setup_name(&mut self, id: &str, name: &str, setup_id: &str) -> Option<String> {
        let name = kilitx_common::protocol::clean_name(name);
        if name.is_empty() || setup_id.is_empty() || setup_id.len() > 64 || self.data.setup_ids.get(id).is_some_and(|s| s == setup_id) {
            return None;
        }
        self.data.setup_ids.insert(id.to_string(), setup_id.to_string());
        self.set_name(id, &name);
        Some(name)
    }

    /// Bilgisayara özel ayarları değiştirir (boş: genel ayarlar geçerli). Kaydetmez ve göndermez.
    pub fn set_client_settings(&mut self, id: &str, ozel: kilitx_common::models::BilgisayarAyari) {
        if ozel.is_empty() {
            self.data.client_settings.remove(id);
        } else {
            self.data.client_settings.insert(id.to_string(), ozel);
        }
    }

    /// Bilgisayara KilitX'te görünecek bir ad verir (boş: bilgisayarın kendi adı).
    /// 1.11+ istemciler adı kilit ekranında, tahta QR kodunda ve mobilde de kullanır.
    pub fn set_name(&mut self, id: &str, name: &str) {
        let name = kilitx_common::protocol::clean_name(name);
        if name.is_empty() {
            self.data.client_names.remove(id);
        } else {
            self.data.client_names.insert(id.to_string(), name.clone());
        }
        let mut shown = name.clone();
        if let Some(c) = self.clients.get_mut(id) {
            if shown.is_empty() {
                // Yeni istemci kendi adını `ToServer::Name` ile bildirir; o gelene kadar bağlanırken bildirdiği ad.
                shown = c.ext.reported_name.clone();
            }
            if !shown.is_empty() {
                c.hostname = shown.clone();
            }
            if let Some(tx) = &c.tx {
                if kilitx_common::release::at_least(&c.version, kilitx_common::protocol::PROTOCOL_V5) {
                    let _ = tx.send(ToClient::SetName(name.clone()));
                }
            }
        }
        if let Some(k) = self.data.known.get_mut(id) {
            if !shown.is_empty() {
                k.hostname = shown;
            }
        }
        self.save();
        self.repaint();
    }

    pub fn set_group(&mut self, id: &str, group: &str) {
        let group = group.trim().to_string();
        self.data.client_groups.insert(id.to_string(), group.clone());
        if !group.is_empty() && !self.data.groups.contains(&group) {
            self.data.groups.push(group.clone());
            self.data.groups.sort();
        }
        if let Some(k) = self.data.known.get_mut(id) {
            k.group = group.clone();
        }
        let bundle = self.bundle_for(&group, id);
        if let Some(c) = self.clients.get_mut(id) {
            c.group = group.clone();
            if let Some(tx) = &c.tx {
                let _ = tx.send(ToClient::SetGroup(group));
                let _ = tx.send(ToClient::Bundle(bundle));
            }
        }
    }
}

/// Terminal istem satırı: "kabuk klasör> " (klasör boşsa bilgisayarın varsayılanı).
pub fn istem(c: &ClientConn) -> String {
    let b = c.ext.info.terminal.clone().unwrap_or_default();
    let klasor = if c.ext.terminal.klasor.is_empty() { b.klasor } else { c.ext.terminal.klasor.clone() };
    if b.kabuk.starts_with("PowerShell") {
        format!("PS {klasor}> ")
    } else {
        format!("root@{}:{klasor}# ", c.hostname)
    }
}

/// Bu bilgisayara otomatik giriş ayarı gönderilemiyorsa nedeni. `hesap` boşsa kapatma.
pub fn otomatik_engel(c: &ClientConn, hesap: &str) -> Option<String> {
    if !c.online || c.tx.is_none() {
        return Some(tr!("çevrimdışı").into());
    }
    let Some(d) = &c.ext.info.otomatik_giris else {
        return Some(tr!("KilitX servisi çalışmıyor ya da istemci eski (1.29 gerekir)").into());
    };
    if !d.hata.is_empty() {
        return Some(d.hata.clone());
    }
    // Windows etki alanı hesabı (ALAN\hesap) listede olmayabilir; şifreyi servis doğrular.
    if !hesap.is_empty() && !d.var(hesap) && !(d.sifre_gerekir && hesap.contains('\\')) {
        return Some(tr!("'{hesap}' hesabı bu bilgisayarda yok", hesap = hesap));
    }
    None
}

/// Panelin imza kimliğini yükler; yoksa üretip `panel.key` dosyasına kaydeder.
/// Bu dosya kaybolursa (ör. panel başka bilgisayara taşındı) öğrenci bilgisayarları yeni panelin
/// paketlerini reddeder: yeni kurulum paketiyle ya da `kilitx-istemci panel-sifirla` ile sıfırlanır.
fn load_panel_identity() -> kilitx_common::sign::Identity {
    use kilitx_common::sign::Identity;
    let path = data_dir().join("panel.key");
    if let Ok(bytes) = std::fs::read(&path) {
        if let Ok(id) = Identity::from_pkcs8(&bytes) {
            return id;
        }
        // Bozuk dosya sessizce ezilmesin.
        let _ = std::fs::rename(&path, path.with_extension("key.bozuk"));
    }
    let bytes = Identity::generate_pkcs8().expect("Ed25519 anahtarı üretilemedi");
    if let Err(e) = std::fs::create_dir_all(data_dir()).and_then(|_| std::fs::write(&path, &bytes)) {
        eprintln!("Panel anahtarı kaydedilemedi ({}): {e}", path.display());
    }
    Identity::from_pkcs8(&bytes).expect("Ed25519 anahtarı okunamadı")
}

#[cfg(test)]
mod tests {
    use super::*;
    use kilitx_common::wol::NetIface;

    #[test]
    fn setup_name_applies_once() {
        let dir = std::env::temp_dir().join(format!("kilitx-kurulum-adi-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let sh = Shared::for_test(dir.join("yonetim.json"));
        let mut s = lock(&sh);
        s.set_name("pc", "Eski");
        assert_eq!(s.apply_setup_name("pc", "", ""), None);
        assert_eq!(s.apply_setup_name("pc", "Tahta 10-A", "k1").as_deref(), Some("Tahta 10-A"));
        assert_eq!(s.data.client_names["pc"], "Tahta 10-A");
        // Panelden sonradan verilen ad, aynı kurulumla geri alınmaz; yeni kurulum yeniden uygular.
        s.set_name("pc", "Laboratuvar");
        assert_eq!(s.apply_setup_name("pc", "Tahta 10-A", "k1"), None);
        assert_eq!(s.data.client_names["pc"], "Laboratuvar");
        assert!(s.apply_setup_name("pc", "Tahta 10-B", "k2").is_some());
        drop(s);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn computer_settings_override_general_ones() {
        use kilitx_common::models::{BilgisayarAyari, IdleAction};
        let dir = std::env::temp_dir().join(format!("kilitx-ozel-ayar-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let sh = Shared::for_test(dir.join("yonetim.json"));
        let mut s = lock(&sh);
        s.data.settings.idle_action = IdleAction::Shutdown;
        // Varsayılan: kilitli açılır.
        assert!(s.bundle_for("", "pc").settings.lock_on_start);
        s.set_client_settings("pc", BilgisayarAyari { lock_on_start: Some(false), auto_shutdown: Some(false), ..Default::default() });
        let b = s.bundle_for("", "pc");
        assert!(!b.settings.lock_on_start);
        assert!(b.settings.shutdown_times.iter().all(|t| !t.enabled));
        assert_eq!(b.settings.idle_action, IdleAction::KeepRunning);
        assert_eq!(s.bundle_for("", "baska").settings, s.data.settings);
        // Genel ayar kilitsizken tek bilgisayar kilitli açılabilir.
        s.data.settings.lock_on_start = false;
        s.set_client_settings("pc", BilgisayarAyari { lock_on_start: Some(true), ..Default::default() });
        assert!(s.bundle_for("", "pc").settings.lock_on_start);
        s.save();
        let kayit: ServerData = load_json(s.data_path()).unwrap();
        assert_eq!(kayit.client_settings["pc"].lock_on_start, Some(true));
        s.set_client_settings("pc", BilgisayarAyari::default());
        assert!(s.data.client_settings.is_empty());
        drop(s);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn wake_network_found_from_connection_address() {
        let dir = std::env::temp_dir().join(format!("kilitx-uyandirma-agi-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let sh = Shared::for_test(dir.join("yonetim.json"));
        let mut s = lock(&sh);
        let nic = |ipv4: &str, prefix| NetIface { ipv4: ipv4.into(), prefix, ..Default::default() };
        let pc = |ip: &str, nics: Vec<NetIface>| KnownClient { ip: ip.into(), nics, ..Default::default() };
        // Kablolu kartın adresi bildirilmemiş; yalnızca Wi-Fi ağı biliniyor.
        let tahta = pc("10.16.41.246", vec![nic("", 0), nic("192.168.63.181", 19)]);
        s.data.known.insert("tahta".into(), tahta.clone());
        s.data.known.insert("komsu".into(), pc("10.16.41.248", vec![nic("10.16.41.248", 25)]));
        assert_eq!(s.networks(&tahta), [("192.168.63.255".parse().unwrap(), 19), ("10.16.41.255".parse().unwrap(), 25)]);
        assert_eq!(s.networks(&s.data.known["komsu"]), [("10.16.41.255".parse().unwrap(), 25)]);
        drop(s);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn auto_wake_only_offline_and_enabled() {
        use kilitx_common::models::BilgisayarAyari;
        let dir = std::env::temp_dir().join(format!("kilitx-oto-uyandir-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let sh = Shared::for_test(dir.join("yonetim.json"));
        let mut s = lock(&sh);
        for id in ["acik", "ayarsiz", "kapali"] {
            s.data.known.insert(id.into(), KnownClient { hostname: id.into(), ..Default::default() });
        }
        for id in ["acik", "kapali", "silinmis"] {
            s.set_client_settings(id, BilgisayarAyari { auto_wake: true, ..Default::default() });
        }
        s.set_client_settings("ayarsiz", BilgisayarAyari { lock_on_start: Some(false), ..Default::default() });
        s.save();
        // Panel yeniden açılınca ayar kayıttan gelir, bilgisayarlar çevrimdışı başlar.
        let sh2 = Shared::for_test(s.data_path().clone());
        drop(s);
        let mut s = lock(&sh2);
        assert_eq!(s.auto_wake_targets(), ["acik", "kapali"]);
        s.clients.get_mut("acik").unwrap().online = true;
        assert_eq!(s.auto_wake_targets(), ["kapali"]);
        s.set_client_settings("kapali", BilgisayarAyari::default());
        assert!(s.auto_wake_targets().is_empty());
        drop(s);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn same_mac_records_are_merged() {
        let dir = std::env::temp_dir().join(format!("kilitx-birlestir-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let sh = Shared::for_test(dir.join("yonetim.json"));
        let mut s = lock(&sh);
        let known = |macs: &[&str]| KnownClient {
            hostname: "pc".into(),
            nics: macs.iter().map(|m| NetIface { mac: (*m).into(), ..Default::default() }).collect(),
            ..Default::default()
        };
        let (wired, wifi, random) = ("00:1A:2B:3C:4D:5E", "00:1A:2B:3C:4D:5F", "DA:A1:19:00:00:01");
        s.data.known.insert("yeni".into(), known(&[wired, wifi, random]));
        s.data.known.insert("hesap".into(), known(&["00:1a:2b:3c:4d:5e"]));
        s.data.known.insert("kurulum".into(), known(&[wifi]));
        // Yalnızca rastgele (yerel atanmış) adres ortak: başka bilgisayar sayılır.
        s.data.known.insert("rastgele".into(), known(&[random]));
        s.data.known.insert("baska".into(), known(&["00:1A:2B:00:00:01"]));
        // Çevrimiçi kayda dokunulmaz.
        s.data.known.insert("acik".into(), known(&[wired]));
        s.clients.insert(
            "acik".into(),
            ClientConn {
                id: "acik".into(),
                hostname: "pc".into(),
                ip: String::new(),
                os: String::new(),
                version: String::new(),
                group: String::new(),
                file_port: 0,
                locked: false,
                unlocked_by: None,
                online: true,
                tx: None,
                conn_no: 0,
                ext: ClientExt::default(),
            },
        );
        s.data.client_names.insert("hesap".into(), "Tahta 10-A".into());
        s.data.client_groups.insert("kurulum".into(), "10-A".into());
        let ozel = kilitx_common::models::BilgisayarAyari { lock_on_start: Some(false), ..Default::default() };
        s.set_client_settings("hesap", ozel.clone());
        assert_eq!(s.merge_same_machine("yok"), None);
        assert_eq!(s.merge_same_machine("yeni").as_deref(), Some("Tahta 10-A"));
        assert_eq!(s.data.known.keys().collect::<Vec<_>>(), ["acik", "baska", "rastgele", "yeni"]);
        assert_eq!((s.data.client_names["yeni"].as_str(), s.data.client_groups["yeni"].as_str()), ("Tahta 10-A", "10-A"));
        assert_eq!(s.data.client_settings.get("yeni"), Some(&ozel));
        assert!(!s.data.client_settings.contains_key("hesap"));
        assert_eq!(s.merge_same_machine("yeni"), None);
        drop(s);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
