//! Yönetici yetkisi gereken işler (panelin kendi güncellemesi, eklentiyi bu bilgisayara kurma).
//!
//! Panel yönetici yetkisiyle çalışmıyorsa KilitX'in kendi penceresi yönetici hesabının adını ve şifresini
//! sorar. Şifre doğrulanır ve bu bilgisayarda, yalnızca panelin çalıştığı kullanıcı hesabının açabileceği
//! biçimde şifrelenip saklanır (Windows: DPAPI; Linux: kullanıcıya özel, 0600 izinli ve bilgisayara bağlı
//! anahtarla şifreli dosya). Sonraki işlerde sorulmaz; şifre değişmişse (yanlış çıkarsa) yeniden sorulur.
//!
//! - Linux: komut `sudo` ile çalışır; şifre panelin çalıştığı hesabın şifresidir (hesap `sudo` grubunda
//!   olmalı). `sudo` yoksa ya da pencere kapatılırsa eskisi gibi `pkexec` kullanılır.
//! - Windows: panel zaten yönetici yetkisiyle çalışıyorsa doğrudan; panelin hesabı yönetici ise Windows'un
//!   onay penceresi (Evet / Hayır) çıkar, şifre gerekmez. Standart hesapta komut kayıtlı yönetici hesabıyla
//!   başlatılır; Windows güvenlik gereği yine yalnızca Evet / Hayır onayı ister (şifre sorulmaz).

use std::path::{Path, PathBuf};
use std::sync::{Condvar, Mutex, OnceLock};

use eframe::egui::{self, Color32, RichText};
use kilitx_common::tr;
use serde::{Deserialize, Serialize};

/// Kayıtlı yönetici hesabı.
#[derive(Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Kimlik {
    pub ad: String,
    pub sifre: String,
}

impl std::fmt::Debug for Kimlik {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Kimlik").field("ad", &self.ad).field("sifre", &"***").finish()
    }
}

/// Komutun sonucu.
enum Hata {
    /// Şifre ya da hesap yanlış: kayıt silinir, yeniden sorulur.
    Kimlik(String),
    Diger(String),
}

fn dosya() -> PathBuf {
    kilitx_common::util::data_dir().join("yonetici.dat")
}

/// Kayıtlı yönetici hesabı.
pub fn kayitli() -> Option<Kimlik> {
    let b = std::fs::read(dosya()).ok()?;
    let plain = sifre_coz(&b)?;
    serde_json::from_slice(&plain).ok().filter(|k: &Kimlik| !k.ad.is_empty())
}

fn kaydet(k: &Kimlik) -> Result<(), String> {
    let plain = serde_json::to_vec(k).map_err(|e| e.to_string())?;
    let data = sifrele(&plain).ok_or(tr!("Şifre bu bilgisayarda saklanamadı"))?;
    let path = dosya();
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    #[cfg(unix)]
    {
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;
        let mut f = std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(&path).map_err(|e| e.to_string())?;
        f.write_all(&data).map_err(|e| e.to_string())
    }
    #[cfg(not(unix))]
    std::fs::write(&path, data).map_err(|e| e.to_string())
}

/// Kayıtlı yönetici şifresini siler.
pub fn unut() {
    let _ = std::fs::remove_file(dosya());
}

/// "Yönetici şifresi kayıtlı [Unut]" satırı (şifre kayıtlıysa).
pub fn kayit_satiri(ui: &mut egui::Ui) {
    if !dosya().is_file() {
        return;
    }
    ui.horizontal(|ui| {
        ui.weak(tr!("🛡 Yönetici şifresi bu bilgisayarda kayıtlı; sorulmadan kullanılır."));
        if ui.small_button(tr!("Unut")).on_hover_text(tr!("Bir sonraki işlemde yönetici adı ve şifresi yeniden sorulur.")).clicked() {
            unut();
        }
    });
}

/// Varsayılan yönetici hesabı adı (Linux: panelin çalıştığı hesap).
fn varsayilan_ad() -> String {
    #[cfg(unix)]
    return linux::kullanici();
    #[cfg(windows)]
    return String::from("Administrator");
    #[allow(unreachable_code)]
    String::new()
}

/// Linux'ta ad değiştirilemez: `sudo` panelin hesabının şifresini ister.
fn ad_sabit() -> bool {
    cfg!(unix)
}

// ---------------------------------------------------------------- şifre sorma (arka plan iş parçacığından)

#[derive(Default)]
struct Istek {
    /// Pencere açık
    acik: bool,
    /// Önceki deneme yanlış çıktıysa nedeni
    hata: String,
    /// Pencerenin sonucu (`Some(None)`: vazgeçildi)
    sonuc: Option<Option<Kimlik>>,
}

struct Ortak {
    istek: Mutex<Istek>,
    cv: Condvar,
    ctx: OnceLock<egui::Context>,
}

fn ortak() -> &'static Ortak {
    static O: OnceLock<Ortak> = OnceLock::new();
    O.get_or_init(|| Ortak { istek: Mutex::new(Istek::default()), cv: Condvar::new(), ctx: OnceLock::new() })
}

/// Arka plandaki işin pencereyi açabilmesi için (uygulama başlarken bir kez).
pub fn baslat(ctx: &egui::Context) {
    let _ = ortak().ctx.set(ctx.clone());
}

/// Kayıtlı hesabı verir; yoksa pencereyi açıp kullanıcıyı bekler (yalnızca arka plan iş parçacığından).
/// `None`: vazgeçildi.
fn kimlik_al(hata: &str) -> Option<Kimlik> {
    if hata.is_empty() {
        if let Some(k) = kayitli() {
            return Some(k);
        }
    }
    let o = ortak();
    let mut g = o.istek.lock().unwrap_or_else(|e| e.into_inner());
    *g = Istek { acik: true, hata: hata.to_string(), sonuc: None };
    if let Some(ctx) = o.ctx.get() {
        ctx.request_repaint();
    } else {
        return None;
    }
    loop {
        if let Some(r) = g.sonuc.take() {
            return r;
        }
        g = o.cv.wait(g).unwrap_or_else(|e| e.into_inner());
    }
}

fn bitir(sonuc: Option<Kimlik>) {
    let o = ortak();
    let mut g = o.istek.lock().unwrap_or_else(|e| e.into_inner());
    g.acik = false;
    g.sonuc = Some(sonuc);
    o.cv.notify_all();
}

/// Yönetici hesabı penceresi (her karede çağrılır).
#[derive(Default)]
pub struct YetkiWin {
    ad: String,
    sifre: String,
    hata: String,
    /// Doğrulama sürüyor
    bekliyor: Option<std::sync::mpsc::Receiver<Result<Kimlik, String>>>,
    hazir: bool,
}

impl YetkiWin {
    pub fn show(&mut self, ctx: &egui::Context) {
        let (acik, onceki) = {
            let g = ortak().istek.lock().unwrap_or_else(|e| e.into_inner());
            (g.acik, g.hata.clone())
        };
        if !acik {
            if self.hazir {
                *self = YetkiWin::default();
            }
            return;
        }
        if !self.hazir {
            self.hazir = true;
            self.ad = kayitli().map(|k| k.ad).unwrap_or_else(varsayilan_ad);
            self.hata = onceki;
        }
        if let Some(rx) = &self.bekliyor {
            match rx.try_recv() {
                Ok(Ok(k)) => {
                    self.bekliyor = None;
                    self.sifre.clear();
                    if let Err(e) = kaydet(&k) {
                        eprintln!("Yönetici şifresi kaydedilemedi: {e}");
                    }
                    bitir(Some(k));
                    return;
                }
                Ok(Err(e)) => {
                    self.bekliyor = None;
                    self.hata = e;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => ctx.request_repaint_after(std::time::Duration::from_millis(200)),
                Err(std::sync::mpsc::TryRecvError::Disconnected) => self.bekliyor = None,
            }
        }
        let mut gonder = false;
        let mut vazgec = false;
        egui::Window::new(tr!("Yönetici yetkisi gerekiyor"))
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .default_width(420.0)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("🛡").size(34.0).color(Color32::from_rgb(26, 92, 170)));
                    ui.vertical(|ui| {
                        ui.label(RichText::new(tr!("Bu işlem bilgisayarda yönetici yetkisi istiyor.")).strong());
                        ui.label(tr!("Yönetici hesabının adını ve şifresini girin. Şifre bu bilgisayarda şifrelenmiş olarak saklanır ve bir daha sorulmaz."));
                    });
                });
                ui.add_space(8.0);
                let calisiyor = self.bekliyor.is_some();
                egui::Grid::new("yetki-grid").num_columns(2).spacing([10.0, 8.0]).show(ui, |ui| {
                    ui.label(tr!("Yönetici adı:"));
                    ui.add_enabled(!ad_sabit() && !calisiyor, egui::TextEdit::singleline(&mut self.ad).desired_width(240.0));
                    ui.end_row();
                    ui.label(tr!("Şifre:"));
                    let r = ui.add_enabled(!calisiyor, egui::TextEdit::singleline(&mut self.sifre).password(true).desired_width(240.0));
                    if self.sifre.is_empty() && !calisiyor {
                        r.request_focus();
                    }
                    if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        gonder = true;
                    }
                    ui.end_row();
                });
                if ad_sabit() {
                    ui.weak(tr!("Linux'ta panelin açık olduğu hesabın şifresi kullanılır; hesap sudo grubunda olmalı."));
                } else {
                    ui.weak(tr!("Etki alanı hesabı için ALAN\\ad yazın. Windows yine de bir kez Evet / Hayır onayı isteyebilir."));
                }
                if !self.hata.is_empty() {
                    ui.colored_label(Color32::from_rgb(190, 40, 40), format!("⚠ {}", self.hata));
                }
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if calisiyor {
                        ui.spinner();
                        ui.label(tr!("Doğrulanıyor…"));
                    } else {
                        let can = !self.ad.trim().is_empty();
                        if ui.add_enabled(can, egui::Button::new(RichText::new(tr!("Kaydet ve devam et")).strong())).clicked() {
                            gonder = true;
                        }
                        if ui.button(tr!("Vazgeç")).clicked() {
                            vazgec = true;
                        }
                    }
                });
            });
        if gonder && self.bekliyor.is_none() && !self.ad.trim().is_empty() {
            let k = Kimlik { ad: self.ad.trim().to_string(), sifre: self.sifre.clone() };
            let (tx, rx) = std::sync::mpsc::channel();
            self.bekliyor = Some(rx);
            self.hata.clear();
            let ctx = ctx.clone();
            std::thread::spawn(move || {
                let _ = tx.send(dogrula(&k).map(|()| k));
                ctx.request_repaint();
            });
        }
        if vazgec {
            self.sifre.clear();
            bitir(None);
        }
    }
}

/// Hesabın şifresini doğrular (kaydetmeden önce).
fn dogrula(k: &Kimlik) -> Result<(), String> {
    #[cfg(unix)]
    return linux::dogrula(k);
    #[cfg(windows)]
    return win::dogrula(k);
    #[allow(unreachable_code)]
    {
        let _ = k;
        Ok(())
    }
}

// ---------------------------------------------------------------- komut çalıştırma

/// `program`ı yönetici yetkisiyle çalıştırır ve bitmesini bekler (arka plan iş parçacığından çağrılır).
/// Gerekirse yönetici şifresi sorulur. Dönen: çıkış kodu.
pub fn calistir(program: &Path, args: &[String]) -> Result<i32, String> {
    #[cfg(unix)]
    {
        if linux::root() {
            return std::process::Command::new(program).args(args).status().map(|s| s.code().unwrap_or(-1)).map_err(|e| e.to_string());
        }
        if linux::sudo_var() {
            let mut hata = String::new();
            for _ in 0..3 {
                let Some(k) = kimlik_al(&hata) else { break };
                match linux::sudo(&k, program, args) {
                    Ok(code) => return Ok(code),
                    Err(Hata::Kimlik(e)) => {
                        unut();
                        hata = e;
                    }
                    Err(Hata::Diger(e)) => return Err(e),
                }
            }
        }
        // sudo yok ya da vazgeçildi: sistemin kendi yetki penceresi.
        std::process::Command::new("pkexec")
            .arg(program)
            .args(args)
            .status()
            .map(|s| s.code().unwrap_or(-1))
            .map_err(|e| tr!("pkexec çalıştırılamadı: {hata}", hata = e))
    }
    #[cfg(windows)]
    {
        match win::seviye() {
            win::Seviye::Tam => win::dogrudan(program, args),
            win::Seviye::Sinirli => win::runas(program, args),
            win::Seviye::Standart => {
                let mut hata = String::new();
                for _ in 0..3 {
                    let Some(k) = kimlik_al(&hata) else { break };
                    match win::kimlikle(&k, program, args) {
                        Ok(code) => return Ok(code),
                        Err(Hata::Kimlik(e)) => {
                            unut();
                            hata = e;
                        }
                        Err(Hata::Diger(e)) => return Err(e),
                    }
                }
                // Vazgeçildi: Windows'un kendi penceresi yönetici adını ve şifresini sorar.
                win::runas(program, args)
            }
        }
    }
}

/// Windows kurulumu bitince paneli bu kullanıcıyla yeniden açacak bir bekçi başlatır (kurulum başka
/// hesapla çalışıyorsa kendi açtığı panel o hesapla açılırdı). Dönen: bekçi başlatıldı mı.
#[cfg(windows)]
pub fn panel_bekcisi(kurulum: &Path) -> bool {
    win::panel_bekcisi(kurulum)
}

/// Kayıtlı şifreyle başka hesapta mı çalışılacak (Windows kurulumu paneli kendisi yeniden açmasın)?
#[cfg(windows)]
pub fn baska_hesapla() -> bool {
    win::seviye() == win::Seviye::Standart
}

// ---------------------------------------------------------------- saklama

#[cfg(windows)]
fn sifrele(plain: &[u8]) -> Option<Vec<u8>> {
    win::dpapi(plain, true)
}

#[cfg(windows)]
fn sifre_coz(data: &[u8]) -> Option<Vec<u8>> {
    win::dpapi(data, false)
}

/// Bilgisayara ve kullanıcıya bağlı anahtar: dosya başka bilgisayara kopyalanınca açılmaz.
#[cfg(not(windows))]
fn anahtar() -> [u8; 32] {
    let mid = std::fs::read_to_string("/etc/machine-id").or_else(|_| std::fs::read_to_string("/var/lib/dbus/machine-id")).unwrap_or_default();
    let mut m = b"kilitx yonetici sifresi v1\0".to_vec();
    m.extend_from_slice(mid.trim().as_bytes());
    m.push(0);
    m.extend_from_slice(linux::kullanici().as_bytes());
    kilitx_common::crypto::sha256(&m)
}

#[cfg(not(windows))]
fn sifrele(plain: &[u8]) -> Option<Vec<u8>> {
    let (nonce, data) = kilitx_common::bulut::seal(&anahtar(), "yonetici", plain);
    let mut out = nonce.to_vec();
    out.extend_from_slice(&data);
    Some(out)
}

#[cfg(not(windows))]
fn sifre_coz(data: &[u8]) -> Option<Vec<u8>> {
    if data.len() < 12 {
        return None;
    }
    kilitx_common::bulut::open(&anahtar(), &data[..12], "yonetici", &data[12..]).ok()
}

#[cfg(unix)]
mod linux {
    use std::io::Write;
    use std::path::Path;
    use std::process::{Command, Stdio};

    use kilitx_common::tr;

    use super::{Hata, Kimlik};

    pub fn root() -> bool {
        Command::new("id").arg("-u").output().is_ok_and(|o| String::from_utf8_lossy(&o.stdout).trim() == "0")
    }

    pub fn kullanici() -> String {
        std::env::var("USER")
            .ok()
            .filter(|u| !u.is_empty())
            .or_else(|| Command::new("id").arg("-un").output().ok().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()))
            .unwrap_or_default()
    }

    pub fn sudo_var() -> bool {
        ["/usr/bin/sudo", "/bin/sudo"].iter().any(|p| Path::new(p).is_file())
    }

    /// `sudo` çıktısından şifre hatası mı?
    pub fn kimlik_hatasi(stderr: &str) -> bool {
        let s = stderr.to_lowercase();
        s.contains("incorrect password") || s.contains("sorry, try again") || s.contains("password is required") || s.contains("no password was provided")
    }

    fn calis(k: &Kimlik, args: &[&std::ffi::OsStr]) -> Result<(i32, String), String> {
        let mut c = Command::new("sudo")
            .env("LC_ALL", "C")
            .args(["-S", "-k", "-p", ""])
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| tr!("sudo çalıştırılamadı: {hata}", hata = e))?;
        if let Some(mut i) = c.stdin.take() {
            let _ = i.write_all(format!("{}\n", k.sifre).as_bytes());
        }
        let o = c.wait_with_output().map_err(|e| e.to_string())?;
        Ok((o.status.code().unwrap_or(-1), String::from_utf8_lossy(&o.stderr).into_owned()))
    }

    pub fn dogrula(k: &Kimlik) -> Result<(), String> {
        let (code, err) = calis(k, &[std::ffi::OsStr::new("-v")])?;
        if code == 0 {
            Ok(())
        } else if err.contains("not in the sudoers") || err.contains("may not run sudo") {
            Err(tr!("{hesap} hesabı yönetici değil (sudo grubunda değil).", hesap = k.ad))
        } else {
            Err(tr!("Şifre yanlış.").into())
        }
    }

    pub fn sudo(k: &Kimlik, program: &Path, args: &[String]) -> Result<i32, Hata> {
        let mut all: Vec<&std::ffi::OsStr> = vec![std::ffi::OsStr::new("--"), program.as_os_str()];
        all.extend(args.iter().map(|a| std::ffi::OsStr::new(a.as_str())));
        let (code, err) = calis(k, &all).map_err(Hata::Diger)?;
        if code != 0 && kimlik_hatasi(&err) {
            return Err(Hata::Kimlik(tr!("Kayıtlı yönetici şifresi artık geçmiyor; yeniden girin.").into()));
        }
        if code != 0 && (err.contains("not in the sudoers") || err.contains("may not run sudo")) {
            return Err(Hata::Diger(tr!("{hesap} hesabı yönetici değil (sudo grubunda değil).", hesap = k.ad)));
        }
        Ok(code)
    }
}

#[cfg(windows)]
mod win {
    use std::os::windows::process::CommandExt;
    use std::path::{Path, PathBuf};
    use std::ptr::{null, null_mut};

    use kilitx_common::tr;
    use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, LocalFree, HANDLE};
    use windows_sys::Win32::Security::Cryptography::{CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB};
    use windows_sys::Win32::Security::{
        GetTokenInformation, LogonUserW, TokenElevation, TokenElevationType, LOGON32_LOGON_INTERACTIVE, LOGON32_PROVIDER_DEFAULT,
        TOKEN_ELEVATION, TOKEN_QUERY,
    };
    use windows_sys::Win32::System::Threading::{
        CreateProcessWithLogonW, GetCurrentProcess, GetExitCodeProcess, OpenProcessToken, WaitForSingleObject, CREATE_NO_WINDOW, INFINITE,
        LOGON_WITH_PROFILE, PROCESS_INFORMATION, STARTUPINFOW,
    };

    use super::{Hata, Kimlik};

    #[derive(Clone, Copy, PartialEq, Debug)]
    pub enum Seviye {
        /// Panel yönetici yetkisiyle çalışıyor
        Tam,
        /// Panelin hesabı yönetici; Windows onay penceresi yeter
        Sinirli,
        /// Standart hesap: yönetici hesabı gerekir
        Standart,
    }

    fn w(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    pub fn seviye() -> Seviye {
        unsafe {
            let mut tok: HANDLE = null_mut();
            if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut tok) == 0 {
                return Seviye::Sinirli;
            }
            let mut tur: i32 = 0;
            let mut len = 0u32;
            let ok = GetTokenInformation(tok, TokenElevationType, (&mut tur as *mut i32).cast(), 4, &mut len) != 0;
            let mut el = TOKEN_ELEVATION { TokenIsElevated: 0 };
            let ok2 = GetTokenInformation(tok, TokenElevation, (&mut el as *mut TOKEN_ELEVATION).cast(), size_of::<TOKEN_ELEVATION>() as u32, &mut len) != 0;
            CloseHandle(tok);
            // TokenElevationTypeFull = 2, Limited = 3, Default = 1
            match (ok, tur, ok2 && el.TokenIsElevated != 0) {
                (_, _, true) => Seviye::Tam,
                (true, 3, _) => Seviye::Sinirli,
                (true, _, _) => Seviye::Standart,
                _ => Seviye::Sinirli,
            }
        }
    }

    /// `ALAN\ad` -> (ad, alan); alan yoksa bu bilgisayar (".").
    fn bol(ad: &str) -> (String, String) {
        match ad.split_once('\\') {
            Some((d, u)) => (u.to_string(), d.to_string()),
            None => (ad.to_string(), ".".to_string()),
        }
    }

    pub fn dogrula(k: &Kimlik) -> Result<(), String> {
        let (u, d) = bol(&k.ad);
        let mut h: HANDLE = null_mut();
        let ok = unsafe { LogonUserW(w(&u).as_ptr(), w(&d).as_ptr(), w(&k.sifre).as_ptr(), LOGON32_LOGON_INTERACTIVE, LOGON32_PROVIDER_DEFAULT, &mut h) };
        if ok == 0 {
            let e = unsafe { GetLastError() };
            return Err(match e {
                1326 => tr!("Hesap adı ya da şifre yanlış.").into(),
                1327 | 1385 => tr!("Bu hesap bu bilgisayarda oturum açamıyor (hesap kısıtlaması).").into(),
                1331 => tr!("Hesap devre dışı.").into(),
                1909 => tr!("Hesap kilitlenmiş.").into(),
                _ => tr!("Hesap doğrulanamadı (Windows hata kodu {kod}).", kod = e),
            });
        }
        unsafe { CloseHandle(h) };
        Ok(())
    }

    pub fn dpapi(data: &[u8], sifrele: bool) -> Option<Vec<u8>> {
        unsafe {
            let inp = CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_ptr() as *mut u8 };
            let mut out = CRYPT_INTEGER_BLOB { cbData: 0, pbData: null_mut() };
            let ok = if sifrele {
                CryptProtectData(&inp, w("KilitX").as_ptr(), null(), null(), null(), CRYPTPROTECT_UI_FORBIDDEN, &mut out)
            } else {
                CryptUnprotectData(&inp, null_mut(), null(), null(), null(), CRYPTPROTECT_UI_FORBIDDEN, &mut out)
            };
            if ok == 0 || out.pbData.is_null() {
                return None;
            }
            let v = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
            LocalFree(out.pbData.cast());
            Some(v)
        }
    }

    fn ps_quote(s: &str) -> String {
        format!("'{}'", s.replace('\'', "''"))
    }

    /// `Start-Process -Verb RunAs` betiği: Windows onayıyla yükseltir, bitmesini bekler, çıkış kodunu döner.
    fn runas_betigi(program: &Path, args: &[String]) -> String {
        let list = if args.is_empty() {
            String::new()
        } else {
            // Start-Process bağımsız değişkenleri boşlukla birleştirir: boşluk içerenler tırnaklanır.
            let joined = args.iter().map(|a| if a.contains(' ') { format!("\"{a}\"") } else { a.clone() }).collect::<Vec<_>>().join(" ");
            format!(" -ArgumentList {}", ps_quote(&joined))
        };
        format!(
            "try {{ $p = Start-Process -FilePath {}{list} -Verb RunAs -Wait -PassThru; exit $p.ExitCode }} catch {{ exit 1223 }}",
            ps_quote(&program.to_string_lossy())
        )
    }

    fn encoded(script: &str) -> String {
        let bytes: Vec<u8> = script.encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
        kilitx_common::b64::encode(&bytes)
    }

    pub fn dogrudan(program: &Path, args: &[String]) -> Result<i32, String> {
        std::process::Command::new(program).args(args).status().map(|s| s.code().unwrap_or(-1)).map_err(|e| e.to_string())
    }

    pub fn runas(program: &Path, args: &[String]) -> Result<i32, String> {
        std::process::Command::new("powershell")
            .args(["-NoProfile", "-NonInteractive", "-EncodedCommand", &encoded(&runas_betigi(program, args))])
            .creation_flags(CREATE_NO_WINDOW)
            .status()
            .map(|s| s.code().unwrap_or(-1))
            .map_err(|e| tr!("PowerShell çalıştırılamadı: {hata}", hata = e))
    }

    /// Kullanıcı klasöründeki dosyayı yönetici hesabının da okuyabileceği ortak klasöre kopyalar.
    fn ortak_kopya(program: &Path) -> PathBuf {
        let profil = std::env::var_os("USERPROFILE").map(PathBuf::from);
        if !profil.is_some_and(|p| program.starts_with(p)) {
            return program.to_path_buf();
        }
        let base = std::env::var_os("ProgramData").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(r"C:\ProgramData"));
        let dir = base.join("KilitX").join("gecici");
        let Some(name) = program.file_name() else { return program.to_path_buf() };
        let hedef = dir.join(name);
        match std::fs::create_dir_all(&dir).and_then(|_| std::fs::copy(program, &hedef)) {
            Ok(_) => hedef,
            Err(_) => program.to_path_buf(),
        }
    }

    /// Komutu kayıtlı yönetici hesabıyla başlatır; Windows onayıyla yükseltilir.
    pub fn kimlikle(k: &Kimlik, program: &Path, args: &[String]) -> Result<i32, Hata> {
        let program = ortak_kopya(program);
        let (u, d) = bol(&k.ad);
        let mut cmd = w(&format!("powershell.exe -NoProfile -NonInteractive -WindowStyle Hidden -EncodedCommand {}", encoded(&runas_betigi(&program, args))));
        let sys = std::env::var("SystemRoot").map(|r| format!(r"{r}\System32")).unwrap_or_else(|_| r"C:\Windows\System32".into());
        let mut si: STARTUPINFOW = unsafe { std::mem::zeroed() };
        si.cb = size_of::<STARTUPINFOW>() as u32;
        let mut pi: PROCESS_INFORMATION = unsafe { std::mem::zeroed() };
        let ok = unsafe {
            CreateProcessWithLogonW(
                w(&u).as_ptr(),
                w(&d).as_ptr(),
                w(&k.sifre).as_ptr(),
                LOGON_WITH_PROFILE,
                null(),
                cmd.as_mut_ptr(),
                CREATE_NO_WINDOW,
                null(),
                w(&sys).as_ptr(),
                &si,
                &mut pi,
            )
        };
        if ok == 0 {
            let e = unsafe { GetLastError() };
            return Err(match e {
                1326 => Hata::Kimlik(tr!("Kayıtlı yönetici şifresi artık geçmiyor; yeniden girin.").into()),
                1331 | 1909 => Hata::Kimlik(tr!("Kayıtlı yönetici hesabı devre dışı ya da kilitli.").into()),
                _ => Hata::Diger(tr!("Yönetici hesabıyla başlatılamadı (Windows hata kodu {kod}).", kod = e)),
            });
        }
        unsafe {
            WaitForSingleObject(pi.hProcess, INFINITE);
            let mut code = 0u32;
            GetExitCodeProcess(pi.hProcess, &mut code);
            CloseHandle(pi.hThread);
            CloseHandle(pi.hProcess);
            Ok(code as i32)
        }
    }

    /// Kurulum bitince (panel kapanmış ve kurulum programı çalışmıyorken) paneli bu kullanıcıyla açar.
    /// Panel açık kalırsa (kurulum yapılmadıysa) 10 dakika sonra kendiliğinden biter.
    pub fn panel_bekcisi(kurulum: &Path) -> bool {
        let Ok(exe) = std::env::current_exe() else { return false };
        let dir = exe.parent().map(Path::to_path_buf).unwrap_or_default();
        let ad = kurulum.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let script = format!(
            "$t = Get-Date; $s = $false\n\
             while ($true) {{\n\
               Start-Sleep 2\n\
               $k = Get-Process -Name {ad} -ErrorAction SilentlyContinue\n\
               $p = Get-Process -Id {pid} -ErrorAction SilentlyContinue\n\
               if ($k) {{ $s = $true; continue }}\n\
               if (-not $p) {{ break }}\n\
               if (((Get-Date) - $t).TotalMinutes -gt 10) {{ exit }}\n\
             }}\n\
             if (-not $s) {{ Start-Sleep 3 }}\n\
             foreach ($n in 'kilitx-yonetim.exe','lab-yonetim.exe') {{ $f = Join-Path {dir} $n; if (Test-Path $f) {{ Start-Process $f; break }} }}\n",
            ad = ps_quote(&ad),
            pid = std::process::id(),
            dir = ps_quote(&dir.to_string_lossy()),
        );
        std::process::Command::new("powershell")
            .args(["-NoProfile", "-NonInteractive", "-WindowStyle", "Hidden", "-EncodedCommand", &encoded(&script)])
            .creation_flags(CREATE_NO_WINDOW | 0x0000_0008 /* DETACHED_PROCESS */)
            .spawn()
            .is_ok()
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn runas_script_quotes() {
            let s = runas_betigi(Path::new(r"C:\Program Files\K'X\kur.exe"), &["/SILENT".into(), r"C:\a b\c".into()]);
            assert!(s.contains(r"-FilePath 'C:\Program Files\K''X\kur.exe'"));
            assert!(s.contains(r#"-ArgumentList '/SILENT "C:\a b\c"'"#));
            assert_eq!(bol(r"OKUL\mudur"), ("mudur".into(), "OKUL".into()));
            assert_eq!(bol("Administrator"), ("Administrator".into(), ".".into()));
        }
    }
}

#[cfg(test)]
mod tests {
    #[cfg(unix)]
    #[test]
    fn sudo_password_errors() {
        assert!(super::linux::kimlik_hatasi("Sorry, try again.\nsudo: 1 incorrect password attempt"));
        assert!(!super::linux::kimlik_hatasi("E: Unable to locate package"));
    }

    #[test]
    fn password_not_in_debug() {
        let k = super::Kimlik { ad: "mudur".into(), sifre: "gizli".into() };
        assert!(!format!("{k:?}").contains("gizli"));
    }

    #[cfg(not(windows))]
    #[test]
    fn stored_password_round_trip() {
        let enc = super::sifrele(b"{\"ad\":\"a\"}").unwrap();
        assert_eq!(super::sifre_coz(&enc).unwrap(), b"{\"ad\":\"a\"}");
        assert!(super::sifre_coz(&enc[..5]).is_none());
    }
}
