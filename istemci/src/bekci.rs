//! Bekçi: öğrenci istemciyi kapatamasın.
//!
//! - Servis (SYSTEM) kapatılan istemciyi oturumda yeniden başlatır (`servis.rs`, `win::guard`).
//! - İstemci ve kilit ekranı kendini korur: standart kullanıcı Görev Yöneticisi'nden sonlandıramaz.
//! - Servisin kendisi kapanırsa zamanlanmış görev onu bir dakika içinde yeniden başlatır.
//!
//! Bilgisayarın yöneticisi programı her zaman kaldırabilir.

use std::ffi::OsString;

/// Komut satırı arka plan ajanının mı? (Kilit ekranı, bildirim, pencere gibi alt programlar bir alt komutla açılır.)
/// Komut satırı okunamıyorsa ajan sayılır: boşuna yeniden başlatılmasın.
pub fn ajan_mi(cmd: &[OsString]) -> bool {
    cmd.get(1).is_none_or(|a| a.is_empty() || a.to_string_lossy().starts_with("--"))
}

/// Bu süreci oturumdaki standart kullanıcının sonlandırmasına kapatır. SYSTEM ve yöneticiler (kurulum,
/// kaldırma, güncelleme) etkilenmez. Diğer programlar yalnızca sürecin adını ve bitişini görebilir.
pub fn kendini_koru() -> bool {
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Authorization::{ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1};
    use windows_sys::Win32::Security::{SetKernelObjectSecurity, DACL_SECURITY_INFORMATION};
    use windows_sys::Win32::System::Threading::GetCurrentProcess;

    // 0x1fffff: tüm haklar; 0x101000: SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION.
    // OW (sahip hakları): süreci başlatan kullanıcı izinleri geri değiştiremesin.
    let sddl: Vec<u16> = "D:P(A;;0x1fffff;;;SY)(A;;0x1fffff;;;BA)(A;;0x101000;;;OW)(A;;0x101000;;;WD)\0".encode_utf16().collect();
    unsafe {
        let mut sd = std::ptr::null_mut();
        if ConvertStringSecurityDescriptorToSecurityDescriptorW(sddl.as_ptr(), SDDL_REVISION_1, &mut sd, std::ptr::null_mut()) == 0 {
            return false;
        }
        let ok = SetKernelObjectSecurity(GetCurrentProcess(), DACL_SECURITY_INFORMATION, sd) != 0;
        LocalFree(sd);
        ok
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cmd(args: &[&str]) -> Vec<OsString> {
        args.iter().map(OsString::from).collect()
    }

    #[test]
    fn agent_command_line() {
        assert!(ajan_mi(&cmd(&["kilitx-istemci.exe"])));
        assert!(ajan_mi(&cmd(&["kilitx-istemci.exe", "--sunucu", "10.0.0.2"])));
        assert!(ajan_mi(&[]));
        assert!(!ajan_mi(&cmd(&["kilitx-istemci.exe", "lock-ui"])));
        assert!(!ajan_mi(&cmd(&["kilitx-istemci.exe", "pencere"])));
    }

    #[test]
    fn protects_itself() {
        assert!(kendini_koru());
    }
}
