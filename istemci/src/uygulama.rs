//! Kurulu uygulamaların listesi ve arka planda (soru sormadan) kaldırılması. Servis (yönetici yetkisiyle)
//! kullanır; komutu panel imzalar ya da yönetici telefonu gönderir (bkz. `kilitx_common::uygulama`).
//!
//! - Windows: `HKLM\...\Uninstall` kayıtları (64 ve 32 bit). Öğrenci HKLM'ye yazamadığı için buradaki
//!   kaldırma komutlarına güvenilir. Sessiz kaldırma: kaydın `QuietUninstallString`'i, Windows Installer
//!   (`msiexec /x {kod} /qn`), Inno Setup (`/VERYSILENT`) ya da NSIS (`/S`). Bunlardan biri değilse uygulama
//!   "sessiz kaldırılamıyor" diye işaretlenir ve kaldırılmaz (pencere açıp beklerdi).
//! - Linux: masaüstü kısayolu (`/usr/share/applications`) olan Debian paketleri ve Flatpak uygulamaları.
//!   `apt-get` başka paketleri de kaldıracaksa (ör. masaüstü ortamının bir parçası) kaldırma reddedilir.

use kilitx_common::tr;
use kilitx_common::uygulama::{korunan, Uygulama};

/// Bir uygulamanın kaldırma yolu.
#[derive(Clone, Debug, PartialEq)]
// Her platform türlerin yalnızca bir kısmını kullanır.
#[allow(dead_code)]
enum Kaynak {
    /// Windows kayıt defteri: (32 bit görünümü mü, anahtar adı), sessiz kaldırma komutu (program, bağımsız değişkenler)
    Kayit { wow32: bool, anahtar: String, komut: Option<(String, String)> },
    Deb(String),
    Flatpak(String),
}

#[derive(Clone, Debug)]
struct Kurulu {
    uygulama: Uygulama,
    kaynak: Kaynak,
}

fn kurulular() -> Vec<Kurulu> {
    #[cfg(windows)]
    let mut v = win::kurulular();
    #[cfg(target_os = "linux")]
    let mut v = linux::kurulular();
    #[cfg(not(any(windows, target_os = "linux")))]
    let mut v: Vec<Kurulu> = Vec::new();
    v.retain(|k| !korunan(&k.uygulama.ad) && !matches!(&k.kaynak, Kaynak::Deb(p) | Kaynak::Flatpak(p) if korunan(p)));
    v.sort_by(|a, b| a.uygulama.ad.to_lowercase().cmp(&b.uygulama.ad.to_lowercase()));
    v
}

/// Kurulu uygulamalar (ada göre sıralı; aynı adlı kayıtlar bir kez).
pub fn liste() -> Vec<Uygulama> {
    let mut out: Vec<Uygulama> = Vec::new();
    for k in kurulular() {
        match out.iter_mut().find(|u| u.ad == k.uygulama.ad) {
            Some(u) => u.sessiz &= k.uygulama.sessiz,
            None => out.push(k.uygulama),
        }
    }
    out
}

/// `adlar` adlı uygulamaları kaldırır; ilerleme `progress` ile bildirilir. Dönen: (hepsi kaldırıldı mı, özet).
pub fn kaldir(adlar: &[String], progress: &mut dyn FnMut(String)) -> (bool, String) {
    let hepsi = kurulular();
    let mut tamam = Vec::new();
    let mut hatalar = Vec::new();
    let mut debs: Vec<(String, String)> = Vec::new();
    for ad in adlar {
        if korunan(ad) {
            hatalar.push(tr!("{uygulama}: KilitX bu yolla kaldırılamaz", uygulama = ad));
            continue;
        }
        let bulunan: Vec<&Kurulu> = hepsi.iter().filter(|k| k.uygulama.ad == *ad).collect();
        if bulunan.is_empty() {
            hatalar.push(tr!("{uygulama}: bu bilgisayarda kurulu değil", uygulama = ad));
            continue;
        }
        for k in bulunan {
            match &k.kaynak {
                // Debian paketleri birlikte kaldırılır (apt bağımlılıkları bir kez çözsün).
                Kaynak::Deb(p) => debs.push((ad.clone(), p.clone())),
                kaynak => {
                    progress(tr!("{uygulama} kaldırılıyor…", uygulama = ad));
                    match tek(kaynak) {
                        Ok(()) => tamam.push(ad.clone()),
                        Err(e) => hatalar.push(format!("{ad}: {e}")),
                    }
                }
            }
        }
    }
    if !debs.is_empty() {
        let adlar: Vec<String> = debs.iter().map(|(a, _)| a.clone()).collect();
        progress(tr!("{uygulamalar} kaldırılıyor…", uygulamalar = adlar.join(", ")));
        match debleri_kaldir(&debs.iter().map(|(_, p)| p.clone()).collect::<Vec<_>>()) {
            Ok(()) => tamam.extend(adlar),
            Err(e) => hatalar.push(e),
        }
    }
    tamam.dedup();
    let mut ozet = Vec::new();
    if !tamam.is_empty() {
        ozet.push(tr!("Kaldırıldı: {uygulamalar}", uygulamalar = tamam.join(", ")));
    }
    if !hatalar.is_empty() {
        ozet.push(tr!("Kaldırılamadı: {hatalar}", hatalar = hatalar.join("; ")));
    }
    (hatalar.is_empty(), ozet.join(". "))
}

fn tek(kaynak: &Kaynak) -> Result<(), String> {
    match kaynak {
        #[cfg(windows)]
        Kaynak::Kayit { wow32, anahtar, komut } => win::kaldir(*wow32, anahtar, komut.as_ref()),
        #[cfg(target_os = "linux")]
        Kaynak::Flatpak(id) => linux::flatpak_kaldir(id),
        _ => Err(tr!("bu işletim sisteminde desteklenmiyor").into()),
    }
}

fn debleri_kaldir(paketler: &[String]) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    return linux::debleri_kaldir(paketler);
    #[cfg(not(target_os = "linux"))]
    {
        let _ = paketler;
        Err(tr!("bu işletim sisteminde desteklenmiyor").into())
    }
}

// ---------------------------------------------------------------- yorumlama (her platformda test edilir)

/// Komut satırını (program, geri kalan) olarak ayırır: `"C:\a b\x.exe" /u` ya da `C:\a b\x.exe /u`.
#[cfg_attr(not(windows), allow(dead_code))]
fn komut_ayir(s: &str) -> Option<(String, String)> {
    let s = s.trim();
    if let Some(rest) = s.strip_prefix('"') {
        let end = rest.find('"')?;
        return Some((rest[..end].to_string(), rest[end + 1..].trim().to_string()));
    }
    let lower = s.to_lowercase();
    if let Some(i) = lower.find(".exe") {
        let end = i + 4;
        return Some((s[..end].to_string(), s[end..].trim().to_string()));
    }
    let mut it = s.splitn(2, ' ');
    let exe = it.next()?.to_string();
    (!exe.is_empty()).then(|| (exe, it.next().unwrap_or("").trim().to_string()))
}

/// `{XXXXXXXX-XXXX-XXXX-XXXX-XXXXXXXXXXXX}` biçimindeki ilk ürün kodu.
#[cfg_attr(not(windows), allow(dead_code))]
fn urun_kodu(s: &str) -> Option<String> {
    let start = s.find('{')?;
    let end = start + s[start..].find('}')?;
    let code = &s[start..=end];
    (code.len() == 38 && code[1..37].chars().all(|c| c.is_ascii_hexdigit() || c == '-')).then(|| code.to_string())
}

/// Windows kaydının sessiz kaldırma komutu (bilinmiyorsa `None`). `nsis`: kaldırıcı NSIS ile yapılmış.
#[cfg_attr(not(windows), allow(dead_code))]
fn sessiz_komut(anahtar: &str, quiet: Option<&str>, uninstall: Option<&str>, msi: bool, nsis: bool) -> Option<(String, String)> {
    if let Some(q) = quiet.filter(|q| !q.trim().is_empty()) {
        return komut_ayir(q);
    }
    let u = uninstall.unwrap_or("");
    if msi || u.to_lowercase().contains("msiexec") {
        let code = urun_kodu(anahtar).or_else(|| urun_kodu(u))?;
        return Some(("msiexec.exe".into(), format!("/x {code} /qn /norestart")));
    }
    let (exe, args) = komut_ayir(u)?;
    let name = exe.rsplit(['\\', '/']).next().unwrap_or("").to_lowercase();
    let join = |extra: &str| if args.is_empty() { extra.to_string() } else { format!("{args} {extra}") };
    // Inno Setup kaldırıcısı: unins000.exe, unins001.exe…
    let inno = name.strip_prefix("unins").and_then(|r| r.strip_suffix(".exe")).is_some_and(|n| n.len() == 3 && n.bytes().all(|b| b.is_ascii_digit()));
    if inno {
        return Some((exe, join("/VERYSILENT /SUPPRESSMSGBOXES /NORESTART")));
    }
    if nsis {
        return Some((exe, join("/S")));
    }
    None
}

/// `.desktop` dosyasındaki uygulamanın adı (Türkçe ad varsa o); menüde görünmeyenler `None`.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn desktop_adi(text: &str) -> Option<String> {
    let (mut entry, mut name, mut name_tr, mut app) = (false, None, None, true);
    for l in text.lines() {
        let l = l.trim();
        if l.starts_with('[') {
            entry = l == "[Desktop Entry]";
            continue;
        }
        if !entry {
            continue;
        }
        let Some((k, v)) = l.split_once('=') else { continue };
        match k.trim() {
            "Name" => name = Some(v.trim().to_string()),
            "Name[tr]" => name_tr = Some(v.trim().to_string()),
            "NoDisplay" | "Hidden" if v.trim().eq_ignore_ascii_case("true") => return None,
            "Type" => app = v.trim() == "Application",
            _ => {}
        }
    }
    name_tr.or(name).filter(|n| app && !n.is_empty())
}

/// `dpkg -S` çıktısı: yol -> paket (`paket[:mimari][, başka]: /yol`).
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn dpkg_s(out: &str) -> Vec<(String, String)> {
    out.lines()
        .filter_map(|l| {
            let (pkgs, path) = l.split_once(": ")?;
            let pkg = pkgs.split(',').next()?.trim();
            let pkg = pkg.split(':').next()?.trim();
            let path = path.trim();
            (!pkg.is_empty() && path.starts_with('/') && !pkg.starts_with("diversion")).then(|| (path.to_string(), pkg.to_string()))
        })
        .collect()
}

/// `apt-get -s remove` çıktısındaki kaldırılacak paketler (`Remv paket [sürüm]`).
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn apt_kaldirilacak(out: &str) -> Vec<String> {
    out.lines()
        .filter_map(|l| l.strip_prefix("Remv "))
        .filter_map(|r| r.split_whitespace().next())
        .map(|p| p.split(':').next().unwrap_or(p).to_string())
        .collect()
}

#[cfg(target_os = "linux")]
mod linux {
    use std::collections::BTreeMap;
    use std::process::Command;

    use kilitx_common::tr;
    use kilitx_common::uygulama::Uygulama;

    use super::{apt_kaldirilacak, desktop_adi, dpkg_s, Kaynak, Kurulu};

    fn run(cmd: &mut Command) -> Option<String> {
        let o = cmd.env("LC_ALL", "C").output().ok()?;
        Some(String::from_utf8_lossy(&o.stdout).into_owned())
    }

    pub fn kurulular() -> Vec<Kurulu> {
        let mut out = Vec::new();
        // Masaüstü kısayolu -> uygulama adı
        let mut adlar: BTreeMap<String, String> = BTreeMap::new();
        if let Ok(rd) = std::fs::read_dir("/usr/share/applications") {
            for e in rd.flatten() {
                let p = e.path();
                if p.extension().is_some_and(|x| x == "desktop") {
                    if let Some(ad) = std::fs::read_to_string(&p).ok().and_then(|t| desktop_adi(&t)) {
                        adlar.insert(p.to_string_lossy().into_owned(), ad);
                    }
                }
            }
        }
        if !adlar.is_empty() {
            let owners = run(Command::new("dpkg").arg("-S").args(adlar.keys())).unwrap_or_default();
            // Paket -> ilk kısayolun adı
            let mut paketler: BTreeMap<String, String> = BTreeMap::new();
            for (path, pkg) in dpkg_s(&owners) {
                if let Some(ad) = adlar.get(&path) {
                    paketler.entry(pkg).or_insert_with(|| ad.clone());
                }
            }
            if !paketler.is_empty() {
                let info = run(Command::new("dpkg-query").args(["-W", "-f", "${Package}\t${Version}\t${Priority}\t${Essential}\t${Maintainer}\n"]).args(paketler.keys()))
                    .unwrap_or_default();
                for l in info.lines() {
                    let f: Vec<&str> = l.split('\t').collect();
                    let [pkg, ver, prio, ess, maint] = f[..] else { continue };
                    // Sistemin temel paketleri listelenmez.
                    if matches!(prio, "required" | "important") || ess == "yes" {
                        continue;
                    }
                    let Some(ad) = paketler.get(pkg) else { continue };
                    let yayinci = maint.split('<').next().unwrap_or("").trim().to_string();
                    out.push(Kurulu {
                        uygulama: Uygulama { ad: ad.clone(), surum: ver.to_string(), yayinci, sessiz: true },
                        kaynak: Kaynak::Deb(pkg.to_string()),
                    });
                }
            }
        }
        if let Some(list) = run(Command::new("flatpak").args(["list", "--app", "--system", "--columns=application,name,version"])) {
            for l in list.lines() {
                let f: Vec<&str> = l.split('\t').collect();
                if let [id, name, ver, ..] = f[..] {
                    out.push(Kurulu {
                        uygulama: Uygulama { ad: name.trim().to_string(), surum: ver.trim().to_string(), yayinci: String::new(), sessiz: true },
                        kaynak: Kaynak::Flatpak(id.trim().to_string()),
                    });
                }
            }
        }
        out
    }

    pub fn debleri_kaldir(paketler: &[String]) -> Result<(), String> {
        let sim = Command::new("apt-get")
            .env("LC_ALL", "C")
            .args(["-s", "remove"])
            .args(paketler)
            .output()
            .map_err(|e| tr!("apt-get çalıştırılamadı: {hata}", hata = e))?;
        let text = String::from_utf8_lossy(&sim.stdout);
        if !sim.status.success() {
            return Err(tr!("apt-get kaldırmayı reddetti: {hata}", hata = String::from_utf8_lossy(&sim.stderr).trim()));
        }
        let fazla: Vec<String> = apt_kaldirilacak(&text).into_iter().filter(|p| !paketler.contains(p)).collect();
        if !fazla.is_empty() {
            let mut liste = fazla.iter().take(8).cloned().collect::<Vec<_>>().join(", ");
            if fazla.len() > 8 {
                liste.push_str(", …");
            }
            return Err(tr!("{paketler} kaldırılmadı: başka paketler de kaldırılacaktı ({liste})", paketler = paketler.join(", "), liste = liste));
        }
        let o = Command::new("apt-get")
            .env("LC_ALL", "C")
            .env("DEBIAN_FRONTEND", "noninteractive")
            .args(["remove", "-y", "-o", "DPkg::Lock::Timeout=300"])
            .args(paketler)
            .output()
            .map_err(|e| tr!("apt-get çalıştırılamadı: {hata}", hata = e))?;
        if o.status.success() {
            Ok(())
        } else {
            let err = String::from_utf8_lossy(&o.stderr);
            Err(tr!("apt-get hatası: {hata}", hata = err.lines().last().unwrap_or("").trim()))
        }
    }

    pub fn flatpak_kaldir(id: &str) -> Result<(), String> {
        let o = Command::new("flatpak")
            .args(["uninstall", "-y", "--noninteractive", "--system", id])
            .output()
            .map_err(|e| tr!("flatpak çalıştırılamadı: {hata}", hata = e))?;
        if o.status.success() {
            Ok(())
        } else {
            Err(String::from_utf8_lossy(&o.stderr).lines().last().unwrap_or("flatpak").trim().to_string())
        }
    }
}

#[cfg(windows)]
mod win {
    use std::os::windows::process::CommandExt;
    use std::process::Command;
    use std::ptr::{null, null_mut};
    use std::time::{Duration, Instant};

    use kilitx_common::tr;
    use kilitx_common::uygulama::Uygulama;
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegEnumKeyExW, RegGetValueW, RegOpenKeyExW, HKEY, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_32KEY,
        KEY_WOW64_64KEY, RRF_RT_REG_DWORD, RRF_RT_REG_SZ,
    };

    use super::{sessiz_komut, Kaynak, Kurulu};

    const UNINSTALL: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall";
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    fn w(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    struct Key(HKEY);

    impl Drop for Key {
        fn drop(&mut self) {
            unsafe { RegCloseKey(self.0) };
        }
    }

    fn open(path: &str, wow32: bool) -> Option<Key> {
        let mut h: HKEY = null_mut();
        let view = if wow32 { KEY_WOW64_32KEY } else { KEY_WOW64_64KEY };
        let r = unsafe { RegOpenKeyExW(HKEY_LOCAL_MACHINE, w(path).as_ptr(), 0, KEY_READ | view, &mut h) };
        (r == 0).then_some(Key(h))
    }

    fn subkeys(k: &Key) -> Vec<String> {
        let mut out = Vec::new();
        for i in 0.. {
            let mut buf = [0u16; 256];
            let mut len = buf.len() as u32;
            let r = unsafe { RegEnumKeyExW(k.0, i, buf.as_mut_ptr(), &mut len, null(), null_mut(), null_mut(), null_mut()) };
            if r != 0 {
                break;
            }
            out.push(String::from_utf16_lossy(&buf[..len as usize]));
        }
        out
    }

    fn sz(k: &Key, sub: &str, name: &str) -> Option<String> {
        let (sub, name) = (w(sub), w(name));
        let mut len = 0u32;
        unsafe {
            if RegGetValueW(k.0, sub.as_ptr(), name.as_ptr(), RRF_RT_REG_SZ, null_mut(), null_mut(), &mut len) != 0 || len == 0 {
                return None;
            }
            let mut buf = vec![0u16; len as usize / 2 + 1];
            let mut len2 = (buf.len() * 2) as u32;
            if RegGetValueW(k.0, sub.as_ptr(), name.as_ptr(), RRF_RT_REG_SZ, null_mut(), buf.as_mut_ptr().cast(), &mut len2) != 0 {
                return None;
            }
            let n = (len2 as usize / 2).saturating_sub(1).min(buf.len());
            Some(String::from_utf16_lossy(&buf[..n]).trim().to_string()).filter(|s| !s.is_empty())
        }
    }

    fn dword(k: &Key, sub: &str, name: &str) -> Option<u32> {
        let mut v = 0u32;
        let mut len = 4u32;
        let r = unsafe { RegGetValueW(k.0, w(sub).as_ptr(), w(name).as_ptr(), RRF_RT_REG_DWORD, null_mut(), (&mut v as *mut u32).cast(), &mut len) };
        (r == 0).then_some(v)
    }

    /// Kaldırıcı NSIS ile mi yapılmış (dosyada "Nullsoft" geçiyor)?
    fn nsis(exe: &str) -> bool {
        use std::io::Read;
        let Ok(f) = std::fs::File::open(exe) else { return false };
        let mut buf = Vec::new();
        if f.take(4 << 20).read_to_end(&mut buf).is_err() {
            return false;
        }
        buf.windows(8).any(|w| w == b"Nullsoft")
    }

    pub fn kurulular() -> Vec<Kurulu> {
        let mut out = Vec::new();
        for wow32 in [false, true] {
            let Some(root) = open(UNINSTALL, wow32) else { continue };
            for anahtar in subkeys(&root) {
                let Some(ad) = sz(&root, &anahtar, "DisplayName") else { continue };
                // Bileşenler, güncellemeler ve başka bir ürünün parçaları listelenmez.
                if dword(&root, &anahtar, "SystemComponent") == Some(1)
                    || sz(&root, &anahtar, "ParentKeyName").is_some()
                    || sz(&root, &anahtar, "ReleaseType").is_some_and(|t| t.contains("Update") || t.contains("Hotfix"))
                {
                    continue;
                }
                let quiet = sz(&root, &anahtar, "QuietUninstallString");
                let uninstall = sz(&root, &anahtar, "UninstallString");
                if quiet.is_none() && uninstall.is_none() {
                    continue;
                }
                let msi = dword(&root, &anahtar, "WindowsInstaller") == Some(1);
                let is_nsis = quiet.is_none() && !msi && uninstall.as_deref().and_then(super::komut_ayir).is_some_and(|(exe, _)| nsis(&exe));
                let komut = sessiz_komut(&anahtar, quiet.as_deref(), uninstall.as_deref(), msi, is_nsis);
                // Aynı uygulama iki görünümde de kayıtlıysa bir kez.
                if out.iter().any(|k: &Kurulu| k.uygulama.ad == ad && matches!(&k.kaynak, Kaynak::Kayit { anahtar: a, .. } if *a == anahtar)) {
                    continue;
                }
                out.push(Kurulu {
                    uygulama: Uygulama {
                        ad,
                        surum: sz(&root, &anahtar, "DisplayVersion").unwrap_or_default(),
                        yayinci: sz(&root, &anahtar, "Publisher").unwrap_or_default(),
                        sessiz: komut.is_some(),
                    },
                    kaynak: Kaynak::Kayit { wow32, anahtar, komut },
                });
            }
        }
        out
    }

    fn hala_kurulu(wow32: bool, anahtar: &str) -> bool {
        open(&format!(r"{UNINSTALL}\{anahtar}"), wow32).is_some()
    }

    pub fn kaldir(wow32: bool, anahtar: &str, komut: Option<&(String, String)>) -> Result<(), String> {
        let Some((exe, args)) = komut else {
            return Err(tr!("sessiz kaldırılamıyor (kaldırıcısı soru soruyor); bilgisayarda elle kaldırın").into());
        };
        let mut child = Command::new(exe)
            .raw_arg(args)
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .map_err(|e| tr!("kaldırıcı başlatılamadı: {hata}", hata = e))?;
        let start = Instant::now();
        let code = loop {
            match child.try_wait() {
                Ok(Some(st)) => break st.code(),
                Ok(None) if start.elapsed() > Duration::from_secs(900) => {
                    let _ = child.kill();
                    return Err(tr!("kaldırıcı 15 dakikada bitmedi").into());
                }
                Ok(None) => std::thread::sleep(Duration::from_millis(500)),
                Err(e) => return Err(e.to_string()),
            }
        };
        // NSIS kaldırıcısı kendini geçici klasöre kopyalayıp hemen döner: kaydın silinmesi beklenir.
        let wait = Instant::now();
        while hala_kurulu(wow32, anahtar) && wait.elapsed() < Duration::from_secs(120) {
            std::thread::sleep(Duration::from_secs(2));
        }
        if !hala_kurulu(wow32, anahtar) {
            return Ok(());
        }
        Err(match code {
            Some(c) if c != 0 && c != 3010 => tr!("kaldırıcı hata verdi (kod {kod})", kod = c),
            _ => tr!("kaldırıcı çalıştı ama uygulama hâlâ kurulu").into(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_command_lines() {
        assert_eq!(komut_ayir(r#""C:\Program Files\A B\uninst.exe" /x"#), Some((r"C:\Program Files\A B\uninst.exe".into(), "/x".into())));
        assert_eq!(komut_ayir(r"C:\Program Files\A B\unins000.exe"), Some((r"C:\Program Files\A B\unins000.exe".into(), String::new())));
        assert_eq!(komut_ayir("MsiExec.exe /I{X}"), Some(("MsiExec.exe".into(), "/I{X}".into())));
        assert_eq!(komut_ayir("  "), None);
    }

    #[test]
    fn silent_uninstall_commands() {
        let code = "{23170F69-40C1-2702-2301-000001000000}";
        // Kaydın kendi sessiz komutu önce gelir.
        assert_eq!(sessiz_komut("x", Some(r#""C:\a\u.exe" /quiet"#), Some("u.exe"), false, false), Some((r"C:\a\u.exe".into(), "/quiet".into())));
        // Windows Installer: ürün kodu anahtar adından ya da komuttan.
        assert_eq!(sessiz_komut(code, None, Some(&format!("MsiExec.exe /I{code}")), true, false), Some(("msiexec.exe".into(), format!("/x {code} /qn /norestart"))));
        assert_eq!(sessiz_komut("7-Zip", None, Some(&format!("MsiExec.exe /X{code}")), false, false).unwrap().1, format!("/x {code} /qn /norestart"));
        assert_eq!(sessiz_komut("bozuk", None, Some("MsiExec.exe /X{yok}"), true, false), None);
        // Inno Setup ve NSIS
        assert_eq!(
            sessiz_komut("App_is1", None, Some(r#""C:\App\unins000.exe""#), false, false),
            Some((r"C:\App\unins000.exe".into(), "/VERYSILENT /SUPPRESSMSGBOXES /NORESTART".into()))
        );
        assert_eq!(sessiz_komut("App", None, Some(r"C:\App\Uninstall.exe"), false, true), Some((r"C:\App\Uninstall.exe".into(), "/S".into())));
        // Bilinmeyen kaldırıcı: sessiz kaldırılamaz.
        assert_eq!(sessiz_komut("App", None, Some(r"C:\App\remove.exe"), false, false), None);
    }

    #[test]
    fn product_codes() {
        assert_eq!(urun_kodu("MsiExec.exe /X{23170F69-40C1-2702-2301-000001000000}").as_deref(), Some("{23170F69-40C1-2702-2301-000001000000}"));
        assert_eq!(urun_kodu("{kısa}"), None);
    }

    #[test]
    fn desktop_entries() {
        assert_eq!(desktop_adi("[Desktop Entry]\nType=Application\nName=Firefox ESR\nName[tr]=Firefox\n").as_deref(), Some("Firefox"));
        assert_eq!(desktop_adi("[Desktop Entry]\nName=Gizli\nNoDisplay=true\n"), None);
        assert_eq!(desktop_adi("[Desktop Entry]\nType=Link\nName=Bağlantı\n"), None);
        // Başka bölümdeki ad sayılmaz.
        assert_eq!(desktop_adi("[Desktop Entry]\nName=Ana\n[Desktop Action yeni]\nName=Yeni pencere\n").as_deref(), Some("Ana"));
    }

    #[test]
    fn dpkg_and_apt_output() {
        let out = "firefox-esr: /usr/share/applications/firefox-esr.desktop\nlibreoffice-writer:amd64, libreoffice-common: /usr/share/applications/w.desktop\ndpkg-query: no path found matching pattern /x.desktop\n";
        assert_eq!(
            dpkg_s(out),
            [
                ("/usr/share/applications/firefox-esr.desktop".to_string(), "firefox-esr".to_string()),
                ("/usr/share/applications/w.desktop".to_string(), "libreoffice-writer".to_string()),
            ]
        );
        let sim = "NOTE: This is only a simulation!\nRemv firefox-esr [115.0esr-1]\nRemv cinnamon:amd64 [5.6]\nInst x\n";
        assert_eq!(apt_kaldirilacak(sim), ["firefox-esr", "cinnamon"]);
    }
}
