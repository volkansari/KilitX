//! Uzak terminal komutunu çalıştırır (servis, yönetici yetkisiyle). Doğrulama `kilitx_common::terminal`da.

use std::io::{BufRead, BufReader, Read};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use kilitx_common::terminal::{bilgi, TerminalKomut, EN_FAZLA_CIKTI, EN_FAZLA_SURE, KLASOR_ISARETI};
use kilitx_common::tr;

/// Çıktı en fazla bu aralıkla ya da bu boyutta parçalar hâlinde bildirilir.
const PARCA_SURESI: Duration = Duration::from_millis(250);
const PARCA_BOYUTU: usize = 16 * 1024;

fn komut(k: &TerminalKomut) -> Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let bytes: Vec<u8> = kilitx_common::terminal::ps_betigi(k).encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
        let mut c = Command::new("powershell.exe");
        c.args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-EncodedCommand", &kilitx_common::b64::encode(&bytes)]);
        c.creation_flags(0x0800_0000);
        c
    }
    #[cfg(not(windows))]
    {
        use std::os::unix::process::CommandExt;
        let mut c = Command::new("sh");
        c.arg("-c").arg(kilitx_common::terminal::sh_betigi(k));
        c.env("HOME", "/root").env("TERM", "dumb");
        // Durdurulunca komutun başlattığı süreçler de bitsin.
        c.process_group(0);
        c
    }
}

/// Süreci (ve başlattıklarını) durdurur.
fn oldur(child: &mut std::process::Child) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let _ = Command::new("taskkill").args(["/T", "/F", "/PID", &child.id().to_string()]).creation_flags(0x0800_0000).status();
    }
    #[cfg(not(windows))]
    {
        let _ = Command::new("kill").args(["-KILL", "--", &format!("-{}", child.id())]).status();
    }
    let _ = child.kill();
}

/// Satırları okuyup kanala gönderir (`true`: standart çıktı).
fn oku(r: impl Read + Send + 'static, out: bool, tx: mpsc::Sender<(bool, String)>) {
    std::thread::spawn(move || {
        let mut r = BufReader::new(r);
        let mut buf = Vec::new();
        loop {
            buf.clear();
            match r.read_until(b'\n', &mut buf) {
                Ok(0) | Err(_) => break,
                Ok(_) => {
                    if tx.send((out, String::from_utf8_lossy(&buf).into_owned())).is_err() {
                        break;
                    }
                }
            }
        }
    });
}

/// Komutu çalıştırır; çıktı `cikti` ile parça parça bildirilir. `durdur` kurulunca komut durdurulur.
/// Dönen: (çıkış kodu; durdurulduysa ya da çalışmadıysa `None`, bittiği klasör).
pub fn calistir(k: &TerminalKomut, durdur: &AtomicBool, cikti: &mut dyn FnMut(String)) -> (Option<i32>, String) {
    let varsayilan = bilgi().klasor;
    let mut c = komut(k);
    if k.klasor.is_empty() {
        c.current_dir(&varsayilan);
    }
    let mut child = match c.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn() {
        Ok(ch) => ch,
        Err(e) => {
            cikti(tr!("Komut başlatılamadı: {hata}", hata = e) + "\n");
            return (None, k.klasor.clone());
        }
    };
    let (tx, rx) = mpsc::channel();
    if let Some(o) = child.stdout.take() {
        oku(o, true, tx.clone());
    }
    if let Some(e) = child.stderr.take() {
        oku(e, false, tx.clone());
    }
    drop(tx);
    let start = Instant::now();
    let mut klasor = if k.klasor.is_empty() { varsayilan } else { k.klasor.clone() };
    let mut parca = String::new();
    let mut son = Instant::now();
    let mut toplam = 0usize;
    let mut kesildi = false;
    let mut durduruldu = None::<String>;
    // Standart çıktıdaki boş satır: klasör işaretinden hemen önceyse (betiğin eklediği) gösterilmez.
    let mut bos_bekleyen: Option<String> = None;
    loop {
        match rx.recv_timeout(Duration::from_millis(100)) {
            Ok((out, satir)) => {
                if out {
                    if let Some(k) = satir.trim_end().strip_prefix(KLASOR_ISARETI) {
                        klasor = k.to_string();
                        bos_bekleyen = None;
                        continue;
                    }
                    if satir.trim().is_empty() {
                        if let Some(b) = bos_bekleyen.replace(satir) {
                            parca.push_str(&b);
                        }
                        continue;
                    }
                    if let Some(b) = bos_bekleyen.take() {
                        parca.push_str(&b);
                    }
                }
                if toplam + satir.len() > EN_FAZLA_CIKTI {
                    if !kesildi {
                        kesildi = true;
                        parca.push_str(&tr!("… çıktı {boyut} sınırında kesildi …", boyut = kilitx_common::util::human_size(EN_FAZLA_CIKTI as u64)));
                        parca.push('\n');
                    }
                } else {
                    toplam += satir.len();
                    parca.push_str(&satir);
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
        if durduruldu.is_none() {
            if durdur.load(Ordering::Relaxed) {
                durduruldu = Some(tr!("⏹ Durduruldu").into());
            } else if start.elapsed() > Duration::from_secs(EN_FAZLA_SURE) {
                durduruldu = Some(tr!("⏹ {n} saniyede bitmediği için durduruldu", n = EN_FAZLA_SURE));
            }
            if durduruldu.is_some() {
                oldur(&mut child);
            }
        }
        if !parca.is_empty() && (son.elapsed() >= PARCA_SURESI || parca.len() >= PARCA_BOYUTU) {
            cikti(std::mem::take(&mut parca));
            son = Instant::now();
        }
    }
    if let Some(b) = bos_bekleyen {
        parca.push_str(&b);
    }
    let kod = child.wait().ok().and_then(|s| s.code());
    if let Some(m) = &durduruldu {
        if !parca.is_empty() && !parca.ends_with('\n') {
            parca.push('\n');
        }
        parca.push_str(m);
        parca.push('\n');
    }
    if !parca.is_empty() {
        cikti(parca);
    }
    (if durduruldu.is_some() { None } else { kod }, klasor)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runs_command_and_reports_folder() {
        let dir = std::env::temp_dir();
        let k = TerminalKomut {
            no: "1".into(),
            satir: if cfg!(windows) { "Write-Output merhaba; cd ..".into() } else { "echo merhaba; cd ..".into() },
            klasor: dir.to_string_lossy().into_owned(),
            unix: 0,
        };
        let mut out = String::new();
        let (kod, klasor) = calistir(&k, &AtomicBool::new(false), &mut |m| out.push_str(&m));
        assert_eq!(kod, Some(0), "{out}");
        assert!(out.contains("merhaba"), "{out}");
        assert!(!out.contains(KLASOR_ISARETI));
        // Windows kısa adları (MDR~1) farklı yazılır: ikisi de gerçek yola çevrilir.
        let parent = std::fs::canonicalize(dir.parent().unwrap()).unwrap();
        assert_eq!(std::fs::canonicalize(&klasor).unwrap(), parent);
    }

    #[test]
    fn stops_on_request() {
        let k = TerminalKomut {
            no: "2".into(),
            satir: if cfg!(windows) { "Start-Sleep 30".into() } else { "sleep 30".into() },
            klasor: String::new(),
            unix: 0,
        };
        let stop = AtomicBool::new(true);
        let t = Instant::now();
        let (kod, _) = calistir(&k, &stop, &mut |_| {});
        assert_eq!(kod, None);
        assert!(t.elapsed() < Duration::from_secs(20));
    }
}
