//! Windows otomatik giriş: öğrenci bilgisayarı açılınca Windows şifre sormadan oturum açar
//! (ekranı KilitX korur). Kurulum programı yönetici yetkisiyle çağırır:
//!
//!   kilitx-servis.exe otomatik-giris-kur <kullanıcı>   şifre KILITX_OTOMATIK_GIRIS_SIFRE ortam değişkeninden
//!   kilitx-servis.exe kurulum-sor [ad] [hesap]         bilgisayarın adını, otomatik açılacak hesabı ve
//!                                                      şifresini konsolda sorar (sessiz kurulum)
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

/// Sessiz kurulum çağırır: verilmeyen bilgiler bir konsol penceresinde sorulur. `ad`: bilgisayarın adı,
/// `hesap`: listeden otomatik açılacak hesap ve şifresi. Hesap seçilmezse çıkış kodu 1.
pub fn ask(what: &[String]) {
    #[cfg(windows)]
    {
        let has = |w: &str| what.iter().any(|a| a == w);
        if !win::ask(has("ad"), has("hesap")) {
            std::process::exit(1);
        }
    }
    #[cfg(not(windows))]
    let _ = what;
    #[cfg(not(windows))]
    println!("{}", tr!("Linux'ta otomatik giriş kurulumla ayarlanır: sudo sh KilitX-Setup-*.run --otomatik-giris"));
}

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
    fn accounts() -> Vec<String> {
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

    pub fn ask(name: bool, account: bool) -> bool {
        use kilitx_common::tr;
        use windows_sys::Win32::System::Console::{AllocConsole, SetConsoleTitleW};
        use windows_sys::Win32::System::RemoteDesktop::ProcessIdToSessionId;
        // Oturum 0 (uzaktan dağıtım, SYSTEM): pencereyi kimse göremez, kurulum beklemede kalırdı.
        let mut session = 0u32;
        if unsafe { ProcessIdToSessionId(std::process::id(), &mut session) } == 0 || session == 0 {
            return false;
        }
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
