use std::collections::HashSet;
use std::net::{Shutdown, TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::{mpsc, Arc};
use std::thread;
use std::time::{Duration, Instant};

use kilitx_common::models::KeyKind;
use kilitx_common::net::{read_frame, write_frame};
use kilitx_common::totp;
use kilitx_common::protocol::{SealedKeys, ToClient, ToServer};
use kilitx_common::transfer::{self, SecretFn};
use kilitx_common::{discovery, tr, SERVER_FILE_PORT, SERVER_PORT};

use crate::state::{lock, ClientConn, ClientExt, KnownClient, ScreenImage, SharedRef, TStatus, TransferJob, UpdateState};

/// Bir bilgisayardan bu süre içinde en fazla `MOBILE_MAX_FAILS` hatalı mobil kod kabul edilir.
const MOBILE_FAIL_WINDOW: Duration = Duration::from_secs(60);
const MOBILE_MAX_FAILS: usize = 5;

/// Panel açılınca kapalı bilgisayarları uyandırmadan önce açık olanların bağlanması için beklenen süre
/// (istemciler paneli birkaç saniyede bir arar).
const AUTO_WAKE_DELAY: Duration = Duration::from_secs(20);
/// Panel bilgisayarla birlikte açıldıysa ağın gelmesi en fazla bu kadar beklenir.
const NETWORK_WAIT: Duration = Duration::from_secs(60);

/// Ağ servislerini başlatır: istemci dinleyicisi, keşif, dosya alma, ping.
pub fn start(shared: SharedRef) {
    if let Err(e) = discovery::run_responder() {
        lock(&shared).log(tr!("Keşif servisi başlatılamadı: {hata}", hata = e));
    }

    let sh = shared.clone();
    let secret: SecretFn = Arc::new(move || Some(lock(&sh).data.lab_secret.clone()));
    // İstemciler Drive klasörlerindeki, kilit ekranı medyasındaki ve güncellemedeki dosyaları buradan
    // çeker. Panele dosya gönderilemez.
    let sh = shared.clone();
    let fetch: transfer::FetchFn = Arc::new(move |folder: &str, name: &str| {
        if folder == kilitx_common::models::MEDIA_FETCH_FOLDER {
            crate::media::fetch_path(&sh, name)
        } else if folder == kilitx_common::zil::ZIL_FETCH_FOLDER {
            crate::ziller::fetch_path(&sh, name)
        } else if folder == kilitx_common::release::UPDATE_FETCH_FOLDER {
            crate::update::dist_path(name)
        } else if folder == kilitx_common::eklenti::EKLENTI_FETCH_FOLDER {
            crate::eklenti::fetch_path(name)
        } else if folder == kilitx_common::yerel_eklenti::YEREL_FETCH_FOLDER {
            crate::yerel_eklenti::fetch_path(name)
        } else if folder == kilitx_common::oynat::PLAY_FETCH_FOLDER {
            crate::oynat::fetch_path(&sh, name)
        } else {
            crate::drive::fetch_path(&sh, folder, name)
        }
    });
    if let Err(e) = transfer::serve_fetch(SERVER_FILE_PORT, secret, fetch) {
        lock(&shared).log(tr!("Dosya servisi başlatılamadı (port {port}): {hata}", port = SERVER_FILE_PORT, hata = e));
    }

    match TcpListener::bind(("0.0.0.0", SERVER_PORT)) {
        Ok(listener) => {
            lock(&shared).log(tr!("Sunucu {port} portunda dinliyor", port = SERVER_PORT));
            let sh = shared.clone();
            thread::spawn(move || {
                for stream in listener.incoming().flatten() {
                    let sh = sh.clone();
                    thread::spawn(move || handle_client(sh, stream));
                }
            });
            let sh = shared.clone();
            thread::spawn(move || {
                let until = Instant::now() + NETWORK_WAIT;
                while kilitx_common::net::local_ip().is_none() && Instant::now() < until {
                    thread::sleep(Duration::from_secs(2));
                }
                thread::sleep(AUTO_WAKE_DELAY);
                lock(&sh).auto_wake();
            });
        }
        Err(e) => {
            let mut s = lock(&shared);
            s.listen_error = Some(tr!("Port {port} açılamadı: {hata}", port = SERVER_PORT, hata = e));
            s.log(tr!("HATA: Port {port} açılamadı: {hata}", port = SERVER_PORT, hata = e));
        }
    }

    // Bağlantıları canlı tutmak için düzenli ping
    let sh = shared.clone();
    thread::spawn(move || loop {
        thread::sleep(Duration::from_secs(10));
        crate::oynat::refresh(&sh);
        let mut s = lock(&sh);
        crate::oynat::advance(&mut s, false);
        for c in s.clients.values() {
            if let Some(tx) = &c.tx {
                let _ = tx.send(ToClient::Ping);
            }
        }
    });
}

fn handle_client(shared: SharedRef, stream: TcpStream) {
    let ip = match stream.peer_addr() {
        Ok(a) => a.ip().to_string(),
        Err(_) => return,
    };
    let _ = stream.set_nodelay(true);
    let _ = stream.set_read_timeout(Some(Duration::from_secs(15)));
    let mut reader = match stream.try_clone() {
        Ok(r) => r,
        Err(_) => return,
    };
    let mut writer = stream;

    let (id, reported_name, os, version, file_port, client_group, locked) = match read_frame::<_, ToServer>(&mut reader) {
        Ok(ToServer::Hello { id, hostname, os, version, file_port, group, locked }) => {
            (id, hostname, os, version, file_port, group, locked)
        }
        _ => return,
    };
    if id.is_empty() || id.len() > 64 {
        return;
    }
    let _ = reader.set_read_timeout(Some(Duration::from_secs(45)));

    let (tx, rx) = mpsc::channel::<ToClient>();
    let conn_no;
    let mut hostname;
    {
        let mut s = lock(&shared);
        conn_no = s.next_conn();
        // Yöneticinin verdiği ad, bilgisayarın bildirdiğinden önceliklidir.
        hostname = s.data.client_names.get(&id).cloned().unwrap_or_else(|| reported_name.clone());
        if hostname != reported_name && kilitx_common::release::at_least(&version, kilitx_common::protocol::PROTOCOL_V5) {
            let _ = tx.send(ToClient::SetName(hostname.clone()));
        }
        // Yöneticinin atadığı grup, istemcinin kendi bildirdiğinden önceliklidir.
        let group = s.data.client_groups.get(&id).cloned().unwrap_or(client_group.clone());
        if group != client_group {
            let _ = tx.send(ToClient::SetGroup(group.clone()));
        }
        let bundle = s.bundle_for(&group, &id);
        let _ = tx.send(ToClient::Welcome { bundle });
        // Uzaktan güncellemenin durumu yeniden bağlanınca da görünsün.
        let prev_update = s.clients.get(&id).and_then(|c| c.ext.update.clone());
        s.clients.insert(
            id.clone(),
            ClientConn {
                id: id.clone(),
                hostname: hostname.clone(),
                ip: ip.clone(),
                os: os.clone(),
                version,
                group: group.clone(),
                file_port,
                locked,
                unlocked_by: None,
                online: true,
                tx: Some(tx),
                conn_no,
                ext: ClientExt { update: prev_update, reported_name: reported_name.clone(), ..Default::default() },
            },
        );
        // Ağ kartları (bilgisayar kapalıyken uyandırmak için) ve kiosk bilgisi bağlantılar arasında korunur.
        let (nics, kiosk, yerel_eklentiler) =
            s.data.known.get(&id).map(|k| (k.nics.clone(), k.kiosk, k.yerel_eklentiler.clone())).unwrap_or_default();
        s.data.known.insert(id.clone(), KnownClient { hostname: hostname.clone(), ip: ip.clone(), os, group, nics, kiosk, yerel_eklentiler });
        s.save();
        s.log(tr!("{bilgisayar} ({ip}) bağlandı", bilgisayar = hostname, ip = ip));
        s.send_to(std::iter::once(&id), ToClient::Peers(Vec::new()));
    }

    thread::spawn(move || {
        for msg in rx {
            if write_frame(&mut writer, &msg).is_err() {
                break;
            }
        }
        let _ = writer.shutdown(Shutdown::Both);
    });

    // Aynı kod bu bilgisayarda yalnızca bir kez kullanılabilir (ekrandan görülüp tekrar girilmesin).
    let mut used_codes: HashSet<(u64, i64)> = HashSet::new();

    while let Ok(msg) = read_frame::<_, ToServer>(&mut reader) {
        // Ekran görüntüleri ortak durum kilitlenmeden önce çözülür.
        let decoded = match &msg {
            ToServer::Screen { jpeg, .. } => decode_image(jpeg),
            ToServer::DesktopFrame { png, .. } => decode_image(png),
            _ => None,
        };
        let mut s = lock(&shared);
        match msg {
            ToServer::MobileCode { code } => {
                // Hatalı denemeler IP adresine göre tutulur; yeniden bağlanmak sınırı sıfırlamaz.
                let fails = {
                    let list = s.mobile_fails.entry(ip.clone()).or_default();
                    list.retain(|t| t.elapsed() < MOBILE_FAIL_WINDOW);
                    list.len()
                };
                let reply = if fails >= MOBILE_MAX_FAILS {
                    ToClient::MobileCodeResult {
                        ok: false,
                        teacher: None,
                        message: "Çok fazla hatalı kod. Bir dakika sonra tekrar deneyin.".into(),
                    }
                } else {
                    let now = totp::unix_now();
                    let found = s.data.keys.iter().find_map(|k| match &k.kind {
                        KeyKind::Mobile { secret } => totp::verify(secret, &code, now).map(|step| (k.id, step, k.teacher.clone())),
                        _ => None,
                    });
                    match found {
                        Some((kid, step, teacher)) if used_codes.insert((kid, step)) => {
                            s.log(tr!("📱 {bilgisayar}: mobil kod kabul edildi — {ogretmen}", bilgisayar = hostname, ogretmen = teacher));
                            ToClient::MobileCodeResult { ok: true, teacher: Some(teacher), message: String::new() }
                        }
                        Some(_) => ToClient::MobileCodeResult {
                            ok: false,
                            teacher: None,
                            message: "Bu kod bu bilgisayarda zaten kullanıldı. Yeni kodu bekleyin.".into(),
                        },
                        None => {
                            s.mobile_fails.entry(ip.clone()).or_default().push(Instant::now());
                            s.log(tr!("📱 {bilgisayar}: hatalı mobil kod", bilgisayar = hostname));
                            ToClient::MobileCodeResult { ok: false, teacher: None, message: "Hatalı veya süresi geçmiş kod!".into() }
                        }
                    }
                };
                if let Some(tx) = s.clients.get(&id).and_then(|c| c.tx.clone()) {
                    let _ = tx.send(reply);
                }
            }
            ToServer::Status { locked, unlocked_by } => {
                let mut changed = None;
                if let Some(c) = s.clients.get_mut(&id) {
                    if c.locked != locked {
                        changed = Some(locked);
                    }
                    c.locked = locked;
                    c.unlocked_by = unlocked_by.clone();
                }
                match changed {
                    Some(true) => s.log(tr!("🔒 {bilgisayar} kilitlendi", bilgisayar = hostname)),
                    Some(false) => s.log(match unlocked_by {
                        Some(t) => tr!("🔓 {bilgisayar} kilidi açıldı — {ogretmen}", bilgisayar = hostname, ogretmen = t),
                        None => tr!("🔓 {bilgisayar} kilidi açıldı", bilgisayar = hostname),
                    }),
                    None => s.repaint(),
                }
            }
            ToServer::NotificationAck { id: nid } => {
                let list = s.data.acks.entry(nid).or_default();
                if !list.contains(&hostname) {
                    list.push(hostname.clone());
                }
                s.save();
                s.log(tr!("✔ {bilgisayar} bildirimi onayladı (#{no})", bilgisayar = hostname, no = nid));
            }
            ToServer::Log(text) => s.log(format!("{hostname}: {text}")),
            ToServer::DesktopFrame { width, height, .. } | ToServer::Screen { width, height, .. } => {
                if let Some(image) = decoded {
                    s.screen_seq += 1;
                    let seq = s.screen_seq;
                    s.screens.insert(id.clone(), ScreenImage { image: Some(image), width, height, seq, error: None });
                    s.repaint();
                }
            }
            ToServer::DesktopError(text) => {
                let first = s.screens.get(&id).is_none_or(|f| f.error.as_deref() != Some(text.as_str()));
                s.screen_seq += 1;
                let seq = s.screen_seq;
                s.screens.insert(id.clone(), ScreenImage { error: Some(text), seq, ..ScreenImage::default() });
                if first {
                    s.log(tr!("🖥 {bilgisayar}: ekran yakalama hatası", bilgisayar = hostname));
                }
                s.repaint();
            }
            ToServer::Info(info) => {
                let nics = s.data.known.get(&id).map(|k| kilitx_common::wol::keep_addresses(&info.nics, &k.nics)).unwrap_or_default();
                let nics_changed = !nics.is_empty() && s.data.known.get(&id).is_some_and(|k| k.nics != nics);
                // Kiosk bilgisi saklanır: bilgisayar kapalıyken de ana ekranda kendi bölümünde görünür.
                let kiosk = info.eklentiler.as_ref().map(|v| v.iter().any(|k| k.tam_ekran));
                let kiosk_changed = kiosk.is_some_and(|k| s.data.known.get(&id).is_some_and(|kn| kn.kiosk != k));
                let eklenti_degisti =
                    info.yerel_eklentiler.as_ref().is_some_and(|e| s.data.known.get(&id).is_some_and(|k| k.yerel_eklentiler != *e));
                if nics_changed || kiosk_changed || eklenti_degisti {
                    if let Some(k) = s.data.known.get_mut(&id) {
                        if nics_changed {
                            k.nics = nics;
                        }
                        if let Some(v) = kiosk {
                            k.kiosk = v;
                        }
                        if let Some(v) = &info.yerel_eklentiler {
                            k.yerel_eklentiler = v.clone();
                        }
                    }
                    s.save();
                }
                let (setup_name, setup_id) = (info.setup_name.clone(), info.setup_id.clone());
                if let Some(c) = s.clients.get_mut(&id) {
                    c.ext.info = info;
                }
                if let Some(name) = s.merge_same_machine(&id) {
                    hostname = name;
                }
                if let Some(name) = s.apply_setup_name(&id, &setup_name, &setup_id) {
                    hostname = name;
                }
                s.repaint();
            }
            ToServer::Oynatma(durum) => {
                if let Some(c) = s.clients.get_mut(&id) {
                    c.ext.oynatma = Some(durum);
                }
                crate::oynat::advance(&mut s, false);
                s.repaint();
            }
            ToServer::MobileOffer(offer) => handle_mobile_offer(&mut s, &id, &hostname, offer),
            ToServer::DriveOffer(offer) => handle_drive_offer(&mut s, &id, &hostname, offer),
            ToServer::OtomatikGirisTeklif(offer) => handle_otomatik_teklif(&mut s, &id, &hostname, offer),
            ToServer::OtomatikGirisSonuc { ok, message } => {
                s.log(format!("🔑 {hostname}: {message}"));
                if let Some(c) = s.clients.get_mut(&id) {
                    c.ext.otomatik_bekleyen = None;
                    c.ext.otomatik = Some(UpdateState { done: true, ok, message });
                }
                s.repaint();
            }
            ToServer::TerminalCikti { no, metin, bitti, kod, klasor, hata } => {
                if let Some(c) = s.clients.get_mut(&id) {
                    let t = &mut c.ext.terminal;
                    if t.calisan.as_deref() == Some(no.as_str()) {
                        t.ekle(&metin);
                        if bitti {
                            t.calisan = None;
                            if !klasor.is_empty() {
                                t.klasor = klasor;
                            }
                            if !hata.is_empty() {
                                t.ekle(&format!("⚠ {hata}\n"));
                            } else if let Some(k) = kod.filter(|k| *k != 0) {
                                t.ekle(&format!("{}\n", tr!("[çıkış kodu {kod}]", kod = k)));
                            }
                        }
                    }
                }
                s.repaint();
            }
            ToServer::UygulamaDurum { done, ok, message } => {
                if done {
                    s.log(format!("🧹 {hostname}: {message}"));
                }
                if let Some(c) = s.clients.get_mut(&id) {
                    c.ext.uygulama = Some(UpdateState { done, ok, message });
                }
                s.repaint();
            }
            ToServer::EklentiDurum { eklenti, done, ok, message } => {
                if done {
                    s.log(format!("🧩 {hostname}: {message}"));
                }
                if let Some(c) = s.clients.get_mut(&id) {
                    c.ext.eklenti.insert(eklenti, UpdateState { done, ok, message });
                }
                s.repaint();
            }
            ToServer::UpdateStatus { done, ok, message } => {
                if done {
                    s.log(format!("⬆ {hostname}: {message}"));
                }
                if let Some(c) = s.clients.get_mut(&id) {
                    c.ext.update = Some(UpdateState { done, ok, message });
                }
                s.repaint();
            }
            ToServer::Name(name) => {
                let name = kilitx_common::protocol::clean_name(&name);
                // Panelde ad kayıtlıysa o geçerlidir; istemci yalnızca kendi adına dönüşünü bildirir.
                if !name.is_empty() && !s.data.client_names.contains_key(&id) {
                    if let Some(c) = s.clients.get_mut(&id) {
                        c.hostname = name.clone();
                        c.ext.reported_name = name.clone();
                    }
                    if let Some(k) = s.data.known.get_mut(&id) {
                        k.hostname = name.clone();
                    }
                    s.save();
                    s.repaint();
                }
                if let Some(n) = s.data.client_names.get(&id).cloned().or((!name.is_empty()).then_some(name)) {
                    hostname = n;
                }
            }
            ToServer::Pong | ToServer::Hello { .. } => {}
        }
    }

    let mut s = lock(&shared);
    let mut gone = false;
    if let Some(c) = s.clients.get_mut(&id) {
        if c.conn_no == conn_no {
            c.online = false;
            c.tx = None;
            gone = true;
        }
    }
    if gone {
        crate::oynat::advance(&mut s, false);
        s.log(tr!("{bilgisayar} bağlantısı koptu", bilgisayar = hostname));
    }
}

/// JPEG/PNG ekran görüntüsünü egui görüntüsüne çevirir.
fn decode_image(bytes: &[u8]) -> Option<Arc<eframe::egui::ColorImage>> {
    let rgba = image::load_from_memory(bytes).ok()?.to_rgba8();
    let size = [rgba.width() as usize, rgba.height() as usize];
    Some(Arc::new(eframe::egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw())))
}

/// İstemcideki KilitX servisi mobil kod anahtarlarını istiyor. Servisin kimlik anahtarı ilk
/// görüşte sabitlenir; anahtarlar yalnızca bu kimliğin imzaladığı geçici anahtara şifrelenir.
/// Kimlik değişmişse (ör. bilgisayar yeniden kuruldu ya da başka bir program aynı kimlikle
/// bağlandı) yönetici "Anahtarlar" penceresinden onaylayana kadar anahtar gönderilmez.
fn handle_mobile_offer(s: &mut crate::state::Shared, id: &str, hostname: &str, offer: kilitx_common::protocol::MobileOffer) {
    let rev = s.mobile_rev();
    if offer.rev == rev {
        return;
    }
    let key = kilitx_common::b64::encode(&offer.service_pub);
    let pinned = s.data.service_keys.get(id).cloned();
    if pinned.as_ref().is_some_and(|p| *p != key) {
        if s.key_conflicts.insert(id.to_string(), key).is_none() {
            s.log(format!(
                "⚠ {hostname}: KilitX servisinin kimliği değişmiş; mobil kod anahtarları gönderilmedi. \
                 Bilgisayar yeniden kurulduysa Anahtarlar penceresinden onaylayın."
            ));
        }
        return;
    }
    let plain = serde_json::to_vec(&s.mobile_secrets()).unwrap_or_default();
    match kilitx_common::sign::seal(&offer.service_pub, &offer.eph_pub, &offer.sig, &plain) {
        Ok((eph_pub, data)) => {
            if pinned.is_none() {
                s.data.service_keys.insert(id.to_string(), key);
                s.save();
            }
            // Panel imzası: servis yalnızca sabitlediği panelin paketlerini kabul eder.
            let usb = s.usb_hashes();
            let msg = kilitx_common::sign::panel_message(&offer.eph_pub, &eph_pub, &data, &rev, &usb);
            let panel_sig = s.panel_id.sign(&msg);
            let panel_pub = s.panel_id.public();
            if let Some(tx) = s.clients.get(id).and_then(|c| c.tx.clone()) {
                let _ = tx.send(ToClient::MobileKeys(SealedKeys { eph_pub, data, rev, usb, panel_pub, panel_sig }));
            }
            s.log(tr!("📱 {bilgisayar}: çevrimdışı mobil kod anahtarları gönderildi", bilgisayar = hostname));
        }
        Err(e) => s.log(tr!("⚠ {bilgisayar}: mobil anahtar teklifi reddedildi: {hata}", bilgisayar = hostname, hata = e)),
    }
}

/// Servisin sınıf Drive hesabı teklifi: grubun hesabı (yoksa boş = sil) yalnızca bu servisin
/// açabileceği biçimde şifrelenir ve panel anahtarıyla imzalanır. Mobil anahtarlardaki gibi servis
/// kimliği ilk görüşte sabitlenir; değişmişse gönderilmez.
fn handle_drive_offer(s: &mut crate::state::Shared, id: &str, hostname: &str, offer: kilitx_common::protocol::MobileOffer) {
    let group = s.clients.get(id).map(|c| c.group.clone()).unwrap_or_default();
    let rev = s.data.drive.direct_rev(&group);
    if offer.rev == rev {
        return;
    }
    let key = kilitx_common::b64::encode(&offer.service_pub);
    let pinned = s.data.service_keys.get(id).cloned();
    if pinned.as_ref().is_some_and(|p| *p != key) {
        if s.key_conflicts.insert(id.to_string(), key).is_none() {
            s.log(format!(
                "⚠ {hostname}: KilitX servisinin kimliği değişmiş; sınıf Drive hesabı gönderilmedi. \
                 Bilgisayar yeniden kurulduysa Anahtarlar penceresinden onaylayın."
            ));
        }
        return;
    }
    let direct = s.data.drive.direct_for(&group).unwrap_or_default();
    let plain = serde_json::to_vec(&direct).unwrap_or_default();
    match kilitx_common::sign::seal(&offer.service_pub, &offer.eph_pub, &offer.sig, &plain) {
        Ok((eph_pub, data)) => {
            if pinned.is_none() {
                s.data.service_keys.insert(id.to_string(), key);
                s.save();
            }
            let usb = Vec::new();
            let msg = kilitx_common::sign::panel_message(&offer.eph_pub, &eph_pub, &data, &rev, &usb);
            let panel_sig = s.panel_id.sign(&msg);
            let panel_pub = s.panel_id.public();
            if let Some(tx) = s.clients.get(id).and_then(|c| c.tx.clone()) {
                let _ = tx.send(ToClient::DriveCreds(SealedKeys { eph_pub, data, rev, usb, panel_pub, panel_sig }));
            }
            if direct.refresh_token.is_empty() {
                s.log(tr!("☁ {bilgisayar}: sınıf Drive hesabı servisten kaldırılıyor", bilgisayar = hostname));
            } else {
                s.log(tr!("☁ {bilgisayar}: sınıf Drive hesabı ({klasor}) servise gönderildi", bilgisayar = hostname, klasor = direct.folder_name));
            }
        }
        Err(e) => s.log(tr!("⚠ {bilgisayar}: Drive teklifi reddedildi: {hata}", bilgisayar = hostname, hata = e)),
    }
}

/// Servisin otomatik giriş teklifi: bekleyen ayar yalnızca bu servisin açabileceği biçimde şifrelenir ve panel
/// anahtarıyla imzalanır. Servis kimliği sabitlenmişse eşleşmeli (yoksa ilk görüşte sabitlenir); teklif tek
/// kullanımlıktır, ayar gönderilince bellekten silinir.
fn handle_otomatik_teklif(s: &mut crate::state::Shared, id: &str, hostname: &str, offer: kilitx_common::protocol::MobileOffer) {
    let Some(ayar) = s.clients.get_mut(id).and_then(|c| c.ext.otomatik_bekleyen.take()) else { return };
    let key = kilitx_common::b64::encode(&offer.service_pub);
    let pinned = s.data.service_keys.get(id).cloned();
    let fail = |s: &mut crate::state::Shared, message: String| {
        s.log(format!("⚠ {hostname}: {message}"));
        if let Some(c) = s.clients.get_mut(id) {
            c.ext.otomatik = Some(UpdateState { done: true, ok: false, message });
        }
    };
    if pinned.as_ref().is_some_and(|p| *p != key) {
        s.key_conflicts.insert(id.to_string(), key);
        fail(s, tr!("KilitX servisinin kimliği değişmiş; otomatik giriş ayarı gönderilmedi. Bilgisayar yeniden kurulduysa Anahtarlar penceresinden onaylayın.").into());
        return;
    }
    let plain = serde_json::to_vec(&ayar).unwrap_or_default();
    match kilitx_common::sign::seal(&offer.service_pub, &offer.eph_pub, &offer.sig, &plain) {
        Ok((eph_pub, data)) => {
            if pinned.is_none() {
                s.data.service_keys.insert(id.to_string(), key);
                s.save();
            }
            let (rev, usb) = (String::new(), Vec::new());
            let msg = kilitx_common::sign::panel_message(&offer.eph_pub, &eph_pub, &data, &rev, &usb);
            let panel_sig = s.panel_id.sign(&msg);
            let panel_pub = s.panel_id.public();
            if let Some(c) = s.clients.get_mut(id) {
                if let Some(tx) = &c.tx {
                    let _ = tx.send(ToClient::OtomatikGiris(SealedKeys { eph_pub, data, rev, usb, panel_pub, panel_sig }));
                }
                c.ext.otomatik = Some(UpdateState { done: false, ok: true, message: tr!("Uygulanıyor…").into() });
            }
        }
        Err(e) => fail(s, tr!("otomatik giriş teklifi reddedildi: {hata}", hata = e)),
    }
    s.repaint();
}

/// Seçilen dosyaları seçilen istemcilere arka planda gönderir.
pub fn send_files(shared: &SharedRef, targets: Vec<String>, files: Vec<PathBuf>) -> usize {
    let mut started = 0;
    let (secret, jobs) = {
        let mut s = lock(shared);
        let secret = s.data.lab_secret.clone();
        let mut jobs = Vec::new();
        for id in &targets {
            let Some(c) = s.clients.get(id) else { continue };
            if !c.online {
                continue;
            }
            let addr = format!("{}:{}", c.ip, c.file_port);
            let host = c.hostname.clone();
            let mut idxs = Vec::new();
            for f in &files {
                let total = std::fs::metadata(f).map(|m| m.len()).unwrap_or(0);
                s.transfers.push(TransferJob {
                    target: host.clone(),
                    file: f.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(),
                    sent: 0,
                    total,
                    status: TStatus::Running,
                });
                idxs.push((s.transfers.len() - 1, f.clone()));
            }
            jobs.push((addr, idxs));
        }
        (secret, jobs)
    };
    for (addr, idxs) in jobs {
        started += 1;
        let sh = shared.clone();
        let secret = secret.clone();
        thread::spawn(move || {
            for (idx, path) in idxs {
                let mut last = std::time::Instant::now();
                let res = transfer::send_file(&addr, kilitx_common::CLIENT_FILE_PORT, &secret, "Öğretmen", &path, |sent, total| {
                    if last.elapsed() > Duration::from_millis(100) || sent == total {
                        last = std::time::Instant::now();
                        let mut s = lock(&sh);
                        if let Some(j) = s.transfers.get_mut(idx) {
                            j.sent = sent;
                            j.total = total;
                        }
                        s.repaint();
                    }
                });
                let mut s = lock(&sh);
                if let Some(j) = s.transfers.get_mut(idx) {
                    j.status = match res {
                        Ok(()) => TStatus::Done,
                        Err(e) => TStatus::Failed(e),
                    };
                }
                s.repaint();
            }
        });
    }
    started
}
