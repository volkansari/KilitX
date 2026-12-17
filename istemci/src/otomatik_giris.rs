//! Windows otomatik giriş: öğrenci bilgisayarı açılınca Windows şifre sormadan oturum açar
//! (ekranı KilitX korur). Kurulum programı yönetici yetkisiyle çağırır:
//!
//!   kilitx-servis.exe otomatik-giris-kur <kullanıcı>   şifre KILITX_OTOMATIK_GIRIS_SIFRE ortam değişkeninden
//!   kilitx-servis.exe otomatik-giris-kaldir
//!
//! Şifre, kayıt defterine düz metin yazılmaz; Windows'un LSA gizli deposunda ("DefaultPassword")
//! saklanır (Sysinternals Autologon ile aynı yöntem). Şifre önce doğrulanır: yanlışsa otomatik
//! giriş açılmaz, çünkü Windows açılışta hata verip giriş ekranında kalırdı.
//! Linux'ta otomatik giriş kurulum betiğinde (kurulum.sh) ayarlanır.

/// Kurulumun şifreyi verdiği ortam değişkeni (komut satırında görünmesin diye).
pub const PASSWORD_ENV: &str = "KILITX_OTOMATIK_GIRIS_SIFRE";

use kilitx_common::tr;

pub fn install(args: &[String]) {
    let Some(user) = args.first().map(|s| s.trim().to_string()).filter(|s| !s.is_empty()) else {
        eprintln!("{}", tr!("Kullanım: lab-istemci otomatik-giris-kur <kullanıcı>  (şifre: {degisken})", degisken = PASSWORD_ENV));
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
mod tests {
    use super::split_user;

    #[test]
    fn splits_domain() {
        assert_eq!(split_user(r"OKUL\ogrenci"), ("ogrenci".into(), "OKUL".into()));
        assert_eq!(split_user("ogrenci"), ("ogrenci".into(), String::new()));
    }
}
