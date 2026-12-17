//! Aynı bilgisayarda birden çok kullanıcı oturumu ("Kullanıcı değiştir"): istemci her oturumda başlar, ancak
//! yerel portları tek bir ajan kullanabilir. O an ekranda olan oturumun ajanı çalışır; arka planda kalan
//! oturumunki yerini ona bırakır ve kendi oturumu yeniden öne gelene kadar bekler (bkz. `agent::acquire`).

/// Bu oturumu diğerlerinden ayıran ad.
pub fn key() -> String {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::RemoteDesktop::ProcessIdToSessionId;
        let mut id = 0u32;
        unsafe { ProcessIdToSessionId(std::process::id(), &mut id) };
        format!("oturum-{id}")
    }
    #[cfg(not(windows))]
    {
        format!("kullanici-{}", uid().unwrap_or_default())
    }
}

/// Bu oturum şu an ekranda mı? Anlaşılamazsa evet sayılır.
pub fn active() -> bool {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::RemoteDesktop::{WTSActive, WTSConnectState, WTSFreeMemory, WTSQuerySessionInformationW};
        const CURRENT_SESSION: u32 = u32::MAX;
        let mut buf: *mut u16 = std::ptr::null_mut();
        let mut len = 0u32;
        unsafe {
            if WTSQuerySessionInformationW(std::ptr::null_mut(), CURRENT_SESSION, WTSConnectState, &mut buf, &mut len) == 0 || buf.is_null() {
                return true;
            }
            let state = if len >= 4 { buf.cast::<i32>().read_unaligned() } else { WTSActive };
            WTSFreeMemory(buf.cast());
            state == WTSActive
        }
    }
    #[cfg(not(windows))]
    {
        // systemd-logind'in kullanıcı kaydı; "active": kullanıcının öndeki bir oturumu var.
        uid()
            .and_then(|uid| std::fs::read_to_string(format!("/run/systemd/users/{uid}")).ok())
            .and_then(|text| user_active(&text))
            .unwrap_or(true)
    }
}

#[cfg(unix)]
pub fn uid() -> Option<u32> {
    use std::os::unix::fs::MetadataExt;
    std::fs::metadata("/proc/self").ok().map(|m| m.uid())
}

#[cfg(any(not(windows), test))]
fn user_active(text: &str) -> Option<bool> {
    text.lines().find_map(|l| l.strip_prefix("STATE=")).map(|s| s.trim() == "active")
}

#[cfg(test)]
mod tests {
    #[test]
    fn logind_state() {
        assert_eq!(super::user_active("NAME=ogrenci\nSTATE=active\n"), Some(true));
        assert_eq!(super::user_active("NAME=ogrenci\nSTATE=online\nSTOPPING=no\n"), Some(false));
        assert_eq!(super::user_active("NAME=ogrenci\n"), None);
    }

    #[test]
    fn session_key_is_stable() {
        assert_eq!(super::key(), super::key());
        // Ekrandaki oturumda da oturumsuz ortamda (CI) da hatasız yanıt verir.
        let _ = super::active();
    }
}
