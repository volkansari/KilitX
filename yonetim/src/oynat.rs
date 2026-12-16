//! Müzik / video oynatma (bkz. [`kilitx_common::oynat`]): panelin oynatma listesi ve bilgisayarlarda hep
//! birlikte başlatma. Dosyalar kopyalanmaz; bilgisayarlar yerel ağdan özgün dosyayı indirir.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, UNIX_EPOCH};

use kilitx_common::crypto::sha256_hex;
use kilitx_common::oynat::*;
use kilitx_common::protocol::ToClient;
use kilitx_common::tr;
use serde::{Deserialize, Serialize};

use crate::state::{lock, ClientConn, Shared, SharedRef};

/// İndirmesi uzun süren bilgisayarlar bundan fazla beklenmez; ötekiler başlar, onlar inince katılır.
const WAIT_LIMIT: Duration = Duration::from_secs(180);

/// Oynatma listesindeki dosya. Dosya bulunamıyorsa `oge.boyut` 0'dır.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct OynatmaDosyasi {
    pub oge: OynatOge,
    pub yol: PathBuf,
}

/// Dosyaların inmesi beklenen, henüz başlamamış oynatma.
pub struct PlayWait {
    is_no: u64,
    targets: Vec<String>,
    since: Instant,
}

/// Gönderim sonucu: oynatılan ve atlanan bilgisayarlar.
#[derive(Debug, Default, PartialEq)]
pub struct PlayReport {
    pub sent: usize,
    pub locked: usize,
    /// Oynatmayı bilmeyen eski istemciler
    pub old: usize,
    pub no_ffmpeg: usize,
}

/// Dosyanın boyutu ve içerik etiketi (boyut ve değişme zamanı değişince değişir; yolu açığa vurmaz).
fn stat(path: &Path) -> (u64, String) {
    let Ok(md) = std::fs::metadata(path).map_err(|_| ()).and_then(|m| if m.is_file() { Ok(m) } else { Err(()) }) else {
        return (0, String::new());
    };
    let time = md.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_nanos());
    let tag = sha256_hex(format!("{}|{}|{time}", path.display(), md.len()).as_bytes());
    (md.len(), tag.chars().take(16).collect())
}

/// Dosyaları listeye ekler; (eklenen sayısı, hatalar).
pub fn add(sh: &SharedRef, paths: &[PathBuf]) -> (usize, Vec<String>) {
    let (mut added, mut errors) = (0, Vec::new());
    for p in paths {
        let ad = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        if !is_playable(&ad) {
            errors.push(tr!("{dosya}: desteklenmeyen dosya türü", dosya = ad));
            continue;
        }
        let (boyut, etiket) = stat(p);
        let mut s = lock(sh);
        if boyut == 0 || s.data.oynatma.iter().any(|d| d.yol == *p) {
            continue;
        }
        let no = s.next_id();
        s.data.oynatma.push(OynatmaDosyasi { oge: OynatOge { no, ad, boyut, etiket }, yol: p.clone() });
        s.save();
        added += 1;
    }
    (added, errors)
}

/// Değişen / silinen dosyaların bilgisini yeniler. Disk okuması ortak durum kilitliyken yapılmaz.
pub fn refresh(sh: &SharedRef) {
    let list = lock(sh).data.oynatma.clone();
    for d in list {
        let (boyut, etiket) = stat(&d.yol);
        if (boyut, &etiket) != (d.oge.boyut, &d.oge.etiket) {
            if let Some(x) = lock(sh).data.oynatma.iter_mut().find(|x| x.oge.no == d.oge.no) {
                x.oge.boyut = boyut;
                x.oge.etiket = etiket;
            }
        }
    }
}

/// Bilgisayarların indirebileceği dosya: yalnızca listedekiler, numarasıyla.
pub fn fetch_path(sh: &SharedRef, name: &str) -> Option<PathBuf> {
    let no: u64 = name.parse().ok()?;
    let p = lock(sh).data.oynatma.iter().find(|d| d.oge.no == no).map(|d| d.yol.clone())?;
    p.is_file().then_some(p)
}

/// Bilgisayarda şu an oynatma (ya da indirme) sürüyor mu?
pub fn active(c: &ClientConn) -> bool {
    c.online && c.ext.oynatma.as_ref().is_some_and(|d| !d.hal.over())
}

/// Oynatma komutunu gönderir. `together`: herkes dosyayı indirince hep birlikte başlar.
pub fn play(sh: &SharedRef, ids: &[String], no: u64, ayar: OynatmaAyari, together: bool) -> Result<PlayReport, String> {
    refresh(sh);
    let mut s = lock(sh);
    let oge = s.data.oynatma.iter().find(|d| d.oge.no == no).map(|d| d.oge.clone()).ok_or(tr!("Listeden bir dosya seçin."))?;
    if oge.boyut == 0 {
        return Err(tr!("{dosya} bulunamadı; taşınmış ya da silinmiş olabilir.", dosya = oge.ad));
    }
    let is_no = s.next_id();
    let mut r = PlayReport::default();
    let mut targets = Vec::new();
    for id in ids {
        let Some(c) = s.clients.get_mut(id).filter(|c| c.online) else { continue };
        if !c.ext.info.oynatma {
            r.old += 1;
        } else if c.locked {
            r.locked += 1;
        } else if !c.ext.info.ffmpeg {
            r.no_ffmpeg += 1;
        } else {
            c.ext.oynatma = Some(OynatmaDurumu { is_no, ad: oge.ad.clone(), ..Default::default() });
            targets.push(id.clone());
        }
    }
    // Tek bilgisayarda beklenecek kimse yok.
    let bekle = together && targets.len() > 1;
    r.sent = s.send_to(&targets, ToClient::Oynat { is_no, oge: oge.clone(), ayar, bekle });
    if r.sent > 0 {
        s.log(tr!("▶ {dosya}: {n} bilgisayara gönderildi", dosya = oge.ad, n = r.sent));
        s.play_wait = bekle.then(|| PlayWait { is_no, targets, since: Instant::now() });
    }
    s.save();
    Ok(r)
}

/// Bekleyen bilgisayarların hepsi hazırsa (ya da süre dolduysa / `now` ise) oynatmayı başlatır.
pub fn advance(s: &mut Shared, now: bool) {
    let Some(w) = &s.play_wait else { return };
    // Bağlantısı kopan, kilitlenen ya da hata veren bilgisayar beklenmez.
    let downloading = |id: &String| {
        s.clients.get(id).is_some_and(|c| {
            c.online && c.ext.oynatma.as_ref().is_some_and(|d| d.is_no == w.is_no && d.hal == OynatmaHali::Indiriliyor)
        })
    };
    if !now && w.since.elapsed() < WAIT_LIMIT && w.targets.iter().any(downloading) {
        return;
    }
    // Bu arada telefondan başka bir şey başlatılan bilgisayara dokunulmaz.
    let ids: Vec<String> = w
        .targets
        .iter()
        .filter(|id| s.clients.get(*id).is_some_and(|c| active(c) && c.ext.oynatma.as_ref().is_some_and(|d| d.is_no == w.is_no)))
        .cloned()
        .collect();
    s.play_wait = None;
    s.send_to(&ids, ToClient::Oynatici(OynaticiKomutu::Baslat));
}

/// Kaç bilgisayarın indirmesi bekleniyor (beklenen oynatma yoksa `None`)?
pub fn waiting(s: &Shared) -> Option<usize> {
    let w = s.play_wait.as_ref()?;
    Some(
        w.targets
            .iter()
            .filter(|id| {
                s.clients.get(*id).is_some_and(|c| active(c) && c.ext.oynatma.as_ref().is_some_and(|d| d.hal == OynatmaHali::Indiriliyor))
            })
            .count(),
    )
}

/// Oynatan bilgisayarlara komut gönderir (`only`: yalnızca bu bilgisayar).
pub fn command(s: &mut Shared, only: Option<&str>, k: OynaticiKomutu) {
    let ids: Vec<String> = s.clients.values().filter(|c| active(c) && only.is_none_or(|o| o == c.id)).map(|c| c.id.clone()).collect();
    if only.is_none() && k == OynaticiKomutu::Durdur {
        s.play_wait = None;
    }
    s.send_to(&ids, ToClient::Oynatici(k));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::ClientExt;
    use kilitx_common::protocol::ClientInfo;
    use std::sync::mpsc::{channel, Receiver};

    fn client(s: &mut Shared, id: &str, locked: bool, oynatma: bool, ffmpeg: bool) -> Receiver<ToClient> {
        let (tx, rx) = channel();
        let info = ClientInfo { oynatma, ffmpeg, ..Default::default() };
        s.clients.insert(
            id.into(),
            ClientConn {
                id: id.into(),
                hostname: id.into(),
                ip: String::new(),
                os: String::new(),
                version: String::new(),
                group: String::new(),
                file_port: 0,
                locked,
                unlocked_by: None,
                online: true,
                tx: Some(tx),
                conn_no: 0,
                ext: ClientExt { info, ..Default::default() },
            },
        );
        rx
    }

    fn set(s: &mut Shared, id: &str, hal: OynatmaHali) {
        s.clients.get_mut(id).unwrap().ext.oynatma.as_mut().unwrap().hal = hal;
        advance(s, false);
    }

    #[test]
    fn plays_together_and_skips_unfit_computers() {
        let dir = std::env::temp_dir().join(format!("kilitx-oynat-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("şarkı.mp3");
        std::fs::write(&file, b"abc").unwrap();
        let sh = Shared::for_test(dir.join("yonetim.json"));
        let (n, errors) = add(&sh, &[file.clone(), file.clone(), dir.join("belge.pdf")]);
        assert_eq!((n, errors.len()), (1, 1));
        let no = lock(&sh).data.oynatma[0].oge.no;
        assert_eq!(fetch_path(&sh, &no.to_string()), Some(file.clone()));
        assert!(fetch_path(&sh, "999").is_none() && fetch_path(&sh, "../x").is_none());

        let (a, b, locked, old, bare) = {
            let mut s = lock(&sh);
            (
                client(&mut s, "a", false, true, true),
                client(&mut s, "b", false, true, true),
                client(&mut s, "locked", true, true, true),
                client(&mut s, "old", false, false, false),
                client(&mut s, "bare", false, true, false),
            )
        };
        let ids: Vec<String> = ["a", "b", "locked", "old", "bare"].map(String::from).to_vec();
        let r = play(&sh, &ids, no, OynatmaAyari::default(), true).unwrap();
        assert_eq!(r, PlayReport { sent: 2, locked: 1, old: 1, no_ffmpeg: 1 });
        // Eski istemci bilmediği mesajda bağlantıyı keser: hiçbir şey gönderilmemeli.
        assert!(old.try_recv().is_err() && locked.try_recv().is_err() && bare.try_recv().is_err());
        assert!(matches!(a.try_recv(), Ok(ToClient::Oynat { bekle: true, .. })));
        assert!(matches!(b.try_recv(), Ok(ToClient::Oynat { bekle: true, .. })));

        let start = |r: &Receiver<ToClient>| matches!(r.try_recv(), Ok(ToClient::Oynatici(OynaticiKomutu::Baslat)));
        let mut s = lock(&sh);
        set(&mut s, "a", OynatmaHali::Hazir);
        assert_eq!(waiting(&s), Some(1));
        assert!(!start(&a));
        set(&mut s, "b", OynatmaHali::Hazir);
        assert!(start(&a) && start(&b) && waiting(&s).is_none());
        drop(s);

        // Biri hata verirse ya da bağlantısı koparsa öteki beklemez.
        play(&sh, &ids, no, OynatmaAyari::default(), true).unwrap();
        let _ = (a.try_recv(), b.try_recv());
        let mut s = lock(&sh);
        set(&mut s, "a", OynatmaHali::Hazir);
        set(&mut s, "b", OynatmaHali::Hata);
        assert!(start(&a) && !start(&b));
        drop(s);

        // Silinen dosya açıkça bildirilir.
        std::fs::remove_file(&file).unwrap();
        assert!(play(&sh, &ids, no, OynatmaAyari::default(), true).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
