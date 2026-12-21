//! Uzak terminal: yönetim paneli öğrenci / kiosk bilgisayarında komut çalıştırır ve çıktısını canlı görür.
//!
//! - Komutu bilgisayardaki KilitX servisi yönetici yetkisiyle çalıştırır (Windows: SYSTEM hesabında
//!   PowerShell; Linux: root olarak `sh`). Girdi beklenmez (stdin kapalı); komut [`EN_FAZLA_SURE`] saniyede
//!   bitmezse durdurulur, çıktı [`EN_FAZLA_CIKTI`] baytta kesilir.
//! - Her komut panel anahtarıyla, hedef bilgisayarın servis kimliğine ve zamana bağlı imzalanır ve tek
//!   kullanımlıktır (`no`): öğrenci komut uyduramaz, yakaladığı bir komutu yeniden çalıştıramaz.
//! - Çalışma klasörü komuttan komuta korunur: servis her komutun sonundaki klasörü bildirir, panel sonraki
//!   komutu o klasörde çalıştırır (`cd` işe yarar).

use serde::{Deserialize, Serialize};

/// Panelin imzaladığı terminal komutu.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct TerminalKomut {
    /// Tek kullanımlık kimlik (panel üretir)
    pub no: String,
    /// Çalıştırılacak komut satırı
    pub satir: String,
    /// Çalışma klasörü (boş: varsayılan)
    pub klasor: String,
    pub unix: i64,
}

/// Bilgisayarın terminali: kabuk ve varsayılan klasör (panelde istem satırında görünür).
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct Bilgi {
    /// Ör. "PowerShell (SYSTEM)", "sh (root)"
    pub kabuk: String,
    pub klasor: String,
}

/// Bu bilgisayarın terminal bilgisi (servis bildirir).
pub fn bilgi() -> Bilgi {
    if cfg!(windows) {
        Bilgi { kabuk: "PowerShell (SYSTEM)".into(), klasor: std::env::var("SystemDrive").map(|d| format!("{d}\\")).unwrap_or_else(|_| "C:\\".into()) }
    } else {
        Bilgi { kabuk: "sh (root)".into(), klasor: "/root".into() }
    }
}

/// Komutun geçerli olduğu süre (saniye, saat farkı dahil).
pub const KOMUT_SURESI: i64 = 120;
/// Komut en fazla bu kadar çalışır (saniye).
pub const EN_FAZLA_SURE: u64 = 300;
/// Bir komutun çıktısı en fazla bu kadar bayt panele gönderilir.
pub const EN_FAZLA_CIKTI: usize = 512 * 1024;
/// Komut satırı en fazla bu kadar karakter olabilir.
pub const EN_UZUN_SATIR: usize = 8000;

const KOMUT_BAGLAMI: &[u8] = b"kilitx uzak terminal v1";

/// Panelin imzasının kapsadığı metin: hedef bilgisayarın servis kimliği ve komutun tamamı.
pub fn komut_mesaji(service_pub: &[u8], k: &TerminalKomut) -> Vec<u8> {
    let mut m = KOMUT_BAGLAMI.to_vec();
    m.extend_from_slice(&(service_pub.len() as u32).to_be_bytes());
    m.extend_from_slice(service_pub);
    m.extend_from_slice(&serde_json::to_vec(k).expect("json"));
    m
}

/// Servis tarafı: komut sabitlenmiş panelden mi, bu bilgisayar için mi, süresi geçmemiş ve düzgün mü?
/// (Tek kullanımlık olduğunu servis ayrıca denetler.)
pub fn komut_dogrula(panel_pub: Option<&[u8]>, service_pub: &[u8], k: &TerminalKomut, now: i64, sig: &[u8]) -> Result<(), String> {
    let pin = panel_pub.ok_or(crate::tr!("Bu bilgisayar henüz bir yönetim paneline bağlanmamış (panel anahtarı yok)."))?;
    if (now - k.unix).abs() > KOMUT_SURESI {
        return Err(crate::tr!("Terminal komutunun süresi geçmiş (bilgisayarların saatini kontrol edin).").into());
    }
    if !crate::sign::verify_panel(pin, &komut_mesaji(service_pub, k), sig) {
        return Err(crate::tr!("Terminal komutu bu bilgisayarın yönetim panelince imzalanmamış; reddedildi.").into());
    }
    if k.no.is_empty() || k.no.len() > 64 || k.satir.trim().is_empty() || k.satir.chars().count() > EN_UZUN_SATIR || k.klasor.len() > 1024 {
        return Err(crate::tr!("Geçersiz terminal komutu").into());
    }
    if k.klasor.contains(['\n', '\r', '\0']) {
        return Err(crate::tr!("Geçersiz çalışma klasörü").into());
    }
    Ok(())
}

/// Komutun sonundaki çalışma klasörünü bildiren satırın başı (servis çıktıdan ayıklar).
pub const KLASOR_ISARETI: &str = "__KILITX_KLASOR__";

/// Servisin çalıştıracağı kabuk betiği: klasöre geçer, komutu çalıştırır, sonda klasörü ve çıkış kodunu bildirir.
pub fn sh_betigi(k: &TerminalKomut) -> String {
    let cd = if k.klasor.is_empty() { String::new() } else { format!("cd '{}' 2>/dev/null || cd /\n", k.klasor.replace('\'', "'\\''")) };
    format!("{cd}{{\n{}\n}}\n__kilitx_kod=$?\nprintf '\\n{KLASOR_ISARETI}%s\\n' \"$PWD\"\nexit $__kilitx_kod\n", k.satir)
}

/// Windows PowerShell betiği (aynı işi yapar). Çıktı UTF-8 verilir.
pub fn ps_betigi(k: &TerminalKomut) -> String {
    let cd = if k.klasor.is_empty() { String::new() } else { format!("Set-Location -LiteralPath '{}' -ErrorAction SilentlyContinue\n", k.klasor.replace('\'', "''")) };
    format!(
        "[Console]::OutputEncoding = [Text.Encoding]::UTF8\n$OutputEncoding = [Text.Encoding]::UTF8\n$ProgressPreference = 'SilentlyContinue'\n{cd}\
         $global:LASTEXITCODE = 0\ntry {{\n{}\n}} catch {{ Write-Error $_ }}\n$__k = if ($?) {{ $global:LASTEXITCODE }} else {{ if ($global:LASTEXITCODE) {{ $global:LASTEXITCODE }} else {{ 1 }} }}\n\
         Write-Output (\"`n{KLASOR_ISARETI}\" + (Get-Location).Path)\nexit $__k\n",
        k.satir
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sign::Identity;

    #[test]
    fn command_bound_to_panel_pc_and_time() {
        let panel = Identity::from_pkcs8(&Identity::generate_pkcs8().unwrap()).unwrap();
        let (pc, other) = ([1u8; 32], [2u8; 32]);
        let now = 1_800_000_000;
        let k = TerminalKomut { no: "1".into(), satir: "ls".into(), klasor: "/tmp".into(), unix: now };
        let sig = panel.sign(&komut_mesaji(&pc, &k));
        let pin = panel.public();
        assert!(komut_dogrula(Some(&pin), &pc, &k, now + 10, &sig).is_ok());
        assert!(komut_dogrula(None, &pc, &k, now, &sig).is_err());
        assert!(komut_dogrula(Some(&pin), &other, &k, now, &sig).is_err());
        assert!(komut_dogrula(Some(&pin), &pc, &k, now + KOMUT_SURESI + 1, &sig).is_err());
        // İmzalandıktan sonra komut değiştirilemez.
        let rm = TerminalKomut { satir: "rm -rf /".into(), ..k.clone() };
        assert!(komut_dogrula(Some(&pin), &pc, &rm, now, &sig).is_err());
        let bos = TerminalKomut { satir: "  ".into(), ..k.clone() };
        assert!(komut_dogrula(Some(&pin), &pc, &bos, now, &panel.sign(&komut_mesaji(&pc, &bos))).is_err());
    }

    #[test]
    fn scripts_quote_folder_and_report_it() {
        let k = TerminalKomut { no: "1".into(), satir: "echo hi".into(), klasor: "/home/o'k".into(), unix: 0 };
        let s = sh_betigi(&k);
        assert!(s.starts_with("cd '/home/o'\\''k'"));
        assert!(s.contains("echo hi") && s.contains(KLASOR_ISARETI) && s.ends_with("exit $__kilitx_kod\n"));
        let p = ps_betigi(&TerminalKomut { klasor: r"C:\O'K".into(), ..k });
        assert!(p.contains(r"Set-Location -LiteralPath 'C:\O''K'"));
        assert!(p.contains(KLASOR_ISARETI));
    }
}
