//! Windows otomatik giriş: öğrenci bilgisayarı açılınca Windows şifre sormadan oturum açar
//! (ekranı KilitX korur). Kurulum programı yönetici yetkisiyle çağırır:
//!
//!   kilitx-servis.exe otomatik-giris-kur <kullanıcı>   şifre KILITX_OTOMATIK_GIRIS_SIFRE ortam değişkeninden
//!   kilitx-servis.exe otomatik-giris-kaldir
//!
//! Şifre, kayıt defterine düz metin yazılmaz; Windows'un LSA gizli deposunda ("DefaultPassword")
//! saklanır (Sysinternals Autologon ile aynı yöntem). Şifre önce doğrulanır: yanlışsa otomatik
//! giriş açılmaz, çünkü Windows açılışta hata verip giriş ekranında kalırdı.
//! Linux'ta kurulum betiği (kurulum.sh) ve servis (`linux` modülü, panelden / telefondan) aynı dosyaları ayarlar.

/// Kurulumun şifreyi verdiği ortam değişkeni (komut satırında görünmesin diye).
pub const PASSWORD_ENV: &str = "KILITX_OTOMATIK_GIRIS_SIFRE";

use kilitx_common::tr;

pub fn install(args: &[String]) {
    let Some(user) = args.first().map(|s| s.trim().to_string()).filter(|s| !s.is_empty()) else {
        eprintln!("{}", tr!("Kullanım: kilitx-istemci otomatik-giris-kur <kullanıcı>  (şifre: {degisken})", degisken = PASSWORD_ENV));
        std::process::exit(2);
    };
    // Eski ad: 1.20 ve öncesine göre yazılmış dağıtım betikleri.
    let password = std::env::var(PASSWORD_ENV).or_else(|_| std::env::var("LABKILIT_OTOMATIK_GIRIS_SIFRE")).unwrap_or_default();
    #[cfg(windows)]
    match win::enable(&user, &password) {
        Ok(()) => println!("{}", tr!("Otomatik giriş açıldı: Windows '{kullanici}' hesabıyla şifre sormadan açılır.", kullanici = user)),
        Err(e) => {
            eprintln!("{}", tr!("Otomatik giriş ayarlanamadı: {hata}", hata = e));
            std::process::exit(1);
        }
    }
    #[cfg(not(windows))]
    {
        let _ = (user, password);
        println!("{}", tr!("Linux'ta otomatik giriş kurulumla ayarlanır: sudo sh KilitX-Setup-*.run --otomatik-giris"));
    }
}

/// Kurulumun soru penceresi (`kurulum_sor`) ve pencere açılamazsa konsoldaki yedeği.
#[cfg(windows)]
pub use win::{accounts, ask, can_ask, enable};

/// Konsolda yazılan yanıt: listedeki numara ya da hesap adı (`ALAN\hesap` da olur). Geçersizse `None`.
#[cfg(any(windows, test))]
fn pick(answer: &str, users: &[String]) -> Option<String> {
    let a = answer.trim();
    if let Some(u) = users.iter().find(|u| u.eq_ignore_ascii_case(a)) {
        return Some(u.clone());
    }
    match a.parse::<usize>() {
        Ok(n) => users.get(n.checked_sub(1)?).cloned(),
        Err(_) => (!a.is_empty()).then(|| a.to_string()),
    }
}

pub fn uninstall() {
    #[cfg(windows)]
    match win::disable() {
        Ok(true) => println!("{}", tr!("Otomatik giriş kapatıldı.")),
        Ok(false) => println!("{}", tr!("KilitX otomatik giriş ayarlamamış; değişiklik yapılmadı.")),
        Err(e) => {
            eprintln!("{}", tr!("Otomatik giriş kapatılamadı: {hata}", hata = e));
            std::process::exit(1);
        }
    }
    #[cfg(not(windows))]
    println!("{}", tr!("Linux'ta: sudo sh KilitX-Setup-*.run --otomatik-giris-kaldir"));
}

/// "ALAN\kullanıcı" ise (kullanıcı, ALAN); değilse alan boş (yerel hesap).
pub fn split_user(s: &str) -> (String, String) {
    if let Some((d, u)) = s.split_once('\\') {
        return (u.to_string(), d.to_string());
    }
    (s.to_string(), String::new())
}

/// Seçilen hesabı korur: başka bir kullanıcı oturum açınca Windows varsayılan hesabı ona çevirir ve sonraki
/// açılışta otomatik giriş çalışmazdı. Servis düzenli çağırır.
#[cfg(windows)]
pub fn keep() {
    win::keep();
}

/// Oturum açabilen hesaplar ve şimdiki otomatik giriş ayarı (servis panele ve telefona bildirir).
pub fn durum() -> kilitx_common::otomatik_giris::Durum {
    #[cfg(windows)]
    return win::durum();
    #[cfg(target_os = "linux")]
    return linux::durum(std::path::Path::new("/"));
    #[cfg(not(any(windows, target_os = "linux")))]
    kilitx_common::otomatik_giris::Durum { hata: tr!("bu işletim sisteminde desteklenmiyor").into(), ..Default::default() }
}

/// Panelin ya da yönetici telefonunun isteğini uygular (servis, yönetici yetkisiyle). Dönen: sonuç metni.
pub fn uygula(ayar: &kilitx_common::otomatik_giris::Ayar) -> Result<String, String> {
    let hesap = ayar.hesap.trim();
    if !hesap.is_empty() && !kilitx_common::otomatik_giris::gecerli_hesap(hesap) {
        return Err(tr!("geçersiz hesap adı: {hesap}", hesap = hesap));
    }
    #[cfg(windows)]
    {
        if hesap.is_empty() {
            win::disable_any()?;
            return Ok(tr!("Otomatik giriş kapatıldı; açılışta Windows şifre sorar.").into());
        }
        win::enable(hesap, &ayar.sifre)?;
        Ok(tr!("Otomatik giriş açıldı: '{kullanici}' hesabıyla şifre sormadan açılır.", kullanici = hesap))
    }
    #[cfg(target_os = "linux")]
    {
        let root = std::path::Path::new("/");
        if hesap.is_empty() {
            linux::kapat(root)?;
            return Ok(tr!("Otomatik giriş kapatıldı; açılışta giriş ekranı şifre sorar.").into());
        }
        let dm = linux::ac(root, hesap)?;
        Ok(tr!("Otomatik giriş açıldı: '{kullanici}' hesabıyla şifre sormadan açılır ({yonetici}).", kullanici = hesap, yonetici = dm))
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    Err(tr!("bu işletim sisteminde desteklenmiyor").into())
}

/// Linux: giriş yöneticisinin (LightDM, GDM, SDDM) otomatik giriş ayarı. Kurulum betiğiyle
/// (`packaging/linux/kurulum.sh`: `autologin_on` / `autologin_off`) aynı dosyaları ve işaretleri kullanır;
/// biri ayarladığını öteki kapatabilir. Testler için tüm yollar `root` altında aranır.
#[cfg(any(target_os = "linux", test))]
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
mod linux {
    use std::fs;
    use std::path::{Path, PathBuf};

    use kilitx_common::otomatik_giris::Durum;
    use kilitx_common::tr;

    const LIGHTDM: &str = "etc/lightdm/lightdm.conf.d/90-kilitx-otomatik-giris.conf";
    const SDDM: &str = "etc/sddm.conf.d/90-kilitx-otomatik-giris.conf";
    /// KilitX'in SDDM'i X11'e zorladığı dosya (varsa otomatik oturum da X11 olur)
    const SDDM_X11: &str = "etc/sddm.conf.d/10-kilitx-x11.conf";
    const GDM_CONFS: [&str; 3] = ["etc/gdm3/daemon.conf", "etc/gdm3/custom.conf", "etc/gdm/custom.conf"];
    /// GDM dosyasında KilitX'in eklediği iki satırın başındaki işaret
    const MARK: &str = "# kilitx-otomatik-giris";
    /// KilitX'in devre dışı bıraktığı eski satırların öneki (geri alınırken silinir)
    const OFF: &str = "#kilitx# ";
    const HEADER: &str = "# KilitX: öğrenci bilgisayarı şifre sormadan açılır (geri almak için: --otomatik-giris-kaldir)";

    fn p(root: &Path, rel: &str) -> PathBuf {
        root.join(rel)
    }

    /// Kullanılan giriş yöneticisi (`lightdm`, `gdm3`, `sddm` ...; bilinmiyorsa boş).
    pub fn giris_yoneticisi(root: &Path) -> String {
        if let Ok(s) = fs::read_to_string(p(root, "etc/X11/default-display-manager")) {
            if let Some(name) = Path::new(s.trim()).file_name() {
                return name.to_string_lossy().into_owned();
            }
        }
        let unit = p(root, "etc/systemd/system/display-manager.service");
        fs::read_link(&unit)
            .ok()
            .and_then(|t| t.file_stem().map(|s| s.to_string_lossy().into_owned()))
            .unwrap_or_default()
    }

    /// Oturum açabilen hesaplar: `passwd` satırlarından UID 1000–59999 ve kabuğu olanlar.
    pub fn hesaplar_passwd(passwd: &str) -> Vec<String> {
        let mut v: Vec<String> = passwd
            .lines()
            .filter_map(|l| {
                let f: Vec<&str> = l.split(':').collect();
                let uid: u32 = f.get(2)?.parse().ok()?;
                let shell = f.get(6).copied().unwrap_or("");
                ((1000..60000).contains(&uid) && !shell.ends_with("nologin") && !shell.ends_with("false")).then(|| f[0].to_string())
            })
            .filter(|u| kilitx_common::otomatik_giris::gecerli_hesap(u))
            .collect();
        v.sort();
        v.dedup();
        v
    }

    /// Ağ hesapları da görünsün diye `getent passwd`; yoksa `/etc/passwd`.
    fn hesaplar(root: &Path) -> Vec<String> {
        let text = if root == Path::new("/") {
            std::process::Command::new("getent")
                .arg("passwd")
                .output()
                .ok()
                .filter(|o| o.status.success())
                .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        } else {
            None
        };
        hesaplar_passwd(&text.unwrap_or_else(|| fs::read_to_string(p(root, "etc/passwd")).unwrap_or_default()))
    }

    /// `[bolum]` içindeki etkin `anahtar=` değeri (bölüm boşsa tüm dosya). Son tanım geçerlidir.
    fn deger(text: &str, bolum: Option<&str>, anahtar: &str) -> Option<String> {
        let mut icinde = bolum.is_none();
        let mut bulunan = None;
        for l in text.lines() {
            let t = l.trim();
            if t.starts_with('[') {
                icinde = bolum.is_none_or(|b| t.eq_ignore_ascii_case(b) || (b == "[Seat:*]" && t.starts_with("[Seat")));
                continue;
            }
            if !icinde || t.starts_with('#') {
                continue;
            }
            if let Some((k, v)) = t.split_once('=') {
                if k.trim() == anahtar {
                    bulunan = Some(v.trim().to_string());
                }
            }
        }
        bulunan.filter(|v| !v.is_empty())
    }

    /// Şimdi otomatik açılan hesap (KilitX'in ya da başkasının ayarı; yoksa boş).
    pub fn secili(root: &Path, dm: &str) -> String {
        let oku = |rel: &str| fs::read_to_string(p(root, rel)).unwrap_or_default();
        match dm {
            "lightdm" => {
                // lightdm.conf, conf.d dosyalarından sonra okunur.
                let mut u = None;
                if let Ok(rd) = fs::read_dir(p(root, "etc/lightdm/lightdm.conf.d")) {
                    let mut files: Vec<PathBuf> = rd.flatten().map(|e| e.path()).filter(|f| f.extension().is_some_and(|x| x == "conf")).collect();
                    files.sort();
                    for f in files {
                        if let Some(v) = deger(&fs::read_to_string(f).unwrap_or_default(), Some("[Seat:*]"), "autologin-user") {
                            u = Some(v);
                        }
                    }
                }
                deger(&oku("etc/lightdm/lightdm.conf"), Some("[Seat:*]"), "autologin-user").or(u).unwrap_or_default()
            }
            "gdm3" | "gdm" => {
                let text = fs::read_to_string(gdm_conf(root)).unwrap_or_default();
                match deger(&text, Some("[daemon]"), "AutomaticLoginEnable") {
                    Some(on) if on.eq_ignore_ascii_case("true") => deger(&text, Some("[daemon]"), "AutomaticLogin").unwrap_or_default(),
                    _ => String::new(),
                }
            }
            "sddm" => {
                let kendi = deger(&oku(SDDM), Some("[Autologin]"), "User");
                deger(&oku("etc/sddm.conf"), Some("[Autologin]"), "User").or(kendi).unwrap_or_default()
            }
            _ => String::new(),
        }
    }

    pub fn durum(root: &Path) -> Durum {
        let dm = giris_yoneticisi(root);
        let hata = if matches!(dm.as_str(), "lightdm" | "gdm3" | "gdm" | "sddm") {
            String::new()
        } else {
            tr!("giriş yöneticisi tanınmadı ({yonetici}); otomatik girişi sistem ayarlarından açın", yonetici = if dm.is_empty() { "?" } else { dm.as_str() })
        };
        Durum { hesaplar: hesaplar(root), hesap: secili(root, &dm), sifre_gerekir: false, hata }
    }

    fn gdm_conf(root: &Path) -> PathBuf {
        GDM_CONFS.iter().map(|r| p(root, r)).find(|f| f.is_file()).unwrap_or_else(|| p(root, GDM_CONFS[0]))
    }

    fn yaz(f: &Path, text: &str) -> Result<(), String> {
        if let Some(d) = f.parent() {
            fs::create_dir_all(d).map_err(|e| format!("{}: {e}", d.display()))?;
        }
        fs::write(f, text).map_err(|e| format!("{}: {e}", f.display()))
    }

    /// Dosyadaki etkin `anahtar=` satırlarını geri alınabilir biçimde yorum yapar (`#kilitx# anahtar=`).
    pub fn yorum_yap(text: &str, anahtarlar: &[&str]) -> String {
        let mut out = String::with_capacity(text.len());
        for l in text.split_inclusive('\n') {
            let t = l.trim_start();
            let etkin = anahtarlar.iter().any(|k| t.strip_prefix(k).is_some_and(|r| r.trim_start().starts_with('=')));
            if etkin {
                out.push_str(OFF);
            }
            out.push_str(l);
        }
        out
    }

    fn yorum_yap_dosya(f: &Path, anahtarlar: &[&str]) -> Result<(), String> {
        let Ok(text) = fs::read_to_string(f) else { return Ok(()) };
        let yeni = yorum_yap(&text, anahtarlar);
        if yeni != text { yaz(f, &yeni) } else { Ok(()) }
    }

    /// KilitX'in GDM'e eklediği satırları siler ve devre dışı bıraktığı satırları geri açar.
    pub fn geri_al(text: &str) -> String {
        let mut out = String::with_capacity(text.len());
        let mut atla = 0;
        for l in text.split_inclusive('\n') {
            if atla > 0 {
                atla -= 1;
                continue;
            }
            if l.trim_end_matches(['\r', '\n']) == MARK {
                atla = 2;
                continue;
            }
            out.push_str(l.strip_prefix(OFF).unwrap_or(l));
        }
        out
    }

    /// KilitX'in açtığı otomatik girişi kapatır, önceki ayarı geri getirir (kurulum betiğindeki `autologin_off`).
    pub fn eski_haline(root: &Path) -> Result<(), String> {
        for rel in [LIGHTDM, SDDM] {
            let f = p(root, rel);
            if f.exists() {
                fs::remove_file(&f).map_err(|e| format!("{}: {e}", f.display()))?;
            }
        }
        let mut files: Vec<PathBuf> =
            ["etc/lightdm/lightdm.conf", "etc/sddm.conf", GDM_CONFS[0], GDM_CONFS[1], GDM_CONFS[2]].iter().map(|r| p(root, r)).collect();
        // `kapat` başkalarının conf.d dosyalarındaki satırları da devre dışı bırakır.
        for d in ["etc/lightdm/lightdm.conf.d", "etc/sddm.conf.d"] {
            if let Ok(rd) = fs::read_dir(p(root, d)) {
                files.extend(rd.flatten().map(|e| e.path()));
            }
        }
        for f in files {
            if let Ok(text) = fs::read_to_string(&f) {
                let yeni = geri_al(&text);
                if yeni != text {
                    yaz(&f, &yeni)?;
                }
            }
        }
        Ok(())
    }

    /// Otomatik girişi kapatır: KilitX'in ayarını kaldırır, başkasının ayarını da devre dışı bırakır
    /// (KilitX kaldırılınca geri gelir).
    pub fn kapat(root: &Path) -> Result<(), String> {
        eski_haline(root)?;
        yorum_yap_dosya(&p(root, "etc/lightdm/lightdm.conf"), &["autologin-user", "autologin-user-timeout"])?;
        if let Ok(rd) = fs::read_dir(p(root, "etc/lightdm/lightdm.conf.d")) {
            for e in rd.flatten() {
                yorum_yap_dosya(&e.path(), &["autologin-user", "autologin-user-timeout"])?;
            }
        }
        for rel in GDM_CONFS {
            yorum_yap_dosya(&p(root, rel), &["AutomaticLoginEnable", "AutomaticLogin"])?;
        }
        yorum_yap_dosya(&p(root, "etc/sddm.conf"), &["User", "Session"])?;
        if let Ok(rd) = fs::read_dir(p(root, "etc/sddm.conf.d")) {
            for e in rd.flatten() {
                yorum_yap_dosya(&e.path(), &["User", "Session"])?;
            }
        }
        Ok(())
    }

    /// SDDM için masaüstü oturumu: son kullanılan, yoksa ilk bulunan (X11 zorlandıysa X11).
    fn sddm_oturumu(root: &Path) -> String {
        if let Some(s) = fs::read_to_string(p(root, "var/lib/sddm/state.conf"))
            .ok()
            .and_then(|t| t.lines().filter_map(|l| l.strip_prefix("Session=")).last().map(str::to_string))
            .filter(|s| !s.is_empty())
        {
            return Path::new(&s).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or(s);
        }
        let dirs: &[&str] = if p(root, SDDM_X11).exists() {
            &["usr/share/xsessions"]
        } else {
            &["usr/share/wayland-sessions", "usr/share/xsessions"]
        };
        for d in dirs {
            if let Ok(rd) = fs::read_dir(p(root, d)) {
                let mut v: Vec<String> = rd
                    .flatten()
                    .map(|e| e.file_name().to_string_lossy().into_owned())
                    .filter(|n| n.ends_with(".desktop"))
                    .collect();
                v.sort();
                if let Some(first) = v.into_iter().next() {
                    return first;
                }
            }
        }
        String::new()
    }

    /// `hesap` için otomatik girişi açar. Dönen: giriş yöneticisinin adı.
    pub fn ac(root: &Path, hesap: &str) -> Result<String, String> {
        if !hesaplar(root).iter().any(|h| h == hesap) {
            return Err(tr!("'{kullanici}' hesabı bu bilgisayarda yok", kullanici = hesap));
        }
        let dm = giris_yoneticisi(root);
        if !matches!(dm.as_str(), "lightdm" | "gdm3" | "gdm" | "sddm") {
            return Err(tr!("giriş yöneticisi tanınmadı ({yonetici}); otomatik girişi sistem ayarlarından açın", yonetici = if dm.is_empty() { "?" } else { dm.as_str() }));
        }
        eski_haline(root)?;
        match dm.as_str() {
            "lightdm" => {
                // lightdm.conf, conf.d dosyalarından sonra okunur: oradaki eski ayar bizimkini ezmesin.
                yorum_yap_dosya(&p(root, "etc/lightdm/lightdm.conf"), &["autologin-user", "autologin-user-timeout"])?;
                yaz(&p(root, LIGHTDM), &format!("{HEADER}\n[Seat:*]\nautologin-user={hesap}\nautologin-user-timeout=0\n"))?;
                // Bazı dağıtımlarda (Ubuntu) LightDM otomatik girişi "autologin" grubundaki kullanıcılara izin verir.
                if root == Path::new("/") && fs::read_to_string("/etc/group").is_ok_and(|g| g.lines().any(|l| l.starts_with("autologin:"))) {
                    let _ = std::process::Command::new("usermod").args(["-aG", "autologin", hesap]).status();
                }
            }
            "gdm3" | "gdm" => {
                let f = gdm_conf(root);
                let text = fs::read_to_string(&f).unwrap_or_else(|_| "[daemon]\n".into());
                let text = yorum_yap(&text, &["AutomaticLoginEnable", "AutomaticLogin"]);
                let ekle = format!("{MARK}\nAutomaticLoginEnable=true\nAutomaticLogin={hesap}\n");
                let mut out = String::with_capacity(text.len() + ekle.len());
                let mut eklendi = false;
                for l in text.split_inclusive('\n') {
                    out.push_str(l);
                    if !eklendi && l.trim() == "[daemon]" {
                        if !l.ends_with('\n') {
                            out.push('\n');
                        }
                        out.push_str(&ekle);
                        eklendi = true;
                    }
                }
                if !eklendi {
                    out.push_str(&format!("\n[daemon]\n{ekle}"));
                }
                yaz(&f, &out)?;
            }
            _ => {
                // /etc/sddm.conf, conf.d dosyalarını ezer.
                yorum_yap_dosya(&p(root, "etc/sddm.conf"), &["User", "Session"])?;
                let s = sddm_oturumu(root);
                yaz(&p(root, SDDM), &format!("{HEADER}\n[Autologin]\nUser={hesap}\nSession={s}\nRelogin=false\n"))?;
            }
        }
        Ok(dm)
    }
}

#[cfg(windows)]
mod win {
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, HANDLE};
    use windows_sys::Win32::Security::Authentication::Identity::{
        LsaClose, LsaNtStatusToWinError, LsaOpenPolicy, LsaStorePrivateData, LSA_OBJECT_ATTRIBUTES,
        LSA_UNICODE_STRING, POLICY_CREATE_SECRET,
    };
    use windows_sys::Win32::Security::{LogonUserW, LOGON32_LOGON_INTERACTIVE, LOGON32_PROVIDER_DEFAULT};
    use windows_sys::Win32::System::Registry::{
        RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW, HKEY_LOCAL_MACHINE, REG_DWORD, REG_SZ, RRF_RT_REG_SZ,
    };

    const WINLOGON: &str = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Winlogon";
    /// Windows 10/11: "Windows Hello ile oturum açmayı zorunlu kıl" açıkken otomatik giriş yok sayılır.
    const PASSWORDLESS: &str = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\PasswordLess\Device";
    /// KilitX'in ayarladığını hatırlar: kaldırırken başkasının ayarına dokunulmasın.
    const MARK_KEY: &str = r"SOFTWARE\KilitX";
    /// 1.20 ve öncesinin kaydı
    const OLD_MARK_KEY: &str = r"SOFTWARE\LabKilit";
    const MARK_VALUE: &str = "OtomatikGiris";
    /// ERROR_ACCOUNT_RESTRICTION: boş şifreli hesaplar LogonUser ile doğrulanamaz (ilke), giriş yine çalışır.
    const ERROR_ACCOUNT_RESTRICTION: u32 = 1327;

    fn w(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn set_sz(key: &str, name: &str, value: &str) -> Result<(), String> {
        let data = w(value);
        let r = unsafe {
            RegSetKeyValueW(HKEY_LOCAL_MACHINE, w(key).as_ptr(), w(name).as_ptr(), REG_SZ, data.as_ptr().cast(), (data.len() * 2) as u32)
        };
        if r == 0 { Ok(()) } else { Err(kilitx_common::tr!("kayıt defteri yazılamadı ({anahtar}): hata {kod}", anahtar = format!("{key}\\{name}"), kod = r)) }
    }

    fn set_dword(key: &str, name: &str, value: u32) -> Result<(), String> {
        let r = unsafe {
            RegSetKeyValueW(HKEY_LOCAL_MACHINE, w(key).as_ptr(), w(name).as_ptr(), REG_DWORD, (&value as *const u32).cast(), 4)
        };
        if r == 0 { Ok(()) } else { Err(kilitx_common::tr!("kayıt defteri yazılamadı ({anahtar}): hata {kod}", anahtar = format!("{key}\\{name}"), kod = r)) }
    }

    fn get_sz(key: &str, name: &str) -> Option<String> {
        let mut buf = vec![0u16; 512];
        let mut len = (buf.len() * 2) as u32;
        let r = unsafe {
            RegGetValueW(HKEY_LOCAL_MACHINE, w(key).as_ptr(), w(name).as_ptr(), RRF_RT_REG_SZ, null_mut(), buf.as_mut_ptr().cast(), &mut len)
        };
        if r != 0 {
            return None;
        }
        let n = (len as usize / 2).saturating_sub(1);
        Some(String::from_utf16_lossy(&buf[..n.min(buf.len())]))
    }

    fn delete(key: &str, name: &str) {
        unsafe { RegDeleteKeyValueW(HKEY_LOCAL_MACHINE, w(key).as_ptr(), w(name).as_ptr()) };
    }

    /// LSA gizli değeri "DefaultPassword": Winlogon otomatik girişte şifreyi buradan okur.
    /// `None` gizli değeri siler.
    fn store_secret(password: Option<&str>) -> Result<(), String> {
        unsafe {
            let attrs: LSA_OBJECT_ATTRIBUTES = std::mem::zeroed();
            let mut policy = 0isize as _;
            let st = LsaOpenPolicy(null(), &attrs, POLICY_CREATE_SECRET as u32, &mut policy);
            if st != 0 {
                return Err(kilitx_common::tr!("LSA açılamadı: hata {kod}", kod = LsaNtStatusToWinError(st)));
            }
            let mut name = "DefaultPassword".encode_utf16().collect::<Vec<u16>>();
            let key = LSA_UNICODE_STRING {
                Length: (name.len() * 2) as u16,
                MaximumLength: (name.len() * 2) as u16,
                Buffer: name.as_mut_ptr(),
            };
            let mut pw: Vec<u16> = password.unwrap_or("").encode_utf16().collect();
            let data = LSA_UNICODE_STRING {
                Length: (pw.len() * 2) as u16,
                MaximumLength: (pw.len() * 2) as u16,
                Buffer: pw.as_mut_ptr(),
            };
            let st = LsaStorePrivateData(policy, &key, if password.is_some() { &data } else { null() });
            // Şifre bellekte kalmasın.
            pw.iter_mut().for_each(|c| *c = 0);
            LsaClose(policy);
            // Silinecek gizli değer yoksa (STATUS_OBJECT_NAME_NOT_FOUND) sorun değil.
            if st != 0 && !(password.is_none() && LsaNtStatusToWinError(st) == 2) {
                return Err(kilitx_common::tr!("şifre saklanamadı: hata {kod}", kod = LsaNtStatusToWinError(st)));
            }
        }
        Ok(())
    }

    /// Şifre doğru mu? Boş şifreli hesaplarda Windows ilkesi doğrulamaya izin vermez; kabul edilir.
    fn check_password(user: &str, domain: &str, password: &str) -> Result<(), String> {
        let mut token: HANDLE = null_mut();
        let ok = unsafe {
            LogonUserW(
                w(user).as_ptr(),
                w(domain).as_ptr(),
                w(password).as_ptr(),
                LOGON32_LOGON_INTERACTIVE,
                LOGON32_PROVIDER_DEFAULT,
                &mut token,
            )
        };
        if ok != 0 {
            unsafe { CloseHandle(token) };
            return Ok(());
        }
        let err = unsafe { GetLastError() };
        if password.is_empty() && err == ERROR_ACCOUNT_RESTRICTION {
            return Ok(());
        }
        Err(match err {
            1326 => kilitx_common::tr!("'{kullanici}' hesabının şifresi yanlış ya da böyle bir hesap yok", kullanici = user),
            _ => kilitx_common::tr!("'{kullanici}' hesabı doğrulanamadı (hata {kod})", kullanici = user, kod = err),
        })
    }

    pub fn enable(user_arg: &str, password: &str) -> Result<(), String> {
        let (user, mut domain) = super::split_user(user_arg);
        if user.eq_ignore_ascii_case("SYSTEM") || user.is_empty() {
            return Err(kilitx_common::tr!("geçerli bir kullanıcı hesabı verilmedi").into());
        }
        if domain.is_empty() || domain == "." {
            domain = std::env::var("COMPUTERNAME").unwrap_or_default();
        }
        check_password(&user, &domain, password)?;
        store_secret(Some(password))?;
        // Eski sürümlerin ya da başka araçların düz metin şifresi kalmasın.
        delete(WINLOGON, "DefaultPassword");
        set_sz(WINLOGON, "DefaultUserName", &user)?;
        set_sz(WINLOGON, "DefaultDomainName", &domain)?;
        set_sz(WINLOGON, "AutoAdminLogon", "1")?;
        delete(WINLOGON, "AutoLogonCount");
        let _ = set_dword(PASSWORDLESS, "DevicePasswordLessBuildVersion", 0);
        set_sz(MARK_KEY, MARK_VALUE, &format!("{domain}\\{user}"))?;
        delete(OLD_MARK_KEY, MARK_VALUE);
        Ok(())
    }

    /// Bu bilgisayardaki etkin yerel hesaplar.
    pub fn accounts() -> Vec<String> {
        use windows_sys::Win32::NetworkManagement::NetManagement::{
            NetApiBufferFree, NetUserEnum, FILTER_NORMAL_ACCOUNT, MAX_PREFERRED_LENGTH, UF_ACCOUNTDISABLE, USER_INFO_1,
        };
        let mut out = Vec::new();
        unsafe {
            let mut buf: *mut u8 = null_mut();
            let (mut read, mut total) = (0u32, 0u32);
            let r = NetUserEnum(null(), 1, FILTER_NORMAL_ACCOUNT, &mut buf, MAX_PREFERRED_LENGTH, &mut read, &mut total, null_mut());
            if r == 0 && !buf.is_null() {
                for u in std::slice::from_raw_parts(buf.cast::<USER_INFO_1>(), read as usize) {
                    if u.usri1_flags & UF_ACCOUNTDISABLE == 0 {
                        let len = (0..).take_while(|&i| *u.usri1_name.add(i) != 0).count();
                        out.push(String::from_utf16_lossy(std::slice::from_raw_parts(u.usri1_name, len)));
                    }
                }
            }
            if !buf.is_null() {
                NetApiBufferFree(buf.cast());
            }
        }
        out.sort();
        out
    }

    /// Konsoldan bir satır okur; konsol kapandıysa `None`.
    fn line(prompt: &str) -> Option<String> {
        use std::io::Write;
        print!("{prompt}");
        let _ = std::io::stdout().flush();
        let mut s = String::new();
        match std::io::stdin().read_line(&mut s) {
            Ok(n) if n > 0 => Some(s.trim_end_matches(['\r', '\n']).to_string()),
            _ => None,
        }
    }

    /// Yazılanı ekranda göstermeden okur.
    fn password(prompt: &str) -> Option<String> {
        use windows_sys::Win32::System::Console::{GetConsoleMode, GetStdHandle, SetConsoleMode, ENABLE_ECHO_INPUT, STD_INPUT_HANDLE};
        unsafe {
            let h = GetStdHandle(STD_INPUT_HANDLE);
            let mut mode = 0u32;
            let hidden = GetConsoleMode(h, &mut mode) != 0 && SetConsoleMode(h, mode & !ENABLE_ECHO_INPUT) != 0;
            let s = line(prompt);
            if hidden {
                SetConsoleMode(h, mode);
                println!();
            }
            s
        }
    }

    /// Soruyu görebilecek biri var mı? Oturum 0'da (uzaktan dağıtım, SYSTEM) pencere görünmez.
    pub fn can_ask() -> bool {
        use windows_sys::Win32::System::RemoteDesktop::ProcessIdToSessionId;
        let mut session = 0u32;
        unsafe { ProcessIdToSessionId(std::process::id(), &mut session) != 0 && session != 0 }
    }

    /// Soruları konsolda sorar. Hesap seçilmezse `false`.
    pub fn ask(name: bool, account: bool) -> bool {
        use kilitx_common::tr;
        use windows_sys::Win32::System::Console::{AllocConsole, SetConsoleTitleW};
        unsafe {
            AllocConsole();
            SetConsoleTitleW(w(tr!("KilitX kurulumu")).as_ptr());
        }
        if name {
            let Some(n) = line(tr!("Bilgisayarın adı (ör. Tahta 10-A; boş: değişmesin): ")) else { return false };
            if let Err(e) = kilitx_common::kurulum::save_name(&n) {
                println!("{}", tr!("Bilgisayarın adı kaydedilemedi: {hata}", hata = e));
            }
            println!();
        }
        if !account {
            return true;
        }
        let users = accounts();
        println!("{}\n", tr!("Bilgisayar hangi kullanıcıyla şifre sorulmadan otomatik açılsın?"));
        for (i, u) in users.iter().enumerate() {
            println!("  {}) {u}", i + 1);
        }
        println!("  -) {}\n", tr!("Otomatik giriş ayarlanmasın"));
        loop {
            let Some(answer) = line(tr!("Seçiminiz (numara ya da hesap adı): ")) else { return false };
            if answer.trim() == "-" {
                return false;
            }
            let Some(user) = super::pick(&answer, &users) else {
                println!("{}", tr!("Böyle bir hesap yok. Listeden bir numara ya da hesap adı yazın."));
                continue;
            };
            let Some(pw) = password(&tr!("'{kullanici}' hesabının şifresi (PIN değil; şifresizse boş bırakın): ", kullanici = user)) else {
                return false;
            };
            match enable(&user, &pw) {
                Ok(()) => return true,
                Err(e) => println!("{}\n", tr!("Otomatik giriş ayarlanamadı: {hata}", hata = e)),
            }
        }
    }

    pub fn keep() {
        let Some(mark) = get_sz(MARK_KEY, MARK_VALUE) else { return };
        // Otomatik giriş sonradan kapatıldıysa (yönetici ya da Windows) karışılmaz.
        if get_sz(WINLOGON, "AutoAdminLogon").as_deref() != Some("1") {
            return;
        }
        let (user, domain) = super::split_user(&mark);
        for (name, value) in [("DefaultUserName", user), ("DefaultDomainName", domain)] {
            if get_sz(WINLOGON, name).is_none_or(|v| !v.eq_ignore_ascii_case(&value)) {
                let _ = set_sz(WINLOGON, name, &value);
            }
        }
    }

    /// Oturum açabilen hesaplar ve şimdiki ayar (KilitX'in ya da başkasının).
    pub fn durum() -> kilitx_common::otomatik_giris::Durum {
        let mut hesap = String::new();
        if get_sz(WINLOGON, "AutoAdminLogon").as_deref() == Some("1") {
            let user = get_sz(WINLOGON, "DefaultUserName").unwrap_or_default();
            let domain = get_sz(WINLOGON, "DefaultDomainName").unwrap_or_default();
            let local = std::env::var("COMPUTERNAME").unwrap_or_default();
            hesap = if domain.is_empty() || domain == "." || domain.eq_ignore_ascii_case(&local) { user } else { format!("{domain}\\{user}") };
        }
        kilitx_common::otomatik_giris::Durum { hesaplar: accounts(), hesap, sifre_gerekir: true, hata: String::new() }
    }

    /// Otomatik girişi kim açmış olursa olsun kapatır (panelin ya da yöneticinin isteği).
    pub fn disable_any() -> Result<(), String> {
        set_sz(WINLOGON, "AutoAdminLogon", "0")?;
        store_secret(None)?;
        delete(WINLOGON, "DefaultPassword");
        delete(MARK_KEY, MARK_VALUE);
        delete(OLD_MARK_KEY, MARK_VALUE);
        Ok(())
    }

    /// Yalnızca KilitX'in açtığı otomatik girişi kapatır. Kapattıysa `true`.
    pub fn disable() -> Result<bool, String> {
        if get_sz(MARK_KEY, MARK_VALUE).is_none() && get_sz(OLD_MARK_KEY, MARK_VALUE).is_none() {
            return Ok(false);
        }
        set_sz(WINLOGON, "AutoAdminLogon", "0")?;
        store_secret(None)?;
        delete(WINLOGON, "DefaultPassword");
        delete(MARK_KEY, MARK_VALUE);
        delete(OLD_MARK_KEY, MARK_VALUE);
        Ok(true)
    }
}

#[cfg(test)]
mod linux_tests {
    use super::linux::*;
    use std::fs;
    use std::path::{Path, PathBuf};

    fn root(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("kilitx-otogiris-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(d.join("etc/X11")).unwrap();
        fs::write(
            d.join("etc/passwd"),
            "root:x:0:0:root:/root:/bin/bash\nogrenci:x:1000:1000:Öğrenci,,,:/home/ogrenci:/bin/bash\n\
             yonetici:x:1001:1001::/home/yonetici:/bin/zsh\nnobody:x:65534:65534::/:/usr/sbin/nologin\n\
             servis:x:1002:1002::/:/bin/false\n",
        )
        .unwrap();
        d
    }

    fn dm(r: &Path, name: &str) {
        fs::write(r.join("etc/X11/default-display-manager"), format!("/usr/sbin/{name}\n")).unwrap();
    }

    fn read(r: &Path, rel: &str) -> String {
        fs::read_to_string(r.join(rel)).unwrap_or_default()
    }

    #[test]
    fn lists_login_accounts() {
        let r = root("hesap");
        dm(&r, "lightdm");
        let d = durum(&r);
        assert_eq!(d.hesaplar, ["ogrenci", "yonetici"]);
        assert!(!d.sifre_gerekir && d.hata.is_empty() && d.hesap.is_empty());
        dm(&r, "xdm");
        assert!(!durum(&r).hata.is_empty());
        assert!(ac(&r, "ogrenci").is_err());
        let _ = fs::remove_dir_all(&r);
    }

    #[test]
    fn lightdm_on_switch_and_off() {
        let r = root("lightdm");
        dm(&r, "lightdm");
        fs::create_dir_all(r.join("etc/lightdm")).unwrap();
        fs::write(r.join("etc/lightdm/lightdm.conf"), "[Seat:*]\nautologin-user=eski\ngreeter-session=x\n").unwrap();
        assert_eq!(durum(&r).hesap, "eski");
        assert!(ac(&r, "yok").is_err());
        assert_eq!(ac(&r, "ogrenci").unwrap(), "lightdm");
        assert!(read(&r, "etc/lightdm/lightdm.conf").contains("#kilitx# autologin-user=eski"));
        assert!(read(&r, "etc/lightdm/lightdm.conf.d/90-kilitx-otomatik-giris.conf").contains("autologin-user=ogrenci\n"));
        assert_eq!(durum(&r).hesap, "ogrenci");
        ac(&r, "yonetici").unwrap();
        assert_eq!(durum(&r).hesap, "yonetici");
        // Kapatınca başkasının ayarı da devre dışı kalır; eski hâline dönünce geri gelir.
        kapat(&r).unwrap();
        assert_eq!(durum(&r).hesap, "");
        assert!(!r.join("etc/lightdm/lightdm.conf.d/90-kilitx-otomatik-giris.conf").exists());
        eski_haline(&r).unwrap();
        assert_eq!(read(&r, "etc/lightdm/lightdm.conf"), "[Seat:*]\nautologin-user=eski\ngreeter-session=x\n");
        let _ = fs::remove_dir_all(&r);
    }

    #[test]
    fn gdm_on_and_off() {
        let r = root("gdm");
        dm(&r, "gdm3");
        fs::create_dir_all(r.join("etc/gdm3")).unwrap();
        let orig = "[daemon]\nAutomaticLoginEnable=false\nWaylandEnable=false\n\n[security]\n";
        fs::write(r.join("etc/gdm3/daemon.conf"), orig).unwrap();
        ac(&r, "ogrenci").unwrap();
        let t = read(&r, "etc/gdm3/daemon.conf");
        assert!(t.starts_with("[daemon]\n# kilitx-otomatik-giris\nAutomaticLoginEnable=true\nAutomaticLogin=ogrenci\n"), "{t}");
        assert!(t.contains("#kilitx# AutomaticLoginEnable=false"));
        assert_eq!(durum(&r).hesap, "ogrenci");
        ac(&r, "yonetici").unwrap();
        assert_eq!(durum(&r).hesap, "yonetici");
        assert_eq!(read(&r, "etc/gdm3/daemon.conf").matches("AutomaticLogin=").count(), 1);
        eski_haline(&r).unwrap();
        assert_eq!(read(&r, "etc/gdm3/daemon.conf"), orig);
        let _ = fs::remove_dir_all(&r);
    }

    #[test]
    fn sddm_on_and_off() {
        let r = root("sddm");
        dm(&r, "sddm");
        fs::create_dir_all(r.join("usr/share/xsessions")).unwrap();
        fs::write(r.join("usr/share/xsessions/plasma.desktop"), "").unwrap();
        fs::write(r.join("etc/sddm.conf"), "[Autologin]\nUser=eski\nSession=x.desktop\n").unwrap();
        ac(&r, "ogrenci").unwrap();
        let t = read(&r, "etc/sddm.conf.d/90-kilitx-otomatik-giris.conf");
        assert!(t.contains("User=ogrenci\nSession=plasma.desktop\n"), "{t}");
        assert!(read(&r, "etc/sddm.conf").contains("#kilitx# User=eski"));
        assert_eq!(durum(&r).hesap, "ogrenci");
        eski_haline(&r).unwrap();
        assert_eq!(read(&r, "etc/sddm.conf"), "[Autologin]\nUser=eski\nSession=x.desktop\n");
        let _ = fs::remove_dir_all(&r);
    }

    #[test]
    fn comment_and_restore_text() {
        let t = "a=1\n  autologin-user = x\nautologin-user-timeout=0\n#autologin-user=y\n";
        let c = yorum_yap(t, &["autologin-user"]);
        assert_eq!(c, "a=1\n#kilitx#   autologin-user = x\nautologin-user-timeout=0\n#autologin-user=y\n");
        assert_eq!(geri_al(&c), t);
    }
}

#[cfg(test)]
mod tests {
    use super::{pick, split_user};

    #[test]
    fn picks_account() {
        let users = ["Müdür".to_string(), "ogrenci".to_string()];
        assert_eq!(pick(" 2 ", &users).as_deref(), Some("ogrenci"));
        assert_eq!(pick("OGRENCI", &users).as_deref(), Some("ogrenci"));
        assert_eq!(pick(r"OKUL\ali", &users).as_deref(), Some(r"OKUL\ali"));
        for bad in ["0", "3", "", "  "] {
            assert_eq!(pick(bad, &users), None);
        }
    }

    #[test]
    fn splits_domain() {
        assert_eq!(split_user(r"OKUL\ogrenci"), ("ogrenci".into(), "OKUL".into()));
        assert_eq!(split_user("ogrenci"), ("ogrenci".into(), String::new()));
    }
}
