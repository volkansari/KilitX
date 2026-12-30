//! AKAC (SekizDeSekiz, USB HID 2268:07D2) ile anfiyi açar / kapatır.
//!
//! Kullanım: `akac ac` | `akac kapat`
//! Çıkış kodu: 0 cihaz onayladı, 1 cihaz yok ya da açılamadı, 2 gönderildi ama onay gelmedi, 3 yazılamadı, 64 kullanım
//!
//! Cihaz 8 baytlık komutu (rapor no 0) alır ve aynı baytları geri göndererek onaylar.

/// Komutun baytları.
fn komut(islem: &str) -> Option<[u8; 8]> {
    match islem {
        "ac" => Some([0x01, 0x01, 0, 0, 0, 0, 0x01, 0]),
        "kapat" => Some([0, 0, 0, 0, 0, 0, 0, 0x01]),
        _ => None,
    }
}

/// USB'ye yazılan rapor: rapor no (0) + komut.
fn rapor(veri: [u8; 8]) -> [u8; 9] {
    let mut r = [0u8; 9];
    r[1..].copy_from_slice(&veri);
    r
}

fn main() {
    let islem = std::env::args().nth(1).unwrap_or_default();
    let Some(veri) = komut(&islem) else {
        eprintln!("Kullanım: akac ac | akac kapat");
        std::process::exit(64);
    };
    let (kod, mesaj) = gonder(&rapor(veri));
    println!("AKAC {islem}: {mesaj}");
    std::process::exit(kod);
}

#[cfg(not(windows))]
fn gonder(_rapor: &[u8; 9]) -> (i32, String) {
    (1, "yalnızca Windows'ta desteklenir".into())
}

#[cfg(windows)]
fn gonder(rapor: &[u8; 9]) -> (i32, String) {
    win::gonder(rapor)
}

#[cfg(windows)]
mod win {
    use std::mem::{size_of, zeroed};
    use std::ptr::{null, null_mut};
    use std::time::{Duration, Instant};

    use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{
        SetupDiDestroyDeviceInfoList, SetupDiEnumDeviceInterfaces, SetupDiGetClassDevsW, SetupDiGetDeviceInterfaceDetailW, DIGCF_DEVICEINTERFACE,
        DIGCF_PRESENT, SP_DEVICE_INTERFACE_DATA, SP_DEVICE_INTERFACE_DETAIL_DATA_W,
    };
    use windows_sys::Win32::Devices::HumanInterfaceDevice::HidD_GetHidGuid;
    use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, ERROR_IO_PENDING, HANDLE, INVALID_HANDLE_VALUE, WAIT_OBJECT_0};
    use windows_sys::Win32::Storage::FileSystem::{CreateFileW, ReadFile, WriteFile, FILE_FLAG_OVERLAPPED, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING};
    use windows_sys::Win32::System::Threading::{CreateEventW, WaitForSingleObject};
    use windows_sys::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};

    const CIHAZ: &str = "vid_2268&pid_07d2";
    const YAZMA_SURESI: Duration = Duration::from_secs(2);
    const ONAY_SURESI: Duration = Duration::from_millis(1500);
    /// Bağlantı komuttan sonra bu kadar açık tutulur (cihazın kendi programı da böyle yapar); anfinin ısınma süresidir.
    const ACIK_TUT: Duration = Duration::from_secs(2);
    const OKU_YAZ: u32 = 0xC000_0000; // GENERIC_READ | GENERIC_WRITE

    /// Takılı AKAC'ın aygıt yolu (sonunda 0 olan UTF-16).
    fn bul() -> Option<Vec<u16>> {
        unsafe {
            let mut guid = zeroed();
            HidD_GetHidGuid(&mut guid);
            let liste = SetupDiGetClassDevsW(&guid, null(), null_mut(), DIGCF_PRESENT | DIGCF_DEVICEINTERFACE);
            if liste == -1 {
                return None;
            }
            let mut bulunan = None;
            for i in 0.. {
                let mut arayuz: SP_DEVICE_INTERFACE_DATA = zeroed();
                arayuz.cbSize = size_of::<SP_DEVICE_INTERFACE_DATA>() as u32;
                if SetupDiEnumDeviceInterfaces(liste, null(), &guid, i, &mut arayuz) == 0 {
                    break;
                }
                let mut boyut = 0u32;
                SetupDiGetDeviceInterfaceDetailW(liste, &arayuz, null_mut(), 0, &mut boyut, null_mut());
                if boyut <= 4 {
                    continue;
                }
                // u32 dizisi: yapının hizası sağlansın.
                let mut tampon = vec![0u32; (boyut as usize).div_ceil(4) + 1];
                tampon[0] = size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() as u32;
                let detay = tampon.as_mut_ptr().cast::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>();
                if SetupDiGetDeviceInterfaceDetailW(liste, &arayuz, detay, boyut, null_mut(), null_mut()) == 0 {
                    continue;
                }
                let yol: Vec<u16> = tampon[1..].iter().flat_map(|d| [*d as u16, (*d >> 16) as u16]).take_while(|c| *c != 0).chain(Some(0)).collect();
                if String::from_utf16_lossy(&yol).to_lowercase().contains(CIHAZ) {
                    bulunan = Some(yol);
                    break;
                }
            }
            SetupDiDestroyDeviceInfoList(liste);
            bulunan
        }
    }

    struct Tutamac(HANDLE);
    impl Drop for Tutamac {
        fn drop(&mut self) {
            unsafe { CloseHandle(self.0) };
        }
    }

    /// Okuma ya da yazmayı başlatır ve en fazla `sure` bekler. Dönen: aktarılan bayt; `None`: süre doldu.
    fn bekle(h: HANDLE, sure: Duration, basla: impl FnOnce(*mut OVERLAPPED) -> i32) -> Result<Option<u32>, u32> {
        unsafe {
            let olay = Tutamac(CreateEventW(null(), 1, 0, null()));
            if olay.0.is_null() {
                return Err(GetLastError());
            }
            let mut o: OVERLAPPED = zeroed();
            o.hEvent = olay.0;
            if basla(&mut o) == 0 {
                let hata = GetLastError();
                if hata != ERROR_IO_PENDING {
                    return Err(hata);
                }
            }
            let bitti = WaitForSingleObject(olay.0, sure.as_millis() as u32) == WAIT_OBJECT_0;
            if !bitti {
                CancelIoEx(h, &o);
            }
            // İptal edilse de sistem tamponla işini bitirene kadar beklenir (`o` ve tampon bu işlevde yaşar).
            let mut n = 0;
            if GetOverlappedResult(h, &o, &mut n, 1) != 0 {
                Ok(Some(n))
            } else if bitti {
                Err(GetLastError())
            } else {
                Ok(None)
            }
        }
    }

    pub fn gonder(rapor: &[u8; 9]) -> (i32, String) {
        let Some(yol) = bul() else { return (1, "cihaz takılı değil".into()) };
        let h = unsafe { CreateFileW(yol.as_ptr(), OKU_YAZ, FILE_SHARE_READ | FILE_SHARE_WRITE, null(), OPEN_EXISTING, FILE_FLAG_OVERLAPPED, null_mut()) };
        if h == INVALID_HANDLE_VALUE {
            return (1, format!("cihaz açılamadı (Windows hatası {})", unsafe { GetLastError() }));
        }
        let h = Tutamac(h);
        match bekle(h.0, YAZMA_SURESI, |o| unsafe { WriteFile(h.0, rapor.as_ptr(), 9, null_mut(), o) }) {
            Ok(Some(_)) => {}
            Ok(None) => return (3, "cihaz yanıt vermiyor".into()),
            Err(e) => return (3, format!("yazılamadı (Windows hatası {e})")),
        }
        let bas = Instant::now();
        while let Some(kalan) = ONAY_SURESI.checked_sub(bas.elapsed()) {
            let mut gelen = [0u8; 9];
            let tampon = gelen.as_mut_ptr();
            match bekle(h.0, kalan, |o| unsafe { ReadFile(h.0, tampon, 9, null_mut(), o) }) {
                Ok(Some(9)) if gelen == *rapor => {
                    std::thread::sleep(ACIK_TUT);
                    return (0, "cihaz onayladı".into());
                }
                Ok(Some(_)) => {}
                _ => break,
            }
        }
        std::thread::sleep(ACIK_TUT);
        (2, "komut gönderildi ama cihazdan onay gelmedi".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Baytlar gerçek cihazda denenmiştir; değişmemeli.
    #[test]
    fn known_commands() {
        assert_eq!(rapor(komut("ac").unwrap()), [0, 1, 1, 0, 0, 0, 0, 1, 0]);
        assert_eq!(rapor(komut("kapat").unwrap()), [0, 0, 0, 0, 0, 0, 0, 0, 1]);
        assert_eq!(komut("AC"), None);
        assert_eq!(komut(""), None);
    }
}
