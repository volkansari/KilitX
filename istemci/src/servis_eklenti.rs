//! KilitX servisinde eklenti kurma, ayarlama ve kaldırma (bkz. `kilitx_common::eklenti`).
//!
//! Servis yönetici yetkisiyle çalışır; yalnızca panelin imzaladığı komutu ve eklentinin kendi anahtarıyla
//! imzalanmış dosyaları kabul eder. Komutun doğrulanması `servis.rs`te, burada yalnızca uygulanması vardır.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use kilitx_common::eklenti::{self, Eklenti, Eslestirme, Islem, Kurulu, LISTE};
use kilitx_common::{release, tr, transfer, SERVER_FILE_PORT};

#[cfg(windows)]
fn gizli(c: &mut Command) -> &mut Command {
    use std::os::windows::process::CommandExt;
    c.creation_flags(0x0800_0000)
}
#[cfg(not(windows))]
fn gizli(c: &mut Command) -> &mut Command {
    c
}

/// Eklentinin kurulu programı (yoksa `None`).
pub fn program(e: &Eklenti) -> Option<PathBuf> {
    #[cfg(windows)]
    let p = PathBuf::from(std::env::var_os("ProgramFiles").unwrap_or_else(|| "C:\\Program Files".into())).join(e.win_klasor).join(e.win_exe);
    #[cfg(not(windows))]
    let p = PathBuf::from("/usr/bin").join(e.deb);
    p.is_file().then_some(p)
}

/// Komutu çalıştırır; başarısızsa son hata satırlarıyla döner.
fn calistir(c: &mut Command) -> Result<String, String> {
    let out = gizli(c).output().map_err(|e| tr!("Çalıştırılamadı: {hata}", hata = e))?;
    if out.status.success() {
        return Ok(String::from_utf8_lossy(&out.stdout).into_owned());
    }
    let metin = String::from_utf8_lossy(&out.stderr).into_owned() + &String::from_utf8_lossy(&out.stdout);
    let son: Vec<&str> = metin.lines().filter(|l| !l.trim().is_empty()).rev().take(4).collect();
    Err(son.into_iter().rev().collect::<Vec<_>>().join(" / "))
}

/// Bu bilgisayarda kurulu eklentiler; her biri kendi durumunu (`<program> durum`, JSON) bildirir.
pub fn kurulular() -> Vec<Kurulu> {
    eklenti::katalog()
        .iter()
        .filter_map(|e| {
            let p = program(e)?;
            let mut k = Kurulu { id: e.id.into(), ..Default::default() };
            if let Ok(cikti) = calistir(Command::new(&p).arg("durum")) {
                if let Ok(v) = serde_json::from_str::<serde_json::Value>(cikti.trim()) {
                    k.surum = v["surum"].as_str().unwrap_or("").to_string();
                    k.eslesmis = v["eslesmis"].as_bool().unwrap_or(false);
                    k.tam_ekran = v["tam_ekran"].as_bool().unwrap_or(false);
                    k.grup = v["grup"].as_str().unwrap_or("").to_string();
                }
            }
            Some(k)
        })
        .collect()
}

/// Panelin imzası doğrulanmış komutu uygular. Dönen: panelde gösterilecek sonuç.
pub fn uygula(
    e: &Eklenti,
    islem: &Islem,
    sunucu: &str,
    gizli_anahtar: &str,
    dizin: &Path,
    ilerleme: &mut dyn FnMut(String),
) -> Result<String, String> {
    match islem {
        Islem::Kur { surum, eslestirme } => {
            let platform = release::platform();
            let dosya = e.dosya(&platform).ok_or_else(|| tr!("{eklenti} {platform} için yok.", eklenti = e.ad, platform = release::platform_label(&platform)))?;
            let _ = fs::remove_dir_all(dizin);
            fs::create_dir_all(dizin).map_err(|er| er.to_string())?;
            let imza = format!("{LISTE}.sig");
            for ad in [LISTE, imza.as_str(), dosya.as_str()] {
                ilerleme(tr!("İndiriliyor: {dosya}", dosya = ad));
                transfer::fetch_file(sunucu, SERVER_FILE_PORT, gizli_anahtar, eklenti::EKLENTI_FETCH_FOLDER, &e.dagitim_adi(surum, ad), &dizin.join(ad))
                    .map_err(|er| tr!("{dosya} indirilemedi: {hata}", dosya = ad, hata = er))?;
            }
            let liste = fs::read(dizin.join(LISTE)).map_err(|er| er.to_string())?;
            let sig = fs::read(dizin.join(&imza)).map_err(|er| er.to_string())?;
            let yol = dizin.join(&dosya);
            let ozet = fs::read(&yol).map(|b| kilitx_common::crypto::sha256_hex(&b)).map_err(|er| er.to_string())?;
            e.dogrula(&liste, &sig, &dosya, &ozet)?;
            ilerleme(tr!("İmza doğrulandı, {eklenti} {surum} kuruluyor…", eklenti = e.ad, surum = surum));
            let exe = kur(e, &yol)?;
            if let Some(es) = eslestirme {
                eslestir(e, &exe, es)?;
            }
            #[cfg(windows)]
            calistir(Command::new(&exe).arg("kur")).map_err(|er| tr!("Görevler kaydedilemedi: {hata}", hata = er))?;
            let _ = fs::remove_dir_all(dizin);
            Ok(tr!("{eklenti} {surum} kuruldu.", eklenti = e.ad, surum = surum))
        }
        Islem::Ayarla(es) => {
            let exe = program(e).ok_or_else(|| tr!("{eklenti} bu bilgisayarda kurulu değil.", eklenti = e.ad))?;
            eslestir(e, &exe, es)?;
            Ok(tr!("{eklenti} ayarları değişti.", eklenti = e.ad))
        }
        Islem::Kaldir => {
            kaldir(e)?;
            Ok(tr!("{eklenti} kaldırıldı.", eklenti = e.ad))
        }
    }
}

/// Eşleştirir ya da (kod boşsa) yalnızca ad, grup ve tam ekranı değiştirir. Çalışan eklenti ajanı
/// ayar dosyasındaki değişikliği birkaç saniye içinde uygular.
fn eslestir(e: &Eklenti, exe: &Path, es: &Eslestirme) -> Result<(), String> {
    if !e.eslestirme {
        return Ok(());
    }
    let mut c = Command::new(exe);
    if es.kod.trim().is_empty() {
        c.arg("ayarla");
    } else {
        c.args(["eslestir", es.kod.trim()]);
    }
    if !es.ad.trim().is_empty() {
        c.args(["--ad", es.ad.trim()]);
    }
    c.args(["--grup", es.grup.trim(), "--tarayici", if es.tam_ekran { "evet" } else { "hayir" }]);
    calistir(&mut c).map(|_| ()).map_err(|er| tr!("Eşleştirilemedi: {hata}", hata = er))
}

#[cfg(not(windows))]
fn kur(e: &Eklenti, dosya: &Path) -> Result<PathBuf, String> {
    calistir(
        Command::new("apt-get")
            .args(["install", "-y", "-o", "Dpkg::Options::=--force-confdef", "-o", "Dpkg::Options::=--force-confold"])
            .arg(dosya)
            .env("DEBIAN_FRONTEND", "noninteractive"),
    )
    .map_err(|er| tr!("Kurulum başarısız: {hata}", hata = er))?;
    program(e).ok_or_else(|| tr!("Kurulumdan sonra {eklenti} bulunamadı.", eklenti = e.ad))
}

#[cfg(not(windows))]
fn kaldir(e: &Eklenti) -> Result<(), String> {
    calistir(Command::new("apt-get").args(["purge", "-y", e.deb]).env("DEBIAN_FRONTEND", "noninteractive"))
        .or_else(|_| calistir(Command::new("dpkg").args(["--purge", e.deb])))
        .map(|_| ())
        .map_err(|er| tr!("Kaldırılamadı: {hata}", hata = er))
}

#[cfg(windows)]
fn klasor(e: &Eklenti) -> PathBuf {
    PathBuf::from(std::env::var_os("ProgramFiles").unwrap_or_else(|| "C:\\Program Files".into())).join(e.win_klasor)
}

#[cfg(windows)]
fn durdur(e: &Eklenti) {
    let _ = calistir(Command::new("taskkill").args(["/F", "/IM", e.win_exe]));
}

#[cfg(windows)]
fn kur(e: &Eklenti, dosya: &Path) -> Result<PathBuf, String> {
    let k = klasor(e);
    fs::create_dir_all(&k).map_err(|er| format!("{}: {er}", k.display()))?;
    let hedef = k.join(e.win_exe);
    durdur(e);
    // Kapanan süreç dosyayı birkaç saniye daha tutabilir.
    let mut son = String::new();
    for _ in 0..10 {
        match fs::copy(dosya, &hedef) {
            Ok(_) => return Ok(hedef),
            Err(er) => son = er.to_string(),
        }
        std::thread::sleep(std::time::Duration::from_secs(1));
    }
    Err(tr!("{dosya} yazılamadı: {hata}", dosya = hedef.display().to_string(), hata = son))
}

#[cfg(windows)]
fn kaldir(e: &Eklenti) -> Result<(), String> {
    if let Some(p) = program(e) {
        let _ = calistir(Command::new(&p).arg("kaldir"));
    }
    durdur(e);
    let k = klasor(e);
    let mut son = Ok(());
    for _ in 0..10 {
        son = fs::remove_dir_all(&k);
        if son.is_ok() || !k.exists() {
            return Ok(());
        }
        std::thread::sleep(std::time::Duration::from_secs(1));
    }
    son.map_err(|er| tr!("Kaldırılamadı: {hata}", hata = er))
}
