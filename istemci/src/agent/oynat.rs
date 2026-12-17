//! Kilit açıkken müzik / video oynatma (bkz. [`kilitx_common::oynat`]): dosyayı panelden ya da buluttan
//! indirir, oynatıcı sürecini (`crate::oynatici`) yönetir ve durumu panele bildirir.

use std::fs::{self, File};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::thread;
use std::time::{Duration, SystemTime};

use kilitx_common::bulut::{decode_key, download_parts, Rtdb};
use kilitx_common::oynat::*;
use kilitx_common::protocol::ToServer;
use kilitx_common::transfer::fetch_file;
use kilitx_common::util::play_cache_dir;
use kilitx_common::{tr, SERVER_FILE_PORT};

use super::{lock, Agent, AgentRef};
use crate::oynatici::Acilis;

/// Önbellek bundan büyükse en uzun süredir oynatılmayan dosyalar silinir.
const CACHE_LIMIT: u64 = 2 * 1024 * 1024 * 1024;
/// İnmekte olan dosyaların uzantısı
const TEMP_EXT: &str = "iniyor";

pub struct Oynatma {
    /// Her oynatmada artar; eski indirmenin / sürecin sonucu yeniyle karışmasın
    gen: u64,
    /// Panelin verdiği numara (telefondan başlatılanda 0)
    is_no: u64,
    oge: OynatOge,
    ayar: OynatmaAyari,
    /// İnince `Baslat` komutunu bekle
    wait: bool,
    /// İndirilmiş dosya
    path: Option<PathBuf>,
    child: Option<(Child, ChildStdin)>,
}

/// Dosyanın önbellekteki adı (aynı içerik yeniden indirilmez). Ağdan gelen alanlara güvenilmez.
fn cache_name(oge: &OynatOge, bulut: Option<&BulutYukleme>) -> String {
    let clean = |s: &str| s.chars().filter(char::is_ascii_alphanumeric).take(64).collect::<String>();
    let ext = clean(oge.ad.rsplit('.').next().unwrap_or("")).to_ascii_lowercase();
    match bulut {
        Some(b) => format!("b-{}.{ext}", clean(&b.ozet)),
        None => format!("p-{}-{}.{ext}", oge.no, clean(&oge.etiket)),
    }
}

/// Önbelleği `limit` bayta indirir (en eskiler silinir) ve yarım kalmış indirmeleri temizler. `keep` silinmez.
fn prune(dir: &Path, keep: &Path, limit: u64) {
    let Ok(entries) = fs::read_dir(dir) else { return };
    let now = SystemTime::now();
    let mut files: Vec<(SystemTime, u64, PathBuf)> = Vec::new();
    for e in entries.flatten() {
        let Ok(md) = e.metadata() else { continue };
        let (path, time) = (e.path(), md.modified().unwrap_or(now));
        if !md.is_file() || path == keep {
            continue;
        }
        if path.extension().is_some_and(|x| x == TEMP_EXT || x == "part") {
            if now.duration_since(time).is_ok_and(|d| d > Duration::from_secs(6 * 3600)) {
                let _ = fs::remove_file(&path);
            }
            continue;
        }
        files.push((time, md.len(), path));
    }
    files.sort();
    let mut total: u64 = files.iter().map(|f| f.1).sum();
    for (_, len, path) in files {
        if total <= limit {
            break;
        }
        if fs::remove_file(&path).is_ok() {
            total -= len;
        }
    }
}

fn is_ready(path: &Path, size: u64) -> bool {
    fs::metadata(path).is_ok_and(|m| m.is_file() && m.len() == size)
}

impl Agent {
    fn report_play(&self, d: OynatmaDurumu) {
        // Eski panel bu mesajı bilmez ve bağlantıyı keser.
        if self.welcomed && self.cfg.bundle.as_ref().is_some_and(|b| b.oynatma) {
            self.send(ToServer::Oynatma(d));
        }
    }

    fn play_status(&self, hal: OynatmaHali, mesaj: &str) {
        if let Some(p) = &self.oynatma {
            self.report_play(OynatmaDurumu { is_no: p.is_no, hal, ad: p.oge.ad.clone(), mesaj: mesaj.into(), ..Default::default() });
        }
    }

    fn end_play(&mut self) {
        if let Some((mut child, stdin)) = self.oynatma.take().and_then(|p| p.child) {
            drop(stdin);
            let _ = child.kill();
            let _ = child.wait();
        }
    }

    /// Oynatmayı (ya da indirmeyi) bitirir.
    pub(super) fn stop_play(&mut self, why: &str) {
        if self.oynatma.is_some() {
            self.play_status(OynatmaHali::Durduruldu, why);
            self.end_play();
        }
    }

    fn fail_play(&mut self, why: &str) {
        self.play_status(OynatmaHali::Hata, why);
        if let Some(p) = &self.oynatma {
            self.log(tr!("▶ {dosya} oynatılamadı: {neden}", dosya = p.oge.ad, neden = why));
        }
        self.end_play();
    }

    /// Tam ekran video oynuyor mu (ders sayacı üstünü kapatmasın)?
    pub(super) fn video_fullscreen(&self) -> bool {
        self.oynatma.as_ref().is_some_and(|p| p.child.is_some() && p.ayar.tam_ekran && !is_audio(&p.oge.ad))
    }

    fn spawn_player(&mut self, me: &AgentRef) {
        if self.locked {
            return self.fail_play(tr!("Bilgisayar kilitli; yalnızca kilit açıkken oynatılır"));
        }
        let Some(p) = &mut self.oynatma else { return };
        let Some(yol) = p.path.clone() else { return };
        let open = Acilis { yol, ad: p.oge.ad.clone(), ayar: p.ayar.clone() };
        match spawn_process(&open) {
            Ok((child, stdin, stdout)) => {
                let (me, gen) = (me.clone(), p.gen);
                p.child = Some((child, stdin));
                thread::spawn(move || read_player(&me, gen, stdout));
            }
            Err(e) => self.fail_play(&e.to_string()),
        }
    }

    /// Panelden ya da telefondan gelen oynatıcı komutu.
    pub(super) fn play_command(&mut self, me: &AgentRef, k: OynaticiKomutu) {
        let Some(p) = &mut self.oynatma else { return };
        match &k {
            OynaticiKomutu::Durdur => return self.stop_play(""),
            OynaticiKomutu::Baslat => {
                // Hâlâ iniyorsa beklemeden, inince başlar.
                if std::mem::take(&mut p.wait) && p.path.is_some() {
                    self.spawn_player(me);
                }
                return;
            }
            OynaticiKomutu::Ses { duzey } => p.ayar.ses = (*duzey).min(100),
            OynaticiKomutu::TamEkran { acik } => p.ayar.tam_ekran = *acik,
            _ => {}
        }
        if let Some((_, stdin)) = &mut p.child {
            let line = serde_json::to_string(&k).unwrap_or_default();
            let _ = writeln!(stdin, "{line}").and_then(|_| stdin.flush());
        }
    }
}

fn spawn_process(open: &Acilis) -> std::io::Result<(Child, ChildStdin, ChildStdout)> {
    let exe = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("kilitx-istemci"));
    let mut child = Command::new(exe).arg("oynatici").stdin(Stdio::piped()).stdout(Stdio::piped()).spawn()?;
    let (Some(mut stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
        let _ = child.kill();
        return Err(std::io::Error::other("stdin / stdout"));
    };
    writeln!(stdin, "{}", serde_json::to_string(open).unwrap_or_default())?;
    stdin.flush()?;
    Ok((child, stdin, stdout))
}

/// Oynatmayı başlatır; süren oynatma varsa yerine geçer. `bulut` yoksa dosya panelden çekilir.
pub fn start(me: &AgentRef, is_no: u64, oge: OynatOge, ayar: OynatmaAyari, bulut: Option<BulutYukleme>, wait: bool) {
    let gen = {
        let mut a = lock(me);
        a.end_play();
        a.oynatma_gen += 1;
        let gen = a.oynatma_gen;
        a.oynatma = Some(Oynatma { gen, is_no, oge: oge.clone(), ayar, wait, path: None, child: None });
        if a.locked {
            return a.fail_play(tr!("Bilgisayar kilitli; yalnızca kilit açıkken oynatılır"));
        }
        if !is_playable(&oge.ad) {
            return a.fail_play(tr!("Desteklenmeyen dosya türü"));
        }
        if !crate::media_player::ffmpeg_available() {
            return a.fail_play(tr!("ffmpeg bulunamadı"));
        }
        a.play_status(OynatmaHali::Indiriliyor, "");
        gen
    };
    let me = me.clone();
    thread::spawn(move || {
        let res = obtain(&me, gen, &oge, bulut.as_ref());
        let mut a = lock(&me);
        // Bu arada durdurulduysa ya da başka bir dosya istendiyse sonuç geçersizdir.
        let Some(p) = a.oynatma.as_mut().filter(|p| p.gen == gen) else { return };
        match res {
            Ok(path) => {
                p.path = Some(path);
                if p.wait {
                    a.play_status(OynatmaHali::Hazir, "");
                } else {
                    a.spawn_player(&me);
                }
            }
            Err(e) => a.fail_play(&e),
        }
    });
}

/// Dosyayı önbellekten verir ya da indirir.
fn obtain(me: &AgentRef, gen: u64, oge: &OynatOge, bulut: Option<&BulutYukleme>) -> Result<PathBuf, String> {
    let dir = play_cache_dir();
    let path = dir.join(cache_name(oge, bulut));
    if is_ready(&path, oge.boyut) {
        // Son kullanım zamanı: önbellek temizliği en eskileri siler.
        if let Ok(f) = File::options().append(true).open(&path) {
            let _ = f.set_modified(SystemTime::now());
        }
        return Ok(path);
    }
    prune(&dir, &path, CACHE_LIMIT.saturating_sub(oge.boyut));
    // Aynı dosya peş peşe istenirse indirmeler birbirinin dosyasına yazmasın.
    let tmp = dir.join(format!("{}-{gen}.{TEMP_EXT}", std::process::id()));
    let res = download(me, oge, bulut, &tmp).and_then(|_| {
        // Başka bir istek dosyayı bu arada indirdiyse ve oynatıyorsa üzerine yazılamayabilir; içerik aynıdır.
        fs::rename(&tmp, &path).or_else(|e| if is_ready(&path, oge.boyut) { Ok(()) } else { Err(e.to_string()) })
    });
    let _ = fs::remove_file(&tmp);
    res.map(|_| path)
}

fn download(me: &AgentRef, oge: &OynatOge, bulut: Option<&BulutYukleme>, dest: &Path) -> Result<(), String> {
    if let Some(b) = bulut {
        let c = lock(me).cfg.bundle.as_ref().and_then(|b| b.bulut.clone()).ok_or(tr!("mobil köprü kapalı"))?;
        let kt = decode_key(&c.kt).ok_or(tr!("bozuk kayıt"))?;
        let data = download_parts(&Rtdb::new(&c.sid, &c.db), &c.sid, &[kt], oge.boyut, &b.yukleme, b.parca, &b.ozet)?;
        return fs::write(dest, data).map_err(|e| e.to_string());
    }
    let (server, secret) = {
        let a = lock(me);
        match (a.server_ip, a.cfg.bundle.as_ref()) {
            (Some(ip), Some(b)) if a.to_server.is_some() => (ip.to_string(), b.lab_secret.clone()),
            _ => return Err(tr!("Bu dosya yönetim panelinde; panel açık ve bağlı olmalı").into()),
        }
    };
    let n = fetch_file(&server, SERVER_FILE_PORT, &secret, PLAY_FETCH_FOLDER, &oge.no.to_string(), dest)?;
    if n != oge.boyut {
        return Err(tr!("{baslik}: boyut uyuşmuyor ({gelen} / {beklenen})", baslik = oge.ad, gelen = n, beklenen = oge.boyut));
    }
    Ok(())
}

/// Oynatıcı sürecinin durum satırlarını panele iletir; süreç bitince oynatmayı kapatır.
fn read_player(me: &AgentRef, gen: u64, stdout: ChildStdout) {
    let mut first = true;
    for line in BufReader::new(stdout).lines().map_while(Result::ok) {
        let Ok(mut d) = serde_json::from_str::<OynatmaDurumu>(&line) else { continue };
        let mut a = lock(me);
        let Some(p) = a.oynatma.as_ref().filter(|p| p.gen == gen) else { return };
        if d.hal == OynatmaHali::Hata {
            return a.fail_play(&d.mesaj);
        }
        d.is_no = p.is_no;
        d.ad = p.oge.ad.clone();
        if std::mem::take(&mut first) {
            a.log(tr!("▶ Oynatılıyor: {dosya}", dosya = d.ad));
        }
        let over = d.hal.over();
        a.report_play(d);
        if over {
            return a.end_play();
        }
    }
    let mut a = lock(me);
    if a.oynatma.as_ref().is_some_and(|p| p.gen == gen) {
        a.fail_play(tr!("Oynatıcı beklenmedik biçimde kapandı"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cache_names_are_safe() {
        let oge = OynatOge { no: 7, ad: "../../Şarkı.MP3".into(), boyut: 5, etiket: "../ab12".into() };
        assert_eq!(cache_name(&oge, None), "p-7-ab12.mp3");
        let b = BulutYukleme { yukleme: "u".into(), parca: 1, ozet: "ab/..\\cd".into() };
        assert_eq!(cache_name(&oge, Some(&b)), "b-abcd.mp3");
    }

    #[test]
    fn cache_is_pruned_oldest_first() {
        let dir = std::env::temp_dir().join(format!("kilitx-oynat-onbellek-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        for (i, n) in ["a.mp3", "b.mp3", "c.mp3"].iter().enumerate() {
            let f = File::create(dir.join(n)).unwrap();
            f.set_len(100).unwrap();
            f.set_modified(SystemTime::now() - Duration::from_secs(1000 - i as u64 * 100)).unwrap();
        }
        prune(&dir, &dir.join("a.mp3"), 100);
        let left = |n: &str| dir.join(n).exists();
        assert!(left("a.mp3") && !left("b.mp3") && left("c.mp3"));
        let _ = fs::remove_dir_all(&dir);
    }
}
