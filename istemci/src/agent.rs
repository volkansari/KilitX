//! İstemci ajanı: arka planda çalışır, sunucuya bağlanır, kilit ekranını yönetir,
//! dosya alır, zamanlanmış görevleri ve engellenen programları uygular.

use std::io::{BufRead, BufReader, Write};
use std::net::{IpAddr, Shutdown, TcpListener, TcpStream};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::{mpsc, Arc, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant};

use chrono::{Local, NaiveDate, Timelike};
use kilitx_common::models::{ClientBundle, IdleAction, KeyKind, PopupSize, Settings};
use kilitx_common::net::{connect, read_frame, write_frame};
use kilitx_common::protocol::{ClientInfo, SealedKeys, ToClient, ToServer, PROTOCOL_V2};
use kilitx_common::release;
use kilitx_common::tr;
use kilitx_common::transfer::{self, SecretFn};
use kilitx_common::util::{countdown, incoming_dir, open_path, user_dir};
use kilitx_common::{discovery, CLIENT_FILE_PORT, LOCAL_CTRL_PORT, SERVER_PORT, VERSION};
use sysinfo::System;

use crate::config::ClientConfig;
use crate::geri_sayim;
use crate::ipc::{CountdownCmd, CountdownState, CtrlReq, CtrlResp, LockIn, LockMedia, LockOut, LockScreenData, PopupData};
use crate::platform;
use crate::servis::{self, Machine, SvcReq, SvcResp};

mod bulut;
mod oynat;

/// Ekrandaki tam ekran mesaj penceresi.
struct LargeMessage {
    child: Child,
    title: String,
    body: String,
    /// Kendiliğinden kapanacağı an
    until: Instant,
}

pub struct Agent {
    cfg: ClientConfig,
    hostname: String,
    locked: bool,
    locked_since: Instant,
    unlocked_by: Option<String>,
    usb_unlocked_hash: Option<String>,
    /// Kilitlenirken takılı olan USB anahtar: çıkarılıp yeniden takılmadan kilidi açmaz (yoksa ders
    /// bitimindeki kilit, takılı unutulan bellekle hemen geri açılırdı).
    usb_stale_hash: Option<String>,
    to_server: Option<mpsc::Sender<ToServer>>,
    server_ip: Option<IpAddr>,
    lock_child: Option<(Child, ChildStdin)>,
    last_spawn: Option<Instant>,
    /// Kilit ekranının yönetime bildirilen açılma hatası (iki saniyede bir denenir, aynı hata bir kez yazılır)
    lock_error: Option<String>,
    /// Ders sayacı penceresi (kilit açıkken)
    timer_child: Option<(Child, ChildStdin)>,
    last_timer_spawn: Option<Instant>,
    /// Geriye sayan süre sayacı, penceresi (kilit açıkken) ve kaçıncı sayaç olduğu
    countdown: Option<geri_sayim::Running>,
    countdown_child: Option<(Child, ChildStdin)>,
    countdown_gen: u64,
    /// Kilit açıkken gösterilen tam ekran mesaj (ör. öğrenci çağrısı)
    large_msg: Option<LargeMessage>,
    last_minute: Option<(NaiveDate, u32)>,
    idle_action_done: bool,
    tm_disabled: bool,
    desktop_fps: u8,
    last_desktop_frame: Option<Instant>,
    /// Drive eşitlemesi çalışıyor / bitince yeniden çalışmalı
    drive_running: bool,
    drive_again: bool,
    media_running: bool,
    media_again: bool,
    /// Bu oturumda yönetimden ilk paket (Welcome) geldi mi (panel sürümü ancak o zaman bilinir)
    welcomed: bool,
    /// 1.6+ ekran görüntüsü akışı: (aralık ms, en büyük genişlik, JPEG kalitesi); aralık 0 = kapalı
    screen: (u32, u32, u8),
    screen_gen: u64,
    /// KilitX servisinin durumu (çalışmıyorsa None)
    svc: Option<SvcInfo>,
    /// Yönetime son gönderilen istemci bilgisi (değişince yeniden gönderilir)
    info_sent: Option<ClientInfo>,
    /// Son mobil anahtar teklifi: (paket sürümü, zaman)
    offer_sent: Option<(String, Instant)>,
    /// Son sınıf Drive hesabı teklifi: (paket sürümü, zaman)
    drive_offer_sent: Option<(String, Instant)>,
    /// Servisin doğrudan eşitlediği klasörün son durumu (değişince yerel kopya güncellenir)
    direct_seen: Option<kilitx_common::models::DriveFolderSync>,
    updating: bool,
    /// Açılışta kilitlenecekti ama kilidi açacak bir anahtar yoktu: anahtar gelince kilitlenir.
    start_lock_pending: bool,
    /// Kilit ekranına son bildirilen sınav durumu (değişince kilit ekranı yenilenir)
    exam_shown: Option<crate::ipc::LockExam>,
    /// Kilitlenmesine yol açılan son sınav oturumu (sınav kimliği, gün): aynı oturum için yeniden kilitlenmez
    exam_locked: Option<(u64, NaiveDate)>,
    /// Fiziksel ağ kartları (Wake on LAN/WLAN için panele bildirilir)
    nics: Vec<kilitx_common::wol::NetIface>,
    /// Telefonlardan gelen, doğrulanmış yönetici değişiklikleri (kimlik sırasıyla); panelin henüz
    /// uygulamadıkları (`bulut.son` sonrası) paketin üzerine işlenir.
    cloud_ops: std::collections::BTreeMap<String, kilitx_common::bulut::Islem>,
    /// Süren müzik / video oynatma (indirme dahil) ve sayacı
    oynatma: Option<oynat::Oynatma>,
    oynatma_gen: u64,
    /// Servisteki ortak bilgisayar kaydı (henüz alınmadıysa None)
    machine: Option<Machine>,
    /// Kurulumda verilen bilgisayar adı ve yanıtın kimliği (panele bildirilir)
    setup: (String, String),
    /// Komut satırında verilen grup: ortak kayıttakinin yerine geçer.
    cli_group: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
struct SvcInfo {
    rev: String,
    keys: usize,
    /// Servisin korumalı klasöründeki USB anahtar özetleri
    usb: Vec<String>,
    /// Servisteki sınıf Drive hesabının sürümü (yoksa boş)
    drive_rev: String,
    /// Servisin kalıcı açık anahtarı (uzaktan kaldırma için panele bildirilir)
    service_pub: Vec<u8>,
    /// Servisin ağ kartlarında uyandırmayı açma sonucu
    wake: String,
    /// Kurulu eklentiler (`None`: servis eklentileri bilmiyor)
    eklentiler: Option<Vec<kilitx_common::eklenti::Kurulu>>,
    /// Oturum açabilen hesaplar ve otomatik giriş ayarı (`None`: servis bunu bilmiyor)
    otomatik: Option<kilitx_common::otomatik_giris::Durum>,
    /// Kurulu uygulamalar (`None`: servis bunu bilmiyor ya da liste hazır değil)
    uygulamalar: Option<Vec<kilitx_common::uygulama::Uygulama>>,
    /// Uzak terminal (`None`: servis bunu bilmiyor)
    terminal: Option<kilitx_common::terminal::Bilgi>,
    /// Servis panelden eklenti kurmayı biliyor
    yerel_kurulum: bool,
}

type AgentRef = Arc<Mutex<Agent>>;

fn lock(a: &AgentRef) -> MutexGuard<'_, Agent> {
    a.lock().unwrap_or_else(|e| e.into_inner())
}

impl Agent {
    fn settings(&self) -> Settings {
        self.cfg.settings()
    }

    fn send(&self, msg: ToServer) {
        if let Some(tx) = &self.to_server {
            let _ = tx.send(msg);
        }
    }

    /// Zili ayarda seçilen melodiyle çalar. `ders`: zilin ait olduğu dersin sırası (derse özel melodi için).
    fn ring(&self, kind: &'static str, z: kilitx_common::zil::Zil, ders: Option<usize>) {
        let s = self.settings();
        kilitx_common::bell::play(kind, &s, s.lesson_melody(z, ders), &kilitx_common::util::zil_cache_dir());
    }

    fn log(&self, text: impl Into<String>) {
        let text = text.into();
        eprintln!("[kilitx-istemci] {text}");
        self.send(ToServer::Log(text));
    }

    fn set_locked(&mut self, me: &AgentRef, locked: bool, by: Option<String>) {
        if self.locked == locked {
            if locked {
                self.ensure_lock_ui(me);
            }
            return;
        }
        self.locked = locked;
        if locked {
            self.locked_since = Instant::now();
            self.unlocked_by = None;
            self.usb_stale_hash = self.usb_unlocked_hash.take();
            self.start_lock_pending = false;
            self.idle_action_done = false;
            self.last_spawn = None;
            self.lock_error = None;
            self.kill_timer();
            self.kill_countdown_ui();
            self.stop_play(tr!("Bilgisayar kilitlendi"));
            if self.settings().disable_task_manager {
                platform::set_task_manager(false);
                self.tm_disabled = true;
            }
            let msg = self.take_large_message();
            self.ensure_lock_ui(me);
            // Ekrandaki çağrı kalan süresince kilit ekranında sürer.
            if let Some((title, body, secs)) = msg {
                self.send_lock(&LockIn::AdminMessage { title, body, large_secs: Some(secs) });
            }
        } else {
            self.unlocked_by = by;
            self.kill_lock_ui();
            // Kilitliyken başlatılan sayaç pencerede sürer.
            if self.countdown.is_some() {
                self.open_countdown(me, false);
            }
            if self.tm_disabled {
                platform::set_task_manager(true);
                self.tm_disabled = false;
            }
        }
        let saved = self.unlocked_by.clone().map(crate::config::Unlocked::now);
        if self.cfg.unlocked != saved {
            self.cfg.unlocked = saved;
            self.cfg.save();
        }
        self.send(ToServer::Status { locked: self.locked, unlocked_by: self.unlocked_by.clone() });
    }

    /// Kilitlenirse açılabilir mi: yönetim paneline bağlı (panel / mobil kod), USB anahtar kayıtlı
    /// ya da servis çevrimdışı mobil kod anahtarlarını saklıyor.
    fn can_unlock_later(&self) -> bool {
        self.to_server.is_some()
            || self.offline_mobile()
            || !self.usb_keys().is_empty()
    }

    /// USB anahtarları: (SHA-256 özeti, öğretmen). Yönetimden gelen paket ve servisin korumalı
    /// klasörü (panelin imzalı paketi ya da kurulum paketi) birleştirilir.
    fn usb_keys(&self) -> Vec<(String, String)> {
        let mut v: Vec<(String, String)> = self
            .cfg
            .bundle
            .as_ref()
            .map(|b| {
                b.keys
                    .iter()
                    .filter_map(|k| match &k.kind {
                        KeyKind::Usb { token_hash, .. } => Some((token_hash.clone(), k.teacher.clone())),
                        _ => None,
                    })
                    .collect()
            })
            .unwrap_or_default();
        for h in self.svc.iter().flat_map(|s| s.usb.iter()) {
            if !v.iter().any(|(x, _)| x == h) {
                v.push((h.clone(), tr!("USB anahtar").into()));
            }
        }
        v
    }

    /// Açılışta ya da ders bitiminde anahtar olmadığı için ertelenen kilit, anahtar gelince (servis
    /// yanıt verince ya da panele bağlanınca) devreye girer.
    fn start_lock_if_keyed(&mut self, me: &AgentRef) {
        if self.start_lock_pending && self.has_unlock_key() {
            self.start_lock_pending = false;
            if !self.locked {
                self.log(tr!("Kilit açma anahtarı geldi, bilgisayar kilitlendi"));
                self.set_locked(me, true, None);
            }
        }
    }

    /// Kilit açma anahtarı tanımlı mı: servis çevrimdışı mobil anahtar saklıyor, USB anahtar kayıtlı
    /// ya da bağlı yönetim panelinde mobil anahtar var. Yoksa açılışta kilit devreye girmez.
    fn has_unlock_key(&self) -> bool {
        self.offline_mobile()
            || !self.usb_keys().is_empty()
            || (self.to_server.is_some() && self.cfg.bundle.as_ref().is_some_and(|b| b.mobile_unlock))
    }

    /// Yönetim bağlantısı olmadan mobil kod doğrulanabilir mi (servis anahtarları saklıyor)?
    fn offline_mobile(&self) -> bool {
        self.svc.as_ref().is_some_and(|s| s.keys > 0)
    }

    /// Bağlı yönetim paneli yeni mesajları (1.6+) anlıyor mu?
    fn panel_v2(&self) -> bool {
        self.welcomed
            && self.to_server.is_some()
            && self.cfg.bundle.as_ref().is_some_and(|b| release::at_least(&b.panel_version, PROTOCOL_V2))
    }

    /// Servisin bildirdiği otomatik giriş durumu (buluttaki bilgisayar durumuna da yazılır).
    fn svc_otomatik(&self) -> Option<kilitx_common::otomatik_giris::Durum> {
        self.svc.as_ref().and_then(|s| s.otomatik.clone())
    }

    /// Servisin bildirdiği kurulu uygulamalar.
    fn svc_uygulamalar(&self) -> Option<&Vec<kilitx_common::uygulama::Uygulama>> {
        self.svc.as_ref().and_then(|s| s.uygulamalar.as_ref())
    }

    fn client_info(&self) -> ClientInfo {
        ClientInfo {
            platform: release::platform(),
            service: self.svc.is_some(),
            mobile_keys: self.svc.as_ref().map_or(0, |s| s.keys),
            control_error: crate::input::unavailable(),
            service_pub: self.svc.as_ref().map(|s| s.service_pub.clone()).unwrap_or_default(),
            nics: self.nics.clone(),
            wake: self.svc.as_ref().map(|s| s.wake.clone()).unwrap_or_default(),
            oynatma: true,
            ffmpeg: crate::media_player::ffmpeg_available(),
            old_id: self.cfg.old_id.clone(),
            setup_name: self.setup.0.clone(),
            setup_id: self.setup.1.clone(),
            eklentiler: self.svc.as_ref().and_then(|s| s.eklentiler.clone()),
            yerel_eklentiler: crate::eklentiler::kurulular(),
            yerel_kurulum: self.svc.as_ref().is_some_and(|s| s.yerel_kurulum),
            otomatik_giris: self.svc_otomatik(),
            uygulamalar: self.svc_uygulamalar().cloned(),
            terminal: self.svc.as_ref().and_then(|s| s.terminal.clone()),
        }
    }

    /// İstemci bilgisi değiştiyse yönetime bildirir.
    fn send_info(&mut self) {
        if !self.panel_v2() {
            return;
        }
        let info = self.client_info();
        if self.info_sent.as_ref() != Some(&info) {
            self.send(ToServer::Info(info.clone()));
            self.info_sent = Some(info);
        }
    }

    fn lock_screen_data(&self) -> LockScreenData {
        let b = self.cfg.bundle.clone().unwrap_or_default();
        let media = if b.settings.show_media {
            let dir = kilitx_common::util::media_cache_dir();
            b.media
                .iter()
                .filter(|m| m.is_link() || crate::media_sync::is_ready(&dir, m))
                .map(|m| LockMedia {
                    // Linkte yol yerine adres: ffmpeg ikisini de `-i` ile açar.
                    path: if m.is_link() { m.url.clone().into() } else { crate::media_sync::local_path(&dir, m) },
                    kind: m.kind,
                    seconds: m.seconds,
                    sound: m.sound,
                    stream: m.is_link(),
                })
                .collect()
        } else {
            Vec::new()
        };
        LockScreenData {
            media,
            school: b.school,
            lessons: self.lessons(),
            exam: self.exam_now(),
            announcements: b.announcements,
            settings: b.settings,
            has_usb: !self.usb_keys().is_empty(),
            keys: b.keys,
            hostname: self.hostname.clone(),
            group: self.cfg.group.clone(),
            connected: self.to_server.is_some(),
            // Bağlıyken kodu yönetim, bağlı değilken servis doğrular.
            mobile_unlock: (self.to_server.is_some() && b.mobile_unlock) || self.offline_mobile(),
            qr: kilitx_common::tahta::TahtaQr::new(&self.hostname, &self.cfg.group, &self.cfg.id, &self.nics).uri(),
        }
    }

    fn send_lock(&mut self, msg: &LockIn) {
        let mut dead = false;
        if let Some((_, stdin)) = &mut self.lock_child {
            let line = serde_json::to_string(msg).unwrap_or_default();
            dead = writeln!(stdin, "{line}").and_then(|_| stdin.flush()).is_err();
        }
        if dead {
            self.kill_lock_ui();
        }
    }

    fn push_lock_state(&mut self) {
        let data = self.lock_screen_data();
        self.send_lock(&LockIn::State(Box::new(data)));
    }

    /// Kilit ekranı çalışmıyorsa başlatır (kapatılırsa yeniden açar).
    fn ensure_lock_ui(&mut self, me: &AgentRef) {
        if let Some((child, _)) = &mut self.lock_child {
            if matches!(child.try_wait(), Ok(None)) {
                return;
            }
            self.lock_child = None;
        }
        if self.last_spawn.is_some_and(|t| t.elapsed() < Duration::from_secs(2)) {
            return;
        }
        self.last_spawn = Some(Instant::now());
        let exe = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("kilitx-istemci"));
        match Command::new(exe).arg("lock-ui").stdin(Stdio::piped()).stdout(Stdio::piped()).spawn() {
            Ok(mut child) => {
                let stdin = child.stdin.take();
                let stdout = child.stdout.take();
                if let (Some(stdin), Some(stdout)) = (stdin, stdout) {
                    let me2 = me.clone();
                    thread::spawn(move || read_lock_ui(me2, stdout));
                    self.lock_child = Some((child, stdin));
                    self.push_lock_state();
                    self.push_countdown();
                } else {
                    let _ = child.kill();
                }
            }
            Err(e) => eprintln!("Kilit ekranı başlatılamadı: {e}"),
        }
    }

    fn kill_lock_ui(&mut self) {
        if let Some((mut child, _)) = self.lock_child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }

    /// Bugünün ders saatleri; sınav varsa sınavla çakışan derslerin yerine sınav saatleri geçer.
    fn lessons(&self) -> Vec<kilitx_common::models::Lesson> {
        let gun = kilitx_common::models::today_number();
        self.cfg
            .bundle
            .as_ref()
            .map(|b| {
                let lessons = kilitx_common::models::lessons_on(&b.lessons, &b.day_lessons, gun);
                kilitx_common::sinav::effective_lessons(lessons, &b.exams, Local::now().date_naive())
            })
            .unwrap_or_default()
    }

    /// Dersin bugünkü ders programındaki sırası. Sınav saatleri programda yoktur (`None`): sınav günü kalan
    /// derslerin numarası kaymaz.
    fn lesson_index(&self, ders: &kilitx_common::models::Lesson) -> Option<usize> {
        let b = self.cfg.bundle.as_ref()?;
        let gun = kilitx_common::models::today_number();
        kilitx_common::models::lessons_on(&b.lessons, &b.day_lessons, gun).iter().position(|l| l == ders)
    }

    /// Şu an bu bilgisayarda süren (ya da durdurulmuş) sınav; yoksa az önce biten sınav ("Sınavınız bitti").
    fn exam_now(&self) -> Option<crate::ipc::LockExam> {
        let b = self.cfg.bundle.as_ref()?;
        let now = Local::now().naive_local();
        if let Some((e, a)) = kilitx_common::sinav::current(&b.exams, now) {
            return Some(crate::ipc::LockExam {
                id: e.id,
                title: e.title.clone(),
                end: a.end,
                paused_remaining: (a.phase == kilitx_common::sinav::Phase::Paused).then_some(a.remaining),
                finished: false,
            });
        }
        let e = kilitx_common::sinav::just_finished(&b.exams, now)?;
        Some(crate::ipc::LockExam { id: e.id, title: e.title.clone(), end: e.ended_at(now)?, paused_remaining: None, finished: true })
    }

    /// Sınav başlayınca bilgisayarı kilitler (kilit ekranında "Sınav Saati" görünür), durumu değişince
    /// kilit ekranını yeniler. Kilit sınav sonunda açılmaz; öğretmen her zamanki gibi açar.
    fn update_exam(&mut self, me: &AgentRef) {
        let exam = self.exam_now();
        if let Some(x) = exam.as_ref().filter(|x| !x.finished) {
            let session = (x.id, Local::now().date_naive());
            if self.exam_locked != Some(session) {
                self.exam_locked = Some(session);
                if !self.locked {
                    if self.can_unlock_later() {
                        self.log(tr!("Sınav başladı, bilgisayar kilitlendi: {sinav}", sinav = x.title));
                        self.set_locked(me, true, None);
                    } else {
                        self.log(tr!("Sınav başladı, ancak kilit açma anahtarı ve yönetim bağlantısı olmadığı için kilitlenmedi"));
                    }
                }
            }
        }
        if exam != self.exam_shown {
            let was_running = self.exam_shown.as_ref().filter(|x| !x.finished);
            if let Some(x) = was_running.filter(|_| exam.as_ref().is_none_or(|n| n.finished)) {
                self.log(tr!("Sınav bitti: {sinav}", sinav = x.title));
            }
            self.exam_shown = exam;
            self.push_lock_state();
            self.push_timer_lessons();
        }
    }

    /// Ders sayacı penceresini gerektiğinde açar, gerekmiyorsa kapatır:
    /// kilit açık, ayar açık ve şu an ders ya da teneffüs ise gösterilir.
    fn update_timer(&mut self) {
        let lessons = self.lessons();
        let want = !self.locked
            && !self.video_fullscreen()
            && self.settings().show_lesson_timer
            && countdown(&lessons, kilitx_common::util::now_secs()).is_some();
        if !want {
            self.kill_timer();
            return;
        }
        if let Some((child, _)) = &mut self.timer_child {
            if matches!(child.try_wait(), Ok(None)) {
                return;
            }
            self.timer_child = None;
        }
        // Kapatılırsa (ör. Alt+F4) bir süre sonra yeniden açılır.
        if self.last_timer_spawn.is_some_and(|t| t.elapsed() < Duration::from_secs(30)) {
            return;
        }
        self.last_timer_spawn = Some(Instant::now());
        let exe = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("kilitx-istemci"));
        match Command::new(exe).arg("sayac").stdin(Stdio::piped()).stdout(Stdio::null()).spawn() {
            Ok(mut child) => match child.stdin.take() {
                Some(stdin) => {
                    self.timer_child = Some((child, stdin));
                    self.push_timer_lessons();
                }
                None => {
                    let _ = child.kill();
                }
            },
            Err(e) => eprintln!("Ders sayacı başlatılamadı: {e}"),
        }
    }

    fn push_timer_lessons(&mut self) {
        let line = serde_json::to_string(&self.lessons()).unwrap_or_default();
        let mut dead = false;
        if let Some((_, stdin)) = &mut self.timer_child {
            dead = writeln!(stdin, "{line}").and_then(|_| stdin.flush()).is_err();
        }
        if dead {
            self.kill_timer();
        }
    }

    fn kill_timer(&mut self) {
        if let Some((mut child, _)) = self.timer_child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
        // Kilit açılınca sayaç beklemeden gelsin.
        self.last_timer_spawn = None;
    }

    /// Süre sayacı penceresini (ya da bitiş animasyonunu) açar; zaten açıksa yenisi öne gelir.
    fn open_countdown(&mut self, me: &AgentRef, finished: bool) {
        self.kill_countdown_ui();
        let exe = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("kilitx-istemci"));
        let mut cmd = Command::new(exe);
        cmd.arg("geri-sayim");
        if finished {
            cmd.arg("bitti");
        }
        match cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).spawn() {
            Ok(mut child) => {
                if let (Some(stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) {
                    let me = me.clone();
                    thread::spawn(move || {
                        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                            if let Ok(cmd) = serde_json::from_str::<CountdownCmd>(&line) {
                                countdown_cmd(&me, cmd);
                            }
                        }
                    });
                    self.countdown_child = Some((child, stdin));
                    self.push_countdown();
                }
            }
            Err(e) => eprintln!("[kilitx-istemci] Süre sayacı başlatılamadı: {e}"),
        }
    }

    /// Sayacın durumunu açık olan ekrana (kilit ekranı ya da pencere) bildirir.
    fn push_countdown(&mut self) {
        let state = self.countdown.map(CountdownState::from);
        self.send_lock(&LockIn::Countdown(state));
        let line = serde_json::to_string(&state).unwrap_or_default();
        // Kullanıcı pencereyi kapattıysa yazılamaz; süreç kaydı temizlenir.
        if self.countdown_child.as_mut().is_some_and(|(_, stdin)| writeln!(stdin, "{line}").and_then(|_| stdin.flush()).is_err()) {
            self.kill_countdown_ui();
        }
    }

    fn kill_countdown_ui(&mut self) {
        if let Some((mut child, _)) = self.countdown_child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }

    /// Tam ekran mesaj penceresini açar; öncekinin yerine geçer (ikisi de öne gelmeye çalışırsa ekran titrer).
    fn open_large_message(&mut self, title: String, body: String, secs: u32) {
        self.take_large_message();
        let until = Instant::now() + Duration::from_secs(u64::from(secs));
        let data = PopupData { kind: "message".into(), title, body, size: Some(PopupSize::Full), require_approval: false, secs: Some(secs) };
        let exe = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("kilitx-istemci"));
        match Command::new(exe).arg("popup").stdin(Stdio::piped()).stdout(Stdio::null()).spawn() {
            Ok(mut child) => {
                if let Some(mut stdin) = child.stdin.take() {
                    let _ = stdin.write_all(serde_json::to_string(&data).unwrap_or_default().as_bytes());
                }
                self.large_msg = Some(LargeMessage { child, title: data.title, body: data.body, until });
            }
            Err(e) => eprintln!("Mesaj penceresi açılamadı: {e}"),
        }
    }

    /// Tam ekran mesaj penceresini kapatır. Hâlâ ekrandaysa başlığı, metni ve kalan süresi (saniye) döner.
    fn take_large_message(&mut self) -> Option<(String, String, u32)> {
        let mut m = self.large_msg.take()?;
        let open = matches!(m.child.try_wait(), Ok(None));
        let _ = m.child.kill();
        let _ = m.child.wait();
        let left = m.until.saturating_duration_since(Instant::now()).as_secs() as u32;
        (open && left > 0).then_some((m.title, m.body, left))
    }

    fn apply_bundle(&mut self, mut b: ClientBundle) {
        b.drop_shared_cloud();
        if !b.group.is_empty() {
            self.cfg.group = b.group.clone();
        }
        match b.bulut.as_ref().map(|c| c.son.clone()) {
            Some(son) => {
                // Panelin uyguladıkları pakette zaten var; kalanlar üzerine işlenir.
                self.cloud_ops.retain(|id, _| *id > son);
                for op in self.cloud_ops.values() {
                    kilitx_common::bulut::apply_to_bundle(&mut b, &self.cfg.id, op);
                }
            }
            None => self.cloud_ops.clear(),
        }
        kilitx_common::i18n::set_language(&b.settings.dil);
        kilitx_common::util::set_user_folder(&b.settings.user_folder);
        self.cfg.bundle = Some(b);
        self.cfg.save();
        self.push_lock_state();
        self.push_timer_lessons();
    }
}

/// Süre sayacını başlatır ya da durdurur.
fn countdown_cmd(me: &AgentRef, cmd: CountdownCmd) {
    let mut a = lock(me);
    a.countdown_gen += 1;
    a.countdown = match cmd {
        CountdownCmd::Start { secs } => {
            let running = geri_sayim::Running::start(secs);
            let (me, gen) = (me.clone(), a.countdown_gen);
            thread::spawn(move || wait_countdown(&me, running, gen));
            Some(running)
        }
        CountdownCmd::Stop => None,
    };
    a.push_countdown();
}

/// Süre dolunca sesi çalar ve bitiş animasyonunu gösterir. Sayaç durdurulduysa ya da yenisi başladıysa bırakır.
fn wait_countdown(me: &AgentRef, running: geri_sayim::Running, gen: u64) {
    loop {
        let left = running.remaining();
        if left.is_zero() {
            break;
        }
        thread::sleep(left.min(Duration::from_millis(500)));
        if lock(me).countdown_gen != gen {
            return;
        }
    }
    let mut a = lock(me);
    if a.countdown_gen != gen {
        return;
    }
    a.countdown = None;
    kilitx_common::bell::play_alarm();
    if a.locked {
        a.push_countdown();
        a.send_lock(&LockIn::CountdownFinished);
    } else {
        a.open_countdown(me, true);
    }
}

/// Bilgisayarın KilitX'te görünen adı: panelden verilen ad, yoksa sistemin adı.
fn display_name(name: &str) -> String {
    let name = kilitx_common::protocol::clean_name(name);
    if name.is_empty() {
        platform::hostname()
    } else {
        name
    }
}

fn read_lock_ui(me: AgentRef, stdout: ChildStdout) {
    for line in BufReader::new(stdout).lines() {
        let Ok(line) = line else { break };
        match serde_json::from_str::<LockOut>(&line) {
            Ok(LockOut::MobileCode { code }) => {
                let mut a = lock(&me);
                if a.to_server.is_some() {
                    a.send(ToServer::MobileCode { code });
                } else if a.offline_mobile() {
                    drop(a);
                    let me = me.clone();
                    thread::spawn(move || verify_offline(me, code));
                } else {
                    a.send_lock(&LockIn::CodeRejected {
                        message: tr!("Yönetim bağlantısı yok ve bu bilgisayarda çevrimdışı mobil kod anahtarı yok.").into(),
                    });
                }
            }
            Ok(LockOut::Countdown(cmd)) => countdown_cmd(&me, cmd),
            Ok(LockOut::Failed { error }) => {
                let mut a = lock(&me);
                if a.locked && a.lock_error.as_ref() != Some(&error) {
                    a.log(tr!("⚠ Kilit ekranı açılamadı, ekran kilitlenmedi. Ekran kartı sürücüsünü kurun. ({hata})", hata = error));
                    a.lock_error = Some(error);
                }
            }
            Err(_) => {}
        }
    }
}

/// Yönetime bağlı değilken girilen mobil kodu servis doğrular.
fn verify_offline(me: AgentRef, code: String) {
    let resp = servis::call(&SvcReq::MobileVerify { code });
    let mut a = lock(&me);
    let message = match resp {
        Ok(SvcResp::Verified { teacher: Some(t), .. }) => {
            if a.locked {
                let by = tr!("{ogretmen} (mobil kod, çevrimdışı)", ogretmen = t);
                a.set_locked(&me, false, Some(by.clone()));
                a.log(tr!("Kilit açıldı: {kim}", kim = by));
            }
            return;
        }
        Ok(SvcResp::Verified { message, .. }) => message,
        Ok(_) => tr!("Beklenmeyen servis yanıtı").to_string(),
        Err(e) => e,
    };
    a.send_lock(&LockIn::CodeRejected { message });
}

/// Kimlik, ad ve grubu bilgisayarın servisteki ortak kaydıyla eşitler: hangi kullanıcı hesabı açık olursa
/// olsun bilgisayar panelde aynı kayıtla görünür. Önce ortak kayıt alınır, sonra panelin değişiklikleri yazılır.
/// Servis yoksa ya da eskiyse hesabın kendi kaydı kullanılır.
fn sync_machine(me: &AgentRef) {
    // Aynı anda iki eşitleme eski adı yenisinin üzerine yazmasın.
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let (own, update) = {
        let a = lock(me);
        let own = a.cfg.machine();
        if a.machine.as_ref() == Some(&own) {
            return;
        }
        (own, a.machine.is_some())
    };
    let Ok(SvcResp::Machine(m)) = servis::call(&SvcReq::Machine { own, update }) else { return };
    let mut a = lock(me);
    a.machine = Some(m.clone());
    if update {
        return;
    }
    let before = a.cfg.machine();
    let id_changed = a.cfg.adopt(&m);
    if let Some(g) = a.cli_group.take() {
        a.cfg.group = g;
    }
    if a.cfg.machine() == before {
        return;
    }
    a.cfg.save();
    a.hostname = display_name(&a.cfg.name);
    a.push_lock_state();
    if id_changed {
        // Panele eski kimlikle bağlanıldıysa bağlantı kapanır ve yenisiyle kurulur.
        a.to_server = None;
    }
}

/// Kurulumda verilen adı bir kez uygular; panel de aynı yanıtı bir kez uygular. Sonradan panelden verilen ad
/// geçerli kalır (hangi yanıtın uygulandığı ortak kayıttadır: başka hesapla girişte yeniden uygulanmaz).
fn apply_setup_name(me: &AgentRef) {
    let Some(k) = kilitx_common::kurulum::load_kurulum().filter(|k| !k.name.is_empty() && !k.name_id.is_empty()) else { return };
    {
        let mut a = lock(me);
        if a.machine.is_none() && servis::installed() {
            return;
        }
        a.setup = (k.name.clone(), k.name_id.clone());
        if a.cfg.setup_id != k.name_id {
            a.cfg.name = kilitx_common::protocol::clean_name(&k.name);
            a.cfg.setup_id = k.name_id;
            a.cfg.save();
            a.hostname = display_name(&a.cfg.name);
            a.push_lock_state();
            a.send(ToServer::Name(a.hostname.clone()));
        }
        a.send_info();
    }
    sync_machine(me);
}

/// KilitX servisinin durumunu yeniler; değiştiyse kilit ekranını ve yönetimi bilgilendirir.
fn refresh_service(me: &AgentRef) {
    let st = match servis::call(&SvcReq::Status) {
        Ok(SvcResp::Status { mobile_rev, mobile_keys, usb, drive_rev, service_pub, wake, eklentiler, otomatik_giris, uygulamalar, terminal, yerel_kurulum, .. }) => {
            Some(SvcInfo { rev: mobile_rev, keys: mobile_keys, usb, drive_rev, service_pub, wake, eklentiler, otomatik: otomatik_giris, uygulamalar, terminal, yerel_kurulum })
        }
        _ => None,
    };
    {
        let mut a = lock(me);
        if a.svc != st {
            a.svc = st;
            a.push_lock_state();
            a.start_lock_if_keyed(me);
        }
        a.send_info();
    }
    maybe_offer_keys(me);
    maybe_offer_drive(me);
}

/// Servisteki sınıf Drive hesabı paneldekinden farklıysa servis panelden şifreli yetkiyi ister.
/// Panel bu özelliği bilmiyorsa (`drive_rev` yok) teklif gönderilmez.
fn maybe_offer_drive(me: &AgentRef) {
    {
        let mut a = lock(me);
        if !a.panel_v2() {
            return;
        }
        let Some(rev) = a.cfg.bundle.as_ref().and_then(|b| b.drive_rev.clone()) else { return };
        match &a.svc {
            Some(s) if s.drive_rev != rev => {}
            _ => return,
        }
        if a.drive_offer_sent.as_ref().is_some_and(|(r, t)| *r == rev && t.elapsed() < Duration::from_secs(60)) {
            return;
        }
        a.drive_offer_sent = Some((rev, Instant::now()));
    }
    let me = me.clone();
    thread::spawn(move || match servis::call(&SvcReq::DriveOffer) {
        Ok(SvcResp::Offer(offer)) => lock(&me).send(ToServer::DriveOffer(offer)),
        Ok(SvcResp::Error(e)) | Err(e) => eprintln!("[kilitx-istemci] Drive teklifi alınamadı: {e}"),
        Ok(_) => {}
    });
}

fn install_drive_account(me: AgentRef, sealed: SealedKeys) {
    match servis::call(&SvcReq::DriveInstall(sealed)) {
        Ok(SvcResp::Ok) => {
            refresh_service(&me);
            lock(&me).log(tr!("☁ Sınıf Drive hesabı servise kaydedildi (doğrudan eşitleme)"));
        }
        Ok(SvcResp::Error(e)) | Err(e) => lock(&me).log(tr!("☁ Sınıf Drive hesabı servise kaydedilemedi: {hata}", hata = e)),
        Ok(_) => {}
    }
}

/// Servisin mobil anahtarları yönetimdekilerden farklıysa servis, yönetime imzalı bir teklif
/// gönderir; yönetim anahtarları yalnızca bu servisin açabileceği biçimde şifreleyip yollar.
fn maybe_offer_keys(me: &AgentRef) {
    {
        let mut a = lock(me);
        if !a.panel_v2() {
            return;
        }
        let rev = a.cfg.bundle.as_ref().map(|b| b.mobile_rev.clone()).unwrap_or_default();
        match &a.svc {
            Some(s) if s.rev != rev => {}
            _ => return,
        }
        if a.offer_sent.as_ref().is_some_and(|(r, t)| *r == rev && t.elapsed() < Duration::from_secs(60)) {
            return;
        }
        a.offer_sent = Some((rev, Instant::now()));
    }
    let me = me.clone();
    thread::spawn(move || match servis::call(&SvcReq::MobileOffer) {
        Ok(SvcResp::Offer(offer)) => lock(&me).send(ToServer::MobileOffer(offer)),
        Ok(SvcResp::Error(e)) | Err(e) => eprintln!("[kilitx-istemci] Mobil anahtar teklifi alınamadı: {e}"),
        Ok(_) => {}
    });
}

fn install_mobile_keys(me: AgentRef, sealed: SealedKeys) {
    match servis::call(&SvcReq::MobileInstall(sealed)) {
        Ok(SvcResp::Ok) => {
            refresh_service(&me);
            let a = lock(&me);
            let n = a.svc.as_ref().map_or(0, |s| s.keys);
            a.log(tr!("📱 Çevrimdışı mobil kod anahtarları güncellendi ({n} anahtar)", n = n));
        }
        Ok(SvcResp::Error(e)) | Err(e) => lock(&me).log(tr!("📱 Mobil anahtarlar servise kaydedilemedi: {hata}", hata = e)),
        Ok(_) => {}
    }
}

/// Yönetimin istediği sürüme servis aracılığıyla güncellenir.
fn start_update(me: &AgentRef, version: String) {
    let job = {
        let mut a = lock(me);
        if a.updating {
            a.send(ToServer::UpdateStatus { done: true, ok: false, message: tr!("Güncelleme zaten sürüyor.").into() });
            return;
        }
        match (a.server_ip, a.cfg.bundle.as_ref()) {
            (Some(ip), Some(b)) => {
                let job = (ip.to_string(), b.lab_secret.clone());
                a.updating = true;
                // Yeni sürüm açıldığında kilit durumu korunsun (Windows'ta kurulum istemciyi kapatır).
                a.cfg.resume_locked = Some(a.locked);
                a.cfg.save();
                Some(job)
            }
            _ => None,
        }
    };
    let Some((server, secret)) = job else { return };
    let me = me.clone();
    thread::spawn(move || {
        let status = |done: bool, ok: bool, message: String| lock(&me).send(ToServer::UpdateStatus { done, ok, message });
        lock(&me).log(tr!("⬆ {surum} sürümüne güncelleniyor", surum = version));
        let (ok, message, restart) = servis::update(&server, &secret, &version, |m| status(false, true, m.to_string()));
        status(true, ok, message);
        {
            let mut a = lock(&me);
            a.updating = false;
            if !ok {
                a.cfg.resume_locked = None;
                a.cfg.save();
            }
        }
        if ok && restart {
            thread::sleep(Duration::from_secs(1));
            restart_self(&me);
        }
    });
}


/// Panelin eklenti komutunu servise iletir; sonuç ve ara durumlar panele `eklenti` adıyla bildirilir.
/// `istek`: (sunucu, laboratuvar anahtarı) -> servis isteği
fn start_eklenti(me: &AgentRef, eklenti: String, istek: impl FnOnce(String, String) -> SvcReq + Send + 'static) {
    let job = {
        let a = lock(me);
        match (a.server_ip, a.cfg.bundle.as_ref()) {
            (Some(ip), Some(b)) => Some((ip.to_string(), b.lab_secret.clone())),
            _ => None,
        }
    };
    let Some((server, secret)) = job else { return };
    let me = me.clone();
    thread::spawn(move || {
        let status = |done: bool, ok: bool, message: String| {
            lock(&me).send(ToServer::EklentiDurum { eklenti: eklenti.clone(), done, ok, message })
        };
        status(false, true, tr!("Başladı").into());
        let (ok, message) = servis::eklenti(istek(server, secret), |m| status(false, true, m.to_string()));
        lock(&me).log(format!("🧩 {message}"));
        status(true, ok, message);
        // Kurulu eklentiler değişti: panele hemen bildirilsin.
        refresh_service(&me);
    });
}
/// Ajanı (yeni kurulan) programla yeniden başlatır.
fn restart_self(me: &AgentRef) {
    {
        let mut a = lock(me);
        a.kill_lock_ui();
        a.kill_timer();
        a.kill_countdown_ui();
        a.take_large_message();
        a.stop_play("");
    }
    crate::muzik::birak();
    crate::eklentiler::birak();
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        // Paket güncellenince çalışan dosya silinmiş görünür; kurulu yol tercih edilir.
        let installed = PathBuf::from("/usr/bin/kilitx-istemci");
        let exe = if installed.exists() { installed } else { std::env::current_exe().unwrap_or_default() };
        let err = Command::new(exe).args(std::env::args_os().skip(1)).exec();
        eprintln!("[kilitx-istemci] Yeniden başlatılamadı: {err}");
    }
    #[cfg(not(unix))]
    {
        let exe = std::env::current_exe().unwrap_or_default();
        if Command::new(exe).args(std::env::args_os().skip(1)).spawn().is_ok() {
            std::process::exit(0);
        }
    }
}

/// Yönetimin istediği aralıkla ekran görüntüsü gönderir (önizleme ve uzak masaüstü).
fn screen_loop(me: AgentRef) {
    /// Görüntü alınamayınca yeniden deneme aralığı (ms)
    const RETRY_MS: u32 = 2000;
    let mut last: Option<Instant> = None;
    let mut gen = 0;
    // Yönetime bildirilen ve süren hata
    let mut error: Option<String> = None;
    loop {
        let ((interval, max_width, quality), g) = {
            let a = lock(&me);
            (a.screen, a.screen_gen)
        };
        if g != gen {
            gen = g;
            last = None;
            error = None;
        }
        let wait = if error.is_some() { interval.max(RETRY_MS) } else { interval };
        if interval == 0 || last.is_some_and(|t| t.elapsed() < Duration::from_millis(wait as u64)) {
            thread::sleep(Duration::from_millis(30));
            continue;
        }
        last = Some(Instant::now());
        let frame = platform::capture_screen_rgba()
            .and_then(|(w, h, rgba)| platform::encode_jpeg(w, h, rgba, max_width, quality).map(|jpeg| (w, h, jpeg)));
        let mut a = lock(&me);
        if a.screen_gen != gen {
            continue;
        }
        match frame {
            Ok((width, height, jpeg)) => {
                error = None;
                a.send(ToServer::Screen { width, height, jpeg });
            }
            Err(e) => {
                if error.as_ref() != Some(&e) {
                    a.send(ToServer::DesktopError(e.clone()));
                }
                error = Some(e);
                // Windows'ta hata geçicidir (ör. yönetici onayı penceresi): görüntü gelene kadar denenir.
                // Diğerlerinde kalıcıdır (ör. Wayland), sürekli denenmez.
                if !cfg!(windows) {
                    a.screen.0 = 0;
                }
            }
        }
    }
}

/// Bildirim/mesaj penceresini ayrı süreçte açar.
fn spawn_popup(me: &AgentRef, data: PopupData, ack_id: Option<u64>) {
    let exe = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("kilitx-istemci"));
    let Ok(mut child) = Command::new(exe).arg("popup").stdin(Stdio::piped()).stdout(Stdio::piped()).spawn() else {
        return;
    };
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(serde_json::to_string(&data).unwrap_or_default().as_bytes());
    }
    let stdout = child.stdout.take();
    let me = me.clone();
    thread::spawn(move || {
        if let Some(out) = stdout {
            for line in BufReader::new(out).lines().map_while(Result::ok) {
                if line.trim() == "ACK" {
                    if let Some(id) = ack_id {
                        lock(&me).send(ToServer::NotificationAck { id });
                    }
                }
            }
        }
        let _ = child.wait();
    });
}

/// Bu programı verilen alt komutla başlatır (ör. istemci penceresi).
#[cfg_attr(target_os = "macos", allow(dead_code))]
fn spawn_self(arg: &str) {
    if let Ok(child) = std::env::current_exe().and_then(|exe| Command::new(exe).arg(arg).spawn()) {
        kilitx_common::util::reap(child);
    }
}

/// Bildirim alanı simgesinin üzerine gelince görünen metin.
#[cfg_attr(target_os = "macos", allow(dead_code))]
fn tooltip_text(me: &AgentRef) -> String {
    let a = lock(me);
    let conn = match a.server_ip {
        Some(ip) if a.to_server.is_some() => tr!("Yönetime bağlı ({ip})", ip = ip),
        _ => tr!("Yönetime bağlı değil").to_string(),
    };
    let group = a.cfg.bundle.as_ref().map(|b| b.group.clone()).filter(|g| !g.is_empty()).unwrap_or_else(|| a.cfg.group.clone());
    let mut t = format!("KilitX {VERSION}\n{conn}");
    if !group.is_empty() {
        t.push('\n');
        t.push_str(&tr!("Grup: {grup}", grup = group));
    }
    t
}

/// Yerel kontrol portunu alır; bu port aynı zamanda tek örnek kilididir. Port başka bir kullanıcının oturumundaki
/// ajandaysa, bu oturum ekrana geldiğinde ondan istenir. Bu oturumda zaten bir ajan çalışıyorsa `None`.
fn acquire() -> Option<TcpListener> {
    let session = crate::oturum::key();
    let mut silent = 0;
    loop {
        if crate::oturum::active() {
            if let Ok(l) = TcpListener::bind(("127.0.0.1", LOCAL_CTRL_PORT)) {
                return Some(l);
            }
            match ask_yield() {
                Some(r) if r.session == session => return None,
                Some(_) => silent = 0,
                // Yanıt yok: ajan o an kapanıyor olabilir; sürerse eski sürüm ya da başka bir programdır.
                None => silent += 1,
            }
            if silent >= 10 {
                return None;
            }
        }
        thread::sleep(Duration::from_millis(500));
    }
}

fn ask_yield() -> Option<CtrlResp> {
    let mut s = connect(&format!("127.0.0.1:{LOCAL_CTRL_PORT}"), LOCAL_CTRL_PORT, Duration::from_secs(2)).ok()?;
    let _ = s.set_read_timeout(Some(Duration::from_secs(5)));
    write_frame(&mut s, &CtrlReq::Yield).ok()?;
    read_frame(&mut s).ok()
}

/// Ekrandaki oturumun ajanına yer açar: bu ajan yeniden başlar ve kendi oturumu öne gelene kadar bekler.
fn yield_session(me: &AgentRef) {
    {
        let mut a = lock(me);
        if a.locked {
            // Kullanıcı değiştirip dönmek kilidi açmasın.
            a.cfg.resume_locked = Some(true);
            a.cfg.save();
        }
    }
    eprintln!("[kilitx-istemci] Başka bir oturum ekranda; bu oturumun istemcisi beklemeye geçiyor");
    restart_self(me);
}

pub fn run(server: Option<String>, group: Option<String>) {
    let Some(ctrl) = acquire() else {
        eprintln!("{}", tr!("KilitX istemcisi zaten çalışıyor."));
        return;
    };

    let mut cfg = ClientConfig::load();
    if let Some(s) = server {
        cfg.server = s;
    }
    let cli_group = group.clone();
    if let Some(g) = group {
        cfg.group = g;
    }
    cfg.save();
    kilitx_common::util::set_user_folder(&cfg.settings().user_folder);
    // Önceki çalıştırma çökmüşse Görev Yöneticisi kapalı kalmış olabilir.
    platform::set_task_manager(true);

    // Uzaktan güncellemeden sonra önceki kilit durumu sürer.
    let resume = cfg.resume_locked.take();
    if resume.is_some() {
        cfg.save();
    }
    let lock_on_start = cfg.starts_locked(resume);
    // Kilitli başlanacaksa set_locked adı siler.
    let now = crate::config::Unlocked::now(String::new());
    let unlocked_by = cfg.unlocked.as_ref().filter(|u| u.still(&now)).map(|u| u.by.clone());
    let hostname = display_name(&cfg.name);
    let me: AgentRef = Arc::new(Mutex::new(Agent {
        cfg,
        hostname,
        locked: false,
        locked_since: Instant::now(),
        unlocked_by,
        usb_unlocked_hash: None,
        usb_stale_hash: None,
        to_server: None,
        server_ip: None,
        lock_child: None,
        last_spawn: None,
        lock_error: None,
        timer_child: None,
        last_timer_spawn: None,
        countdown: None,
        countdown_child: None,
        countdown_gen: 0,
        large_msg: None,
        last_minute: None,
        idle_action_done: false,
        tm_disabled: false,
        desktop_fps: 0,
        last_desktop_frame: None,
        drive_running: false,
        drive_again: false,
        media_running: false,
        media_again: false,
        welcomed: false,
        screen: (0, 0, 0),
        screen_gen: 0,
        svc: None,
        info_sent: None,
        offer_sent: None,
        drive_offer_sent: None,
        direct_seen: None,
        updating: false,
        start_lock_pending: false,
        exam_shown: None,
        exam_locked: None,
        nics: Vec::new(),
        cloud_ops: Default::default(),
        oynatma: None,
        oynatma_gen: 0,
        machine: None,
        setup: Default::default(),
        cli_group,
    }));
    sync_machine(&me);
    apply_setup_name(&me);

    // Ağ kartları (MAC adresleri): panel bilgisayar kapalıyken uyandırabilsin.
    {
        let me = me.clone();
        // Açılışta kartlar adresini geç alabilir: ilk dakikalarda sık bakılır.
        let sik = Instant::now() + Duration::from_secs(5 * 60);
        thread::spawn(move || loop {
            let nics = crate::uyandirma::interfaces();
            {
                let mut a = lock(&me);
                if a.nics != nics {
                    a.nics = nics;
                    a.send_info();
                    // Kilit ekranındaki tahta QR kodu IP / MAC adresini içerir.
                    a.push_lock_state();
                }
            }
            thread::sleep(Duration::from_secs(if Instant::now() < sik { 30 } else { 600 }));
        });
    }
    if lock_on_start {
        // Servisin çevrimdışı mobil anahtarları kilit kararından önce bilinsin.
        refresh_service(&me);
        // Otomatik girişte oturum servisten önce açılabilir: kilit gecikmesin diye servis kısa süre beklenir.
        if servis::installed() {
            let until = Instant::now() + Duration::from_secs(20);
            while Instant::now() < until && lock(&me).svc.is_none() && !lock(&me).has_unlock_key() {
                thread::sleep(Duration::from_millis(500));
                refresh_service(&me);
            }
        }
        let mut a = lock(&me);
        if a.has_unlock_key() {
            a.set_locked(&me, true, None);
        } else {
            // Kilidi açacak anahtar yok: kilitlenirse bilgisayar yalnızca yönetim panelinden açılabilirdi.
            a.start_lock_pending = true;
            a.log(tr!("Kilit açma anahtarı tanımlı değil; açılışta kilitlenmedi"));
            drop(a);
            spawn_popup(
                &me,
                PopupData {
                    kind: "message".into(),
                    title: tr!("Kilit anahtarı tanımlı değil").into(),
                    body: tr!("Bu bilgisayar için kilit açma anahtarı tanımlı değil, bu yüzden kilit ekranı devreye girmedi.\n\n\
                           Yönetim panelinde Anahtarlar bölümünden bir mobil anahtar ya da USB anahtar oluşturun. \
                           Anahtar bu bilgisayara ulaşınca kilit kendiliğinden devreye girer.")
                        .into(),
                    size: None,
                    require_approval: false,
                    secs: None,
                },
                None,
            );
        }
    }

    // Yerel kontrol (KilitX penceresi için)
    {
        let me = me.clone();
        thread::spawn(move || {
            for stream in ctrl.incoming().flatten() {
                let me = me.clone();
                thread::spawn(move || handle_ctrl(me, stream));
            }
        });
    }

    // Dosya alma servisi
    {
        let m1 = me.clone();
        let secret: SecretFn = Arc::new(move || lock(&m1).cfg.bundle.as_ref().map(|b| b.lab_secret.clone()));
        let m2 = me.clone();
        let on_recv = Arc::new(move |path: PathBuf, sender: String| {
            let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            let locked = {
                let a = lock(&m2);
                a.log(tr!("📥 Dosya alındı: {dosya} ({gonderen})", dosya = name, gonderen = sender));
                a.locked
            };
            if !locked {
                spawn_popup(
                    &m2,
                    PopupData {
                        kind: "file".into(),
                        title: tr!("Dosya alındı").into(),
                        body: tr!(
                            "{gonderen} size bir dosya gönderdi:\n\n{dosya}\n\nKonum: {konum}",
                            gonderen = sender,
                            dosya = name,
                            konum = incoming_dir().display()
                        ),
                        size: None,
                        require_approval: false,
                        secs: None,
                    },
                    None,
                );
            }
        });
        if let Err(e) = transfer::serve_files(CLIENT_FILE_PORT, secret, Arc::new(incoming_dir), on_recv) {
            eprintln!("Dosya alma servisi başlatılamadı (port {CLIENT_FILE_PORT}): {e}");
        }
    }

    // Kilitliyken ses veren programlar: duraklatılır, durmazsa kapatılır.
    {
        let m1 = me.clone();
        let m2 = me.clone();
        crate::ses_kes::baslat(
            move || {
                let a = lock(&m1);
                a.locked && a.settings().stop_sound_on_lock
            },
            move |text| lock(&m2).log(text),
        );
    }

    // Sunucu bağlantısı
    {
        let me = me.clone();
        thread::spawn(move || net_loop(me));
    }
    // Telefonlardan doğrudan gelen komutlar (yönetim paneli kapalıyken de)
    bulut::start(&me);

    // Uyuyan bilgisayarda zil çalmaz; ekran koruyucu Windows'un oturum açma ekranını getirir.
    crate::guc::oturumda();
    // Eklenti klasöründeki uygulamalar (zilden önce / sonra çalışanlar dahil)
    {
        let (log_me, ayar_me, bilgi_me) = (me.clone(), me.clone(), me.clone());
        crate::eklentiler::baslat(
            Box::new(move |metin| lock(&log_me).log(metin)),
            // Panelden bu bilgisayarda kapatılan eklentiler (panel kapalıyken de son alınan ayar geçerlidir)
            move || lock(&ayar_me).cfg.bundle.as_ref().map(|b| b.ozel.kapali_eklentiler.clone()).unwrap_or_default(),
            move || lock(&bilgi_me).send_info(),
        );
    }

    // Bildirim alanı (sağ alt) simgesi: programın çalıştığı ve bağlantı durumu görünür.
    #[cfg(not(target_os = "macos"))]
    {
        use crate::tray::{Action, Tray};
        let (tip_me, lock_me, run_me) = (me.clone(), me.clone(), me.clone());
        crate::tray::start(Tray {
            tooltip: Box::new(move || tooltip_text(&tip_me)),
            can_lock: Box::new(move || {
                let a = lock(&lock_me);
                a.can_unlock_later() && !a.locked
            }),
            run: Box::new(move |action| match action {
                Action::Lock => lock_by_user(&run_me),
                Action::Files => open_path(&user_dir()),
                Action::Window => spawn_self("pencere"),
                Action::Countdown => {
                    let mut a = lock(&run_me);
                    if !a.locked {
                        a.open_countdown(&run_me, false);
                    }
                }
                Action::Status => {
                    let data = PopupData {
                        kind: "message".into(),
                        title: "KilitX".into(),
                        body: crate::pencere::about_text(),
                        size: None,
                        require_approval: false,
                        secs: None,
                    };
                    spawn_popup(&run_me, data, None);
                }
            }),
        });
    }

    // Ekran görüntüsü akışı ve KilitX servisi durumu
    {
        let me = me.clone();
        thread::spawn(move || screen_loop(me));
    }
    {
        let me = me.clone();
        thread::spawn(move || loop {
            refresh_service(&me);
            sync_machine(&me);
            apply_setup_name(&me);
            // Servisin doğrudan eşitlediği sınıf klasörü değiştiyse yerel kopyayı güncelle.
            let direct = crate::servis_drive::read_shared().and_then(|(l, _)| l.folder);
            let changed = {
                let mut a = lock(&me);
                let changed = a.direct_seen != direct;
                a.direct_seen = direct;
                changed
            };
            if changed {
                start_drive_sync(&me);
            }
            thread::sleep(Duration::from_secs(30));
        });
    }

    // Zamanlayıcı
    let mut sys = System::new();
    let mut counter: u64 = 0;
    loop {
        tick(&me, &mut sys, counter);
        // Drive klasörlerini 10 dakikada bir yeniden denetle (silinen/bozulan dosyalar geri gelsin).
        if counter % 600 == 599 {
            start_drive_sync(&me);
            start_media_sync(&me);
            start_bell_sync(&me);
            bulut::start_media(&me);
        }
        counter += 1;
        thread::sleep(Duration::from_secs(1));
    }
}

/// Drive klasörlerini arka planda eşitler. Çalışırken yeni paket gelirse bitince tekrar çalışır.
fn start_drive_sync(me: &AgentRef) {
    {
        let mut a = lock(me);
        if a.drive_running {
            a.drive_again = true;
            return;
        }
        // Sunucu yoksa da servisin doğrudan eşitlediği sınıf klasörü kopyalanır.
        if a.cfg.bundle.is_none() && crate::servis_drive::read_shared().is_none() {
            return;
        }
        a.drive_running = true;
    }
    let me = me.clone();
    thread::spawn(move || {
        let mut retries = 0;
        loop {
            let (server, secret, folders) = {
                let a = lock(&me);
                let b = a.cfg.bundle.as_ref();
                (
                    a.server_ip.filter(|_| b.is_some()).map(|ip| ip.to_string()),
                    b.map(|b| b.lab_secret.clone()).unwrap_or_default(),
                    b.map(|b| b.drive.clone()).unwrap_or_default(),
                )
            };
            let direct = crate::servis_drive::read_shared().and_then(|(l, dir)| l.folder.map(|f| (f, dir)));
            let res = crate::drive_sync::sync(server.as_deref(), &secret, &folders, direct.as_ref());
            let mut a = lock(&me);
            if !res.updated.is_empty() {
                a.log(tr!("☁ Drive: {n} dosya eşitlendi", n = res.updated.len()));
            }
            if res.removed > 0 {
                a.log(tr!("☁ Drive: {n} dosya kaldırıldı", n = res.removed));
            }
            if let Some(e) = res.errors.first() {
                a.log(tr!("☁ Drive eşitleme hatası ({n} dosya): {hata}", n = res.errors.len(), hata = e));
            }
            if !res.updated.is_empty() && !a.locked {
                let mut body: Vec<String> =
                    res.updated.iter().take(10).map(|(folder, name)| format!("• {folder} / {name}")).collect();
                if res.updated.len() > 10 {
                    body.push(tr!("… ve {n} dosya daha", n = res.updated.len() - 10));
                }
                body.push(format!("\n{}", tr!("Klasör: {klasor}", klasor = kilitx_common::util::drive_dir().display())));
                let data = PopupData {
                    kind: "message".into(),
                    title: tr!("Öğretmenden yeni dosyalar").into(),
                    body: body.join("\n"),
                    size: None,
                    require_approval: false,
                    secs: None,
                };
                drop(a);
                spawn_popup(&me, data, None);
                a = lock(&me);
            }
            if a.drive_again {
                a.drive_again = false;
                continue;
            }
            if !res.errors.is_empty() && retries < 3 {
                retries += 1;
                drop(a);
                thread::sleep(Duration::from_secs(30));
                continue;
            }
            a.drive_running = false;
            break;
        }
        // Erken çıkışta da bayrak temizlensin.
        lock(&me).drive_running = false;
    });
}

/// Bilgisayarı başındaki kişi kilitledi (bildirim alanı menüsü ya da KilitX penceresi); onay sorulmaz.
fn lock_by_user(me: &AgentRef) {
    let mut a = lock(me);
    // Açılamayacak bir kilide girilmesin: sunucu bağlantısı ya da USB anahtar gerekir.
    if a.can_unlock_later() && !a.locked {
        a.set_locked(me, true, None);
        a.log(tr!("🔒 Bilgisayar, istemciden kilitlendi"));
    }
}

fn handle_ctrl(me: AgentRef, mut stream: TcpStream) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let Ok(req) = read_frame::<_, CtrlReq>(&mut stream) else { return };
    if let CtrlReq::Lock = req {
        lock_by_user(&me);
    }
    let resp = {
        let a = lock(&me);
        CtrlResp {
            hostname: a.hostname.clone(),
            connected: a.to_server.is_some(),
            group: a.cfg.group.clone(),
            server: a.server_ip.map(|i| i.to_string()).unwrap_or_else(|| a.cfg.server.clone()),
            can_lock: a.can_unlock_later(),
            session: crate::oturum::key(),
        }
    };
    let _ = write_frame(&mut stream, &resp);
    if matches!(req, CtrlReq::Yield) && !crate::oturum::active() {
        yield_session(&me);
    }
}

/// Geniş arama (diğer IP gruplarını tek tek sorma) en fazla bu aralıkla yapılır.
const WIDE_SCAN_EVERY: Duration = Duration::from_secs(10 * 60);

/// Yönetim panelini ağda arar: önce yayın, kartların ağları ve son bilinen adres; bulunamazsa
/// (seyrek olarak) diğer IP grupları (bkz. `discovery`).
fn find_server(me: &AgentRef, next_wide: &mut Instant) -> Option<String> {
    let (local, last) = {
        let a = lock(me);
        let local: Vec<(std::net::Ipv4Addr, u8)> =
            a.nics.iter().filter_map(|n| Some((n.ipv4.parse().ok()?, n.prefix))).collect();
        (local, a.cfg.last_server.parse::<std::net::Ipv4Addr>().ok())
    };
    let mut targets: Vec<std::net::Ipv4Addr> = local.iter().filter_map(|(ip, p)| kilitx_common::wol::directed_broadcast(*ip, *p)).collect();
    targets.extend(last);
    if let Some(ip) = discovery::discover(Duration::from_secs(3), &targets) {
        return Some(ip.to_string());
    }
    if Instant::now() < *next_wide {
        return None;
    }
    *next_wide = Instant::now() + WIDE_SCAN_EVERY;
    let nets = discovery::wide_networks(&local);
    eprintln!("[kilitx-istemci] Yönetim paneli yerel ağda bulunamadı; diğer IP grupları taranıyor ({} ağ)", nets.len());
    let found = discovery::scan(&nets);
    if let Some(ip) = found {
        lock(me).log(tr!("Yönetim paneli başka bir IP grubunda bulundu: {ip}", ip = ip));
    }
    found.map(|ip| ip.to_string())
}

fn net_loop(me: AgentRef) {
    // Oturum servisten önce açılabilir: panele hesabın değil bilgisayarın kimliğiyle bağlanmak için kısa süre beklenir.
    if servis::installed() {
        let until = Instant::now() + Duration::from_secs(20);
        while lock(&me).machine.is_none() && Instant::now() < until {
            sync_machine(&me);
            thread::sleep(Duration::from_millis(500));
        }
        apply_setup_name(&me);
    }
    // İlk geniş arama biraz beklenir ve bilgisayarlar arasında dağıtılır (hepsi aynı anda taramasın).
    let spread = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.subsec_millis()).unwrap_or(0);
    let mut next_wide = Instant::now() + Duration::from_secs(20 + u64::from(spread % 60));
    loop {
        let server = lock(&me).cfg.server.clone();
        let found = server.trim().is_empty();
        let addr = if found {
            match find_server(&me, &mut next_wide) {
                Some(ip) => ip,
                None => {
                    thread::sleep(Duration::from_secs(3));
                    continue;
                }
            }
        } else {
            server.trim().to_string()
        };
        match connect(&addr, SERVER_PORT, Duration::from_secs(5)) {
            Ok(stream) => {
                eprintln!("[kilitx-istemci] Sunucuya bağlanıldı: {addr}");
                if found {
                    let mut a = lock(&me);
                    if a.cfg.last_server != addr {
                        a.cfg.last_server = addr.clone();
                        a.cfg.save();
                    }
                }
                let _ = session(&me, stream);
                let mut a = lock(&me);
                a.to_server = None;
                a.welcomed = false;
                a.info_sent = None;
                a.offer_sent = None;
                a.drive_offer_sent = None;
                a.screen = (0, 0, 0);
                a.screen_gen += 1;
                a.desktop_fps = 0;
                a.push_lock_state();
                eprintln!("[kilitx-istemci] Sunucu bağlantısı koptu");
            }
            Err(e) => eprintln!("[kilitx-istemci] Sunucuya bağlanılamadı ({addr}): {e}"),
        }
        thread::sleep(Duration::from_secs(3));
    }
}

fn session(me: &AgentRef, stream: TcpStream) -> std::io::Result<()> {
    stream.set_nodelay(true)?;
    stream.set_read_timeout(Some(Duration::from_secs(45)))?;
    let server_ip = stream.peer_addr()?.ip();
    let mut writer = stream.try_clone()?;
    let (tx, rx) = mpsc::channel::<ToServer>();
    {
        let mut a = lock(me);
        a.server_ip = Some(server_ip);
        a.welcomed = false;
        let hello = ToServer::Hello {
            id: a.cfg.id.clone(),
            hostname: a.hostname.clone(),
            os: platform::os_name(),
            version: VERSION.into(),
            file_port: CLIENT_FILE_PORT,
            group: a.cfg.group.clone(),
            locked: a.locked,
        };
        let _ = tx.send(hello);
        let _ = tx.send(ToServer::Status { locked: a.locked, unlocked_by: a.unlocked_by.clone() });
        a.to_server = Some(tx);
    }
    thread::spawn(move || {
        for m in rx {
            if write_frame(&mut writer, &m).is_err() {
                break;
            }
        }
        let _ = writer.shutdown(Shutdown::Both);
    });
    let mut reader = stream;
    loop {
        let msg: ToClient = read_frame(&mut reader)?;
        handle(me, msg);
    }
}

/// Kilit ekranı medyasını arka planda indirir; biten dosyalar kilit ekranına hemen gönderilir.
/// Çalışırken yeni paket gelirse bitince tekrar çalışır. Medya kapalıysa önbelleğe dokunulmaz
/// (yeniden açılınca dosyalar tekrar indirilmesin).
fn start_media_sync(me: &AgentRef) {
    // Listede YouTube linki varsa yt-dlp indirilir / günlük güncellenir (sunucuya bağlı olmasa da).
    let youtube = lock(me)
        .cfg
        .bundle
        .as_ref()
        .is_some_and(|b| b.settings.show_media && b.media.iter().any(|m| kilitx_common::models::is_youtube(&m.url)));
    if youtube {
        let me = me.clone();
        crate::youtube::ensure(move |text| lock(&me).log(text));
    }
    {
        let mut a = lock(me);
        if a.media_running {
            a.media_again = true;
            return;
        }
        let enabled = a.cfg.bundle.as_ref().is_some_and(|b| b.settings.show_media);
        if a.server_ip.is_none() || !enabled {
            return;
        }
        a.media_running = true;
    }
    let me = me.clone();
    thread::spawn(move || {
        let mut retries = 0;
        loop {
            let job = {
                let a = lock(&me);
                match (a.server_ip, a.cfg.bundle.as_ref()) {
                    (Some(ip), Some(b)) if b.settings.show_media => Some((ip.to_string(), b.lab_secret.clone(), b.media.clone())),
                    _ => None,
                }
            };
            let Some((server, secret, items)) = job else { break };
            let res = crate::media_sync::sync(&server, &secret, &items);
            let mut a = lock(&me);
            if res.downloaded > 0 || res.removed > 0 {
                a.log(tr!("🖼 Kilit ekranı medyası: {indirilen} indirildi, {silinen} silindi", indirilen = res.downloaded, silinen = res.removed));
                a.push_lock_state();
            }
            if let Some(e) = res.errors.first() {
                a.log(tr!("🖼 Medya indirme hatası ({n} dosya): {hata}", n = res.errors.len(), hata = e));
            }
            if a.media_again {
                a.media_again = false;
                continue;
            }
            if !res.errors.is_empty() && retries < 3 {
                retries += 1;
                drop(a);
                thread::sleep(Duration::from_secs(30));
                continue;
            }
            break;
        }
        lock(&me).media_running = false;
    });
}

/// Yüklenen zil melodilerini arka planda indirir. Hata olursa 10 dakikalık denetimde yeniden denenir.
fn start_bell_sync(me: &AgentRef) {
    static SYNC: Mutex<()> = Mutex::new(());
    let (server, secret, list) = {
        let a = lock(me);
        let (Some(ip), Some(b)) = (a.server_ip, a.cfg.bundle.as_ref()) else { return };
        (ip.to_string(), b.lab_secret.clone(), b.settings.melodies.clone())
    };
    let me = me.clone();
    thread::spawn(move || {
        let _one = SYNC.lock().unwrap_or_else(|e| e.into_inner());
        let dir = kilitx_common::util::zil_cache_dir();
        let (n, errors) = crate::zil_sync::sync(&dir, &server, kilitx_common::SERVER_FILE_PORT, &secret, &list);
        if n > 0 {
            lock(&me).log(tr!("🔔 {n} zil melodisi indirildi", n = n));
        }
        if let Some(e) = errors.first() {
            lock(&me).log(tr!("🔔 Zil melodisi indirilemedi: {hata}", hata = e));
        }
    });
}

fn handle(me: &AgentRef, msg: ToClient) {
    let mut a = lock(me);
    match msg {
        ToClient::Welcome { bundle } | ToClient::Bundle(bundle) => {
            if !a.welcomed {
                a.lock_error = None; // bağlantı yokken yazılan hata yönetime ulaşmadı
            }
            a.welcomed = true;
            a.apply_bundle(bundle);
            a.send_info();
            a.start_lock_if_keyed(me);
            drop(a);
            sync_machine(me);
            maybe_offer_keys(me);
            maybe_offer_drive(me);
            start_drive_sync(me);
            start_media_sync(me);
            start_bell_sync(me);
            bulut::start_media(me);
        }
        ToClient::Lock => a.set_locked(me, true, None),
        ToClient::Unlock => a.set_locked(me, false, Some(tr!("Yönetici").into())),
        ToClient::MobileCodeResult { ok, teacher, message } => {
            if ok && a.locked {
                let by = tr!("{ogretmen} (mobil kod)", ogretmen = teacher.unwrap_or_default());
                a.set_locked(me, false, Some(by.clone()));
                a.log(tr!("Kilit açıldı: {kim}", kim = by));
            } else if !ok {
                a.send_lock(&LockIn::CodeRejected { message });
            }
        }
        ToClient::Message { title, body } => show_message(me, a, title, body, None),
        ToClient::Power(p) => {
            a.log(tr!("{komut} komutu alındı", komut = p.label()));
            platform::power(p);
        }
        ToClient::Run(cmd) => {
            a.log(tr!("Çalıştırılıyor: {komut}", komut = cmd));
            platform::run_command(&cmd);
        }
        ToClient::SetGroup(g) => {
            a.cfg.group = g;
            a.cfg.save();
            a.push_lock_state();
            drop(a);
            sync_machine(me);
        }
        ToClient::SetName(n) => {
            let n = kilitx_common::protocol::clean_name(&n);
            if a.cfg.name != n {
                a.cfg.name = n;
                a.cfg.save();
            }
            let name = display_name(&a.cfg.name);
            if a.hostname != name {
                a.log(tr!("Bilgisayarın adı: {ad}", ad = name));
                a.hostname = name;
                a.push_lock_state();
            }
            a.send(ToServer::Name(a.hostname.clone()));
            drop(a);
            sync_machine(me);
        }
        // 1.19 ve öncesi paneller: dosya gönderilebilecek bilgisayarlar (artık kullanılmıyor)
        ToClient::Peers(_) => {}
        ToClient::Ping => a.send(ToServer::Pong),
        ToClient::StartDesktop { fps } => {
            a.desktop_fps = fps.clamp(1, 10);
            a.last_desktop_frame = None;
            a.log(tr!("Uzak masaüstü izleme başladı ({fps} FPS)", fps = a.desktop_fps));
        }
        ToClient::Bell => {
            a.log(tr!("🔔 Zil çalındı (yönetim panelinden)"));
            a.ring(kilitx_common::zil::EL, kilitx_common::zil::Zil::DersBitis, None);
        }
        ToClient::StopDesktop => {
            a.desktop_fps = 0;
            a.last_desktop_frame = None;
            a.log(tr!("Uzak masaüstü izleme durduruldu"));
        }
        ToClient::Screen { interval_ms, max_width, quality } => {
            a.screen = (interval_ms, max_width, quality);
            a.screen_gen += 1;
        }
        ToClient::Input(ev) => {
            drop(a);
            crate::input::send(ev);
        }
        ToClient::MobileKeys(sealed) => {
            drop(a);
            let me = me.clone();
            thread::spawn(move || install_mobile_keys(me, sealed));
        }
        ToClient::DriveCreds(sealed) => {
            drop(a);
            let me = me.clone();
            thread::spawn(move || install_drive_account(me, sealed));
        }
        ToClient::Uninstall { unix, sig } => {
            drop(a);
            let me = me.clone();
            // Servis imzayı doğrular ve kaldırmayı başlatır; sonuç panele bildirilir.
            thread::spawn(move || {
                let (ok, message) = match servis::call(&SvcReq::Uninstall { unix, sig }) {
                    Ok(SvcResp::Ok) => (true, tr!("KilitX bu bilgisayardan kaldırılıyor.").to_string()),
                    Ok(SvcResp::Error(e)) | Err(e) => (false, tr!("Kaldırılamadı: {hata}", hata = e)),
                    Ok(_) => (false, tr!("Kaldırılamadı: beklenmeyen servis yanıtı").to_string()),
                };
                let a = lock(&me);
                a.log(format!("🗑 {message}"));
                a.send(ToServer::UpdateStatus { done: true, ok, message });
            });
        }
        ToClient::Update { version } => {
            drop(a);
            start_update(me, version);
        }
        ToClient::Wake { macs } => wake(&a, &macs),
        ToClient::Oynat { is_no, oge, ayar, bekle } => {
            drop(a);
            oynat::start(me, is_no, oge, ayar, None, bekle);
        }
        ToClient::Oynatici(k) => a.play_command(me, k),
        ToClient::Eklenti { komut, sig } => {
            drop(a);
            start_eklenti(me, komut.eklenti.clone(), move |server, secret| SvcReq::Eklenti { server, secret, komut, sig });
        }
        ToClient::YerelEklenti { komut, sig } => {
            drop(a);
            start_eklenti(me, format!("yerel:{}", komut.id), move |server, secret| SvcReq::YerelEklenti { server, secret, komut, sig });
        }
        ToClient::OtomatikGirisIste => {
            drop(a);
            let me = me.clone();
            thread::spawn(move || match servis::call(&SvcReq::OtomatikGirisTeklif) {
                Ok(SvcResp::Offer(offer)) => lock(&me).send(ToServer::OtomatikGirisTeklif(offer)),
                Ok(SvcResp::Error(e)) | Err(e) => {
                    lock(&me).send(ToServer::OtomatikGirisSonuc { ok: false, message: tr!("Otomatik giriş ayarlanamadı: {hata}", hata = e) })
                }
                Ok(_) => {}
            });
        }
        ToClient::OtomatikGiris(sealed) => {
            drop(a);
            let me = me.clone();
            thread::spawn(move || otomatik_giris_sonuc(&me, servis::call(&SvcReq::OtomatikGiris(sealed))));
        }
        ToClient::UygulamaKaldir { komut, sig } => {
            drop(a);
            uygulama_kaldir(me, SvcReq::UygulamaKaldir { komut, sig }, true);
        }
        ToClient::Terminal { komut, sig } => {
            drop(a);
            let me = me.clone();
            thread::spawn(move || {
                let no = komut.no.clone();
                let send = |metin: String, bitti: bool, kod: Option<i32>, klasor: String, hata: String| {
                    lock(&me).send(ToServer::TerminalCikti { no: no.clone(), metin, bitti, kod, klasor, hata })
                };
                match servis::terminal(komut, sig, |m| send(m.to_string(), false, None, String::new(), String::new())) {
                    Ok((kod, klasor)) => send(String::new(), true, kod, klasor, String::new()),
                    Err(e) => send(String::new(), true, None, String::new(), e),
                }
            });
        }
        ToClient::TerminalDurdur { no } => {
            drop(a);
            thread::spawn(move || {
                let _ = servis::call(&SvcReq::TerminalDurdur { no });
            });
        }
    }
}

/// Uygulama kaldırma isteğini servise iletir (arka planda). `panele`: ara durumlar ve sonuç panele bildirilsin
/// (telefonun komutunda sonuç yalnızca günlüğe ve bulut durumuna yazılır). Liste değişti: durum hemen gönderilir.
pub(crate) fn uygulama_kaldir(me: &AgentRef, req: SvcReq, panele: bool) {
    let me = me.clone();
    thread::spawn(move || {
        let status = |done: bool, ok: bool, message: String| {
            if panele {
                lock(&me).send(ToServer::UygulamaDurum { done, ok, message });
            }
        };
        status(false, true, tr!("Başladı").into());
        let (ok, message) = servis::uygulama_kaldir(req, |m| status(false, true, m.to_string()));
        lock(&me).log(format!("🧹 {message}"));
        status(true, ok, message);
        refresh_service(&me);
    });
}

/// Servisin otomatik giriş yanıtını günlüğe yazar ve panele bildirir; yeni durum hemen gönderilir.
pub(crate) fn otomatik_giris_sonuc(me: &AgentRef, resp: Result<SvcResp, String>) {
    let (ok, message) = match resp {
        Ok(SvcResp::Done { ok, message, .. }) => (ok, message),
        Ok(SvcResp::Error(e)) | Err(e) => (false, tr!("Otomatik giriş ayarlanamadı: {hata}", hata = e)),
        Ok(_) => (false, tr!("Otomatik giriş ayarlanamadı: beklenmeyen servis yanıtı").to_string()),
    };
    {
        let a = lock(me);
        a.log(format!("🔑 {message}"));
        a.send(ToServer::OtomatikGirisSonuc { ok, message });
    }
    refresh_service(me);
}

/// Yönetimin / telefonun mesajı: kilitliyse kilit ekranında, değilse pencerede gösterilir.
/// `large_secs`: iki durumda da tam ekran, bu kadar saniye.
fn show_message(me: &AgentRef, mut a: MutexGuard<'_, Agent>, title: String, body: String, large_secs: Option<u32>) {
    if a.locked {
        a.send_lock(&LockIn::AdminMessage { title, body, large_secs });
    } else if let Some(secs) = large_secs {
        a.open_large_message(title, body, secs);
    } else {
        drop(a);
        spawn_popup(me, PopupData { kind: "message".into(), title, body, size: None, require_approval: false, secs: None }, None);
    }
}

/// Uyandıran (panel / telefon) başka ağdayken bu bilgisayar kendi ağına sihirli paket yayar.
fn wake(a: &Agent, macs: &[String]) {
    let macs: Vec<[u8; 6]> = macs.iter().filter_map(|m| kilitx_common::wol::parse_mac(m)).take(256).collect();
    let bilinen = a.nics.clone();
    if !macs.is_empty() {
        thread::spawn(move || {
            // Kayıtlı liste, kart henüz adres almamışken okunmuş olabilir: adreslere yeniden bakılır.
            let nics = kilitx_common::wol::keep_addresses(&crate::uyandirma::interfaces(), &bilinen);
            let bcasts: Vec<std::net::Ipv4Addr> = nics.iter().filter_map(|n| n.broadcast()).collect();
            kilitx_common::wol::send(&macs, &bcasts);
        });
    }
}

/// `from` (hariç) ile `to` (dahil) arasında bir ders bitti mi? Saat geri alındıysa hayır.
fn lesson_ended_between(
    lessons: &[kilitx_common::models::Lesson],
    from: (NaiveDate, u32),
    to: (NaiveDate, u32),
) -> bool {
    lessons.iter().any(|l| match to.0.cmp(&from.0) {
        std::cmp::Ordering::Less => false,
        std::cmp::Ordering::Equal => from.1 < l.end_min && l.end_min <= to.1,
        std::cmp::Ordering::Greater => from.1 < l.end_min || l.end_min <= to.1,
    })
}

#[cfg(test)]
mod lesson_end_tests {
    use super::*;
    use kilitx_common::models::Lesson;

    #[test]
    fn missed_lesson_ends_still_lock() {
        let l = [Lesson::new(470, 505), Lesson::new(515, 550)];
        let d = NaiveDate::from_ymd_opt(2026, 12, 16).unwrap();
        let next = d.succ_opt().unwrap();
        assert!(lesson_ended_between(&l, (d, 504), (d, 505)));
        assert!(!lesson_ended_between(&l, (d, 505), (d, 506))); // teneffüste açılan yeniden kilitlenmez
        assert!(!lesson_ended_between(&l, (d, 480), (d, 504)));
        assert!(lesson_ended_between(&l, (d, 500), (d, 530))); // uyku, 505 kaçırıldı
        assert!(!lesson_ended_between(&l, (d, 510), (d, 500))); // saat geri alındı
        assert!(lesson_ended_between(&l, (d, 520), (next, 480))); // gece uykuda kaldı
        assert!(!lesson_ended_between(&l, (d, 600), (next, 480)));
        assert!(!lesson_ended_between(&l, (next, 400), (d, 600)));
        assert!(!lesson_ended_between(&[], (d, 0), (next, 1000)));
    }
}

fn tick(me: &AgentRef, sys: &mut System, counter: u64) {
    let now = Local::now();
    let today = now.date_naive();
    let minute = now.hour() * 60 + now.minute();

    let (settings, usb_keys, locked, usb_hash, blocked) = {
        let mut a = lock(me);
        let settings = a.settings();
        if a.locked {
            a.ensure_lock_ui(me);
        }
        a.update_exam(me);
        a.update_timer();

        if a.desktop_fps > 0 {
            let interval_ms = 1000 / a.desktop_fps as u64;
            let due = a
                .last_desktop_frame
                .is_none_or(|t| t.elapsed() >= Duration::from_millis(interval_ms));
            if due {
                a.last_desktop_frame = Some(Instant::now());
                match platform::capture_screen_png() {
                    Ok((width, height, png)) => a.send(ToServer::DesktopFrame { width, height, png }),
                    Err(e) => {
                        a.send(ToServer::DesktopError(e));
                        // Hata kalıcıysa (ör. Wayland) her karede tekrar denenmesin.
                        a.desktop_fps = 0;
                    }
                }
            }
        }

        // Dakikada bir yapılan kontroller
        if a.last_minute != Some((today, minute)) {
            let previous = a.last_minute.replace((today, minute));
            // Gün değişti: ders saatleri günlere göre farklı olabilir.
            if previous.is_some_and(|p| p.0 != today) {
                a.push_lock_state();
                a.push_timer_lessons();
            }
            if let Some(previous) = previous {
                for st in &settings.shutdown_times {
                    if st.enabled && st.hour * 60 + st.minute == minute {
                        a.log(tr!("Zamanlanmış kapanma başlatıldı"));
                        platform::scheduled_shutdown();
                    }
                }
                let lessons = a.lessons();
                // Son ders bitince kapanma: ders programı ve ayar istemcide saklıdır, yönetim
                // bağlantısı olmadan da uygulanır.
                if settings.last_lesson_shutdown_minute(&lessons) == Some(minute) {
                    a.log(tr!("Günün son dersi bitti, bilgisayar kapatılıyor"));
                    platform::scheduled_shutdown();
                }
                if let Some((z, ders)) = settings.bell_at(&lessons, minute) {
                    a.ring(z.kimlik(), z, a.lesson_index(ders));
                }
                // Zil ve kapanmadan farklı olarak kaçırılan bitiş de sayılır: bilgisayar o dakikada
                // uykudaysa ya da saati ileri alındıysa ilk fırsatta kilitlenir.
                if settings.lock_at_lesson_end && !a.locked && lesson_ended_between(&lessons, previous, (today, minute)) {
                    if a.can_unlock_later() {
                        a.log(tr!("Ders bitti, bilgisayar kilitlendi"));
                        a.set_locked(me, true, None);
                    } else {
                        a.start_lock_pending = true;
                        a.log(tr!("Ders bitti, ancak kilit açma anahtarı ve yönetim bağlantısı olmadığı için kilitlenmedi"));
                    }
                }
            }
        }

        // Anahtar kullanılmazsa kapanma
        if a.locked
            && settings.idle_action == IdleAction::Shutdown
            && !a.idle_action_done
            && a.locked_since.elapsed() >= Duration::from_secs(settings.idle_minutes.max(1) as u64 * 60)
        {
            a.idle_action_done = true;
            a.log(tr!("{n} dakika anahtar kullanılmadı, bilgisayar kapatılıyor", n = settings.idle_minutes));
            platform::power(kilitx_common::models::PowerAction::Shutdown);
        }

        // Kilit açıkken bekleyen bildirimleri göster
        if !a.locked {
            let pending: Vec<_> = a
                .cfg
                .bundle
                .as_ref()
                .map(|b| {
                    b.notifications
                        .iter()
                        .filter(|n| n.is_active(today) && !a.cfg.shown_notifications.contains(&n.id))
                        .cloned()
                        .collect()
                })
                .unwrap_or_default();
            if !pending.is_empty() {
                for n in &pending {
                    a.cfg.shown_notifications.push(n.id);
                }
                a.cfg.save();
                drop(a);
                for n in pending {
                    spawn_popup(
                        me,
                        PopupData {
                            kind: "notification".into(),
                            title: n.title.clone(),
                            body: n.body.clone(),
                            size: Some(n.size),
                            require_approval: n.require_approval,
                            secs: None,
                        },
                        n.require_approval.then_some(n.id),
                    );
                }
                a = lock(me);
            }
        }

        let usb_keys = a.usb_keys();
        (settings.clone(), usb_keys, a.locked, a.usb_unlocked_hash.clone(), settings.blocked_processes.clone())
    };

    // USB anahtar kontrolü (2 saniyede bir)
    if counter.is_multiple_of(2) && !usb_keys.is_empty() && (locked || (usb_hash.is_some() && settings.lock_on_usb_removal)) {
        let found = platform::scan_usb_tokens();
        let mut a = lock(me);
        if a.usb_stale_hash.as_ref().is_some_and(|h| !found.contains(h)) {
            a.usb_stale_hash = None;
        }
        if a.locked {
            let stale = a.usb_stale_hash.clone();
            if let Some((h, teacher)) = usb_keys.iter().find(|(h, _)| found.contains(h) && stale.as_ref() != Some(h)) {
                a.set_locked(me, false, Some(tr!("{ogretmen} (USB)", ogretmen = teacher)));
                a.usb_unlocked_hash = Some(h.clone());
                a.log(tr!("USB anahtar ile açıldı: {ogretmen}", ogretmen = teacher));
            }
        } else if let Some(h) = &a.usb_unlocked_hash {
            if !found.contains(h) {
                a.log(tr!("USB anahtar çıkarıldı, bilgisayar kilitlendi"));
                a.set_locked(me, true, None);
            }
        }
    }

    // Engellenen programlar (3 saniyede bir)
    if counter.is_multiple_of(3) && !blocked.is_empty() {
        let killed = platform::kill_blocked(sys, &blocked);
        if !killed.is_empty() {
            lock(me).log(tr!("Engellenen program kapatıldı: {programlar}", programlar = killed.join(", ")));
        }
    }
}
