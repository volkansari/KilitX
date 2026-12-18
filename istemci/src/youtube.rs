//! Kilit ekranında YouTube videoları.
//!
//! YouTube linki ffmpeg'in açabileceği bir video adresi değildir. yt-dlp aracı linki o anki
//! görüntü (ve ses) akışlarının adreslerine çevirir; video yine indirilmeden ffmpeg ile akıtılır.
//! Adresler birkaç saat geçerli olduğundan her gösterimde yeniden çözülür.
//!
//! yt-dlp, kilit ekranı listesinde YouTube linki olunca resmî sürüm sayfasından (GitHub) indirilir,
//! SHA-256 özeti doğrulanır ve günde bir kez kendini günceller (YouTube değiştikçe eski sürümler
//! çalışmaz). İndirilemezse sistemde kurulu `yt-dlp` denenir.

use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use kilitx_common::tr;
use sha2::{Digest, Sha256};

const RELEASE_URL: &str = "https://github.com/yt-dlp/yt-dlp/releases/latest/download/";
/// Bu kadar zamandan eski yt-dlp kendini günceller.
const UPDATE_EVERY: Duration = Duration::from_secs(24 * 3600);
/// Linki çözmek bu süreyi geçerse video atlanır.
const RESOLVE_TIMEOUT: Duration = Duration::from_secs(60);
/// İndirilen yt-dlp en fazla bu boyutta olabilir.
const MAX_SIZE: u64 = 100 * 1024 * 1024;

/// Bu sistem için yt-dlp'nin resmî sürüm dosyası.
fn asset() -> Option<&'static str> {
    if cfg!(all(windows, target_arch = "x86_64")) || cfg!(all(windows, target_arch = "aarch64")) {
        Some("yt-dlp.exe")
    } else if cfg!(all(windows, target_arch = "x86")) {
        Some("yt-dlp_x86.exe")
    } else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        Some("yt-dlp_linux")
    } else if cfg!(all(target_os = "linux", target_arch = "aarch64")) {
        Some("yt-dlp_linux_aarch64")
    } else {
        None
    }
}

fn exe_name() -> &'static str {
    if cfg!(windows) {
        "yt-dlp.exe"
    } else {
        "yt-dlp"
    }
}

/// KilitX'in indirdiği yt-dlp.
fn local_path() -> PathBuf {
    kilitx_common::util::data_dir().join("araclar").join(exe_name())
}

/// Kullanılacak yt-dlp: indirilen, programın yanındaki ya da PATH'teki.
pub fn program() -> PathBuf {
    let local = local_path();
    if local.is_file() {
        return local;
    }
    if let Some(p) = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.join(exe_name()))).filter(|p| p.is_file()) {
        return p;
    }
    PathBuf::from(exe_name())
}

/// Konsol penceresi açmadan çalışan yt-dlp komutu.
fn command(prog: &Path) -> Command {
    #[allow(unused_mut)]
    let mut cmd = Command::new(prog);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    // Kullanıcının yt-dlp ayar dosyaları biçimi değiştirmesin; çıktı UTF-8 olsun.
    cmd.arg("--ignore-config").env("PYTHONIOENCODING", "utf-8").stdin(Stdio::null());
    cmd
}

/// yt-dlp biçim seçimi: zayıf bilgisayarlar için en fazla 720p, önce kolay çözülen H.264.
pub fn format(sound: bool) -> &'static str {
    if sound {
        "bv*[height<=720][vcodec^=avc1]+ba[acodec^=mp4a]/bv*[height<=720]+ba/b[height<=720]/b"
    } else {
        "bv*[height<=720][vcodec^=avc1]/bv*[height<=720]/b[height<=720]/b"
    }
}

/// `yt-dlp -g` çıktısı: görüntü adresi ve (ayrı akışsa) ses adresi.
pub fn parse_urls(out: &str) -> Option<(String, Option<String>)> {
    let mut lines = out.lines().map(str::trim).filter(|l| l.starts_with("http://") || l.starts_with("https://"));
    let video = lines.next()?.to_string();
    Some((video, lines.next().map(str::to_string)))
}

/// YouTube linkini oynatılabilir adreslere çevirir: (görüntü, ses). Ses ayrı akış değilse
/// görüntü adresi sesi de taşır (`None`). Arka plan iş parçacığında çağrılmalıdır.
pub fn resolve(url: &str, sound: bool) -> Result<(String, Option<String>), String> {
    let prog = program();
    let mut child = command(&prog)
        .args(["--no-playlist", "--no-warnings", "-f", format(sound), "-g", "--"])
        .arg(url)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| match e.kind() {
            io::ErrorKind::NotFound => tr!("yt-dlp bulunamadı").to_string(),
            _ => e.to_string(),
        })?;
    let read = |r: Option<Box<dyn Read + Send>>| {
        thread::spawn(move || {
            let mut s = String::new();
            if let Some(mut r) = r {
                let _ = r.read_to_string(&mut s);
            }
            s
        })
    };
    let out = read(child.stdout.take().map(|r| Box::new(r) as Box<dyn Read + Send>));
    let err = read(child.stderr.take().map(|r| Box::new(r) as Box<dyn Read + Send>));
    let started = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break s,
            Ok(None) if started.elapsed() > RESOLVE_TIMEOUT => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(tr!("YouTube linki zamanında çözülemedi").into());
            }
            Ok(None) => thread::sleep(Duration::from_millis(100)),
            Err(e) => return Err(e.to_string()),
        }
    };
    let (out, err) = (out.join().unwrap_or_default(), err.join().unwrap_or_default());
    match parse_urls(&out) {
        Some(urls) if status.success() => Ok(urls),
        _ => {
            let why = err.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("").trim().to_string();
            Err(if why.is_empty() { tr!("YouTube linki çözülemedi").into() } else { why })
        }
    }
}

fn modified(p: &Path) -> Option<SystemTime> {
    fs::metadata(p).and_then(|m| m.modified()).ok()
}

/// Güncelleme zamanını tutan dosya.
fn stamp_path() -> PathBuf {
    local_path().with_extension("guncellendi")
}

fn touch_stamp() {
    let _ = fs::write(stamp_path(), b"");
}

/// SHA2-256SUMS dosyasında `name` için özeti bulur.
pub fn sum_for(sums: &str, name: &str) -> Option<String> {
    sums.lines().find_map(|l| {
        let (hash, file) = l.trim().split_once(char::is_whitespace)?;
        (file.trim().trim_start_matches('*') == name && hash.len() == 64).then(|| hash.to_ascii_lowercase())
    })
}

/// yt-dlp'yi resmî sürüm sayfasından indirir ve özetini doğrular.
fn download() -> Result<(), String> {
    let name = asset().ok_or_else(|| tr!("Bu sistem için yt-dlp yok").to_string())?;
    let agent = kilitx_common::gdrive::https_agent(Duration::from_secs(120));
    let sums = agent
        .get(&format!("{RELEASE_URL}SHA2-256SUMS"))
        .call()
        .map_err(|e| e.to_string())?
        .into_string()
        .map_err(|e| e.to_string())?;
    let want = sum_for(&sums, name).ok_or_else(|| tr!("yt-dlp özeti bulunamadı").to_string())?;
    let mut data = Vec::new();
    agent
        .get(&format!("{RELEASE_URL}{name}"))
        .call()
        .map_err(|e| e.to_string())?
        .into_reader()
        .take(MAX_SIZE)
        .read_to_end(&mut data)
        .map_err(|e| e.to_string())?;
    if hex::encode(Sha256::digest(&data)) != want {
        return Err(tr!("İndirilen yt-dlp doğrulanamadı (özet uyuşmuyor)").into());
    }
    let dest = local_path();
    if let Some(dir) = dest.parent() {
        fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let tmp = dest.with_extension("indiriliyor");
    fs::write(&tmp, &data).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&tmp, fs::Permissions::from_mode(0o755)).map_err(|e| e.to_string())?;
    }
    fs::rename(&tmp, &dest).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        e.to_string()
    })
}

/// yt-dlp'nin kendini güncellemesi (`-U`); en fazla iki dakika beklenir.
fn self_update() -> Result<(), String> {
    let mut child = command(&local_path()).arg("-U").stdout(Stdio::null()).stderr(Stdio::null()).spawn().map_err(|e| e.to_string())?;
    let started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(s)) if s.success() => return Ok(()),
            Ok(Some(s)) => return Err(format!("yt-dlp -U: {s}")),
            Ok(None) if started.elapsed() > Duration::from_secs(120) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("yt-dlp -U zaman aşımı".into());
            }
            Ok(None) => thread::sleep(Duration::from_millis(200)),
            Err(e) => return Err(e.to_string()),
        }
    }
}

static RUNNING: AtomicBool = AtomicBool::new(false);

/// yt-dlp yoksa indirir, eskiyse günceller (arka planda). Sonuç `log` ile bildirilir; yapılacak
/// bir şey yoksa sessizdir.
pub fn ensure(log: impl Fn(String) + Send + 'static) {
    if RUNNING.swap(true, Ordering::SeqCst) {
        return;
    }
    thread::spawn(move || {
        let local = local_path();
        if !local.is_file() {
            match download() {
                Ok(()) => {
                    touch_stamp();
                    log(tr!("▶ YouTube videoları için yt-dlp indirildi").into());
                }
                Err(e) => log(tr!("▶ yt-dlp indirilemedi; YouTube videoları gösterilemeyebilir: {hata}", hata = e)),
            }
        } else {
            let last = modified(&stamp_path()).or_else(|| modified(&local));
            let old = last.and_then(|t| t.elapsed().ok()).is_none_or(|age| age > UPDATE_EVERY);
            if old {
                // Başarısız olsa da bir gün sonra yeniden denenir (her 10 dakikada değil).
                touch_stamp();
                if let Err(e) = self_update() {
                    log(tr!("▶ yt-dlp güncellenemedi: {hata}", hata = e));
                }
            }
        }
        RUNNING.store(false, Ordering::SeqCst);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_resolved_urls() {
        assert_eq!(parse_urls("https://v.example/a\n"), Some(("https://v.example/a".into(), None)));
        assert_eq!(
            parse_urls("https://v.example/video\r\nhttps://v.example/ses\n"),
            Some(("https://v.example/video".into(), Some("https://v.example/ses".into())))
        );
        assert_eq!(parse_urls("ERROR: Video unavailable\n"), None);
        assert_eq!(parse_urls(""), None);
    }

    #[test]
    fn checksum_lookup() {
        let sums = format!("{}  yt-dlp\n{}  yt-dlp.exe\n{} *yt-dlp_linux\n", "a".repeat(64), "B".repeat(64), "c".repeat(64));
        assert_eq!(sum_for(&sums, "yt-dlp.exe"), Some("b".repeat(64)));
        assert_eq!(sum_for(&sums, "yt-dlp_linux"), Some("c".repeat(64)));
        assert_eq!(sum_for(&sums, "yt-dlp_macos"), None);
        assert!(asset().is_some());
    }

    #[test]
    fn formats() {
        assert!(format(true).contains("+ba"));
        assert!(!format(false).contains("+ba"));
    }
}
