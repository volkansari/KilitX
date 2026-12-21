//! Eklenti dosyalarının hazırlanması (bkz. `kilitx_common::eklenti`).
//!
//! Panel eklentinin sürümünü kendi GitHub deposundan indirir, eklentinin anahtarıyla doğrular ve
//! `eklenti-dagitim` klasöründe tutar. Öğrenci bilgisayarlarındaki KilitX servisi dosyaları buradan
//! (dosya portu, [`kilitx_common::eklenti::EKLENTI_FETCH_FOLDER`]) çeker ve imzayı yeniden doğrular.

use std::fs::{self, File};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::process::Command;

use kilitx_common::eklenti::{surum_temizle, Eklenti, LISTE};
use kilitx_common::release::sum_for;
use kilitx_common::tr;

use crate::update::{agent, download_small, fetch_release, sha256_file, GhRelease};

pub fn dagitim_dizini() -> PathBuf {
    kilitx_common::util::data_dir().join("eklenti-dagitim")
}

/// İstemcilerin çektiği eklenti dosyası (yalnızca bu klasördeki düz dosya adları).
pub fn fetch_path(ad: &str) -> Option<PathBuf> {
    if ad.is_empty() || ad.contains(['/', '\\']) || ad.contains("..") {
        return None;
    }
    let p = dagitim_dizini().join(ad);
    p.is_file().then_some(p)
}

#[derive(Clone, Debug)]
pub struct Surum {
    pub surum: String,
    pub sayfa: String,
}

/// Eklentinin GitHub'daki son sürümü.
pub fn son_surum(e: &Eklenti) -> Result<Surum, String> {
    let rel = fetch_release(&format!("https://api.github.com/repos/{}/releases/latest", e.depo))?;
    Ok(Surum { surum: surum_temizle(&rel.tag_name), sayfa: rel.html_url })
}

/// `surum` sürümünün verilen platformlar için dosyalarını indirir ve eklentinin imzasıyla doğrular.
/// Zaten doğru olan dosya yeniden indirilmez. Dönen: platform → dağıtımdaki dosya yolu.
pub fn hazirla(e: &Eklenti, surum: &str, platformlar: &[String], ilerleme: &dyn Fn(String)) -> Result<Vec<(String, PathBuf)>, String> {
    ilerleme(tr!("GitHub'da {eklenti} v{surum} aranıyor…", eklenti = e.ad, surum = surum));
    let rel = fetch_release(&format!("https://api.github.com/repos/{}/releases/tags/v{surum}", e.depo))?;
    let dizin = dagitim_dizini();
    fs::create_dir_all(&dizin).map_err(|er| er.to_string())?;
    // Bu eklentinin eski sürümlerinin dosyaları silinir.
    let onek = format!("{}-", e.id);
    let bu = format!("{}-{surum}-", e.id);
    if let Ok(rd) = fs::read_dir(&dizin) {
        for d in rd.flatten() {
            let ad = d.file_name().to_string_lossy().into_owned();
            if ad.starts_with(&onek) && !ad.starts_with(&bu) {
                let _ = fs::remove_file(d.path());
            }
        }
    }
    let bul = |ad: &str| rel.assets.iter().find(|a| a.name == ad).ok_or_else(|| tr!("Sürümde {dosya} dosyası yok.", dosya = ad));
    let imza_adi = format!("{LISTE}.sig");
    let liste = download_small(bul(LISTE)?)?;
    let imza = download_small(bul(&imza_adi)?)?;
    if !e.imza_dogru(&liste, &imza) {
        return Err(tr!("{eklenti} sürümünün imzası doğrulanamadı.", eklenti = e.ad));
    }
    fs::write(dizin.join(e.dagitim_adi(surum, LISTE)), &liste).map_err(|er| er.to_string())?;
    fs::write(dizin.join(e.dagitim_adi(surum, &imza_adi)), &imza).map_err(|er| er.to_string())?;
    let mut sonuc = Vec::new();
    for p in platformlar {
        let Some(dosya) = e.dosya(p) else { continue };
        let yol = indir(&rel, &liste, &dosya, &dizin.join(e.dagitim_adi(surum, &dosya)), ilerleme)?;
        sonuc.push((p.clone(), yol));
    }
    Ok(sonuc)
}

fn indir(rel: &GhRelease, liste: &[u8], dosya: &str, yol: &Path, ilerleme: &dyn Fn(String)) -> Result<PathBuf, String> {
    let beklenen = sum_for(&String::from_utf8_lossy(liste), dosya).ok_or_else(|| tr!("{dosya} doğrulama listesinde yok.", dosya = dosya))?;
    if sha256_file(yol).as_deref() == Some(beklenen.as_str()) {
        return Ok(yol.to_path_buf());
    }
    let varlik = rel.assets.iter().find(|a| a.name == dosya).ok_or_else(|| tr!("Sürümde {dosya} dosyası yok.", dosya = dosya))?;
    ilerleme(tr!("{dosya} indiriliyor ({boyut})…", dosya = dosya, boyut = kilitx_common::util::human_size(varlik.size)));
    let yanit = agent()
        .get(&varlik.browser_download_url)
        .call()
        .map_err(|er| tr!("{dosya} indirilemedi: {hata}", dosya = dosya, hata = crate::http::describe(&er)))?;
    let parca = yol.with_extension("part");
    let mut w = BufWriter::new(File::create(&parca).map_err(|er| er.to_string())?);
    std::io::copy(&mut yanit.into_reader(), &mut w).map_err(|er| tr!("{dosya} indirilirken bağlantı kesildi: {hata}", dosya = dosya, hata = er))?;
    w.flush().map_err(|er| er.to_string())?;
    drop(w);
    if sha256_file(&parca).as_deref() != Some(beklenen.as_str()) {
        let _ = fs::remove_file(&parca);
        return Err(tr!("{dosya} doğrulanamadı (SHA-256 uyuşmuyor).", dosya = dosya));
    }
    fs::rename(&parca, yol).map_err(|er| er.to_string())?;
    Ok(yol.to_path_buf())
}

/// Bu (yönetim) bilgisayarda kurulu sürüm.
pub fn yerel_surum(e: &Eklenti) -> Option<String> {
    #[cfg(windows)]
    let p = PathBuf::from(std::env::var_os("ProgramFiles").unwrap_or_else(|| "C:\\Program Files".into())).join(e.win_klasor).join(e.win_exe);
    #[cfg(not(windows))]
    let p = PathBuf::from("/usr/bin").join(e.deb);
    if !p.is_file() {
        return None;
    }
    let mut c = Command::new(&p);
    c.arg("durum");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000);
    }
    let out = c.output().ok()?;
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).ok()?;
    Some(v["surum"].as_str().unwrap_or("?").to_string())
}

/// Eklentiyi bu bilgisayara sunucu olarak kurar (yönetici onayı istenir) ve web panelini açar.
pub fn bu_bilgisayara_kur(e: &Eklenti, surum: &str, ilerleme: &dyn Fn(String)) -> Result<String, String> {
    let servis = e.sunucu_servisi.ok_or_else(|| tr!("{eklenti} sunucu olarak kurulamaz.", eklenti = e.ad))?;
    let platform = kilitx_common::release::platform();
    let dosyalar = hazirla(e, surum, std::slice::from_ref(&platform), ilerleme)?;
    let (_, dosya) = dosyalar.first().ok_or_else(|| tr!("{eklenti} {platform} için yok.", eklenti = e.ad, platform = kilitx_common::release::platform_label(&platform)))?;
    ilerleme(tr!("Kuruluyor (yönetici onayı istenecek)…").into());
    #[cfg(windows)]
    {
        let _ = servis;
        let klasor = PathBuf::from(std::env::var_os("ProgramFiles").unwrap_or_else(|| "C:\\Program Files".into())).join(e.win_klasor);
        let exe = klasor.join(e.win_exe);
        let q = |p: &Path| p.to_string_lossy().replace('\'', "''");
        let betik = format!(
            "$ErrorActionPreference = 'Stop'\r\n\
             New-Item -ItemType Directory -Force '{k}' | Out-Null\r\n\
             Get-Process '{ad}' -ErrorAction SilentlyContinue | Stop-Process -Force\r\n\
             Start-Sleep 1\r\n\
             Copy-Item '{kaynak}' '{exe}' -Force\r\n\
             & '{exe}' kur --sunucu\r\n\
             exit $LASTEXITCODE\r\n",
            k = q(&klasor),
            ad = e.win_exe.trim_end_matches(".exe"),
            kaynak = q(dosya),
            exe = q(&exe)
        );
        // PowerShell 5.1 Türkçe karakterli yolları ancak BOM'lu UTF-8 betikte doğru okur.
        let yol = std::env::temp_dir().join(format!("{}-sunucu-kur.ps1", e.id));
        let mut b = vec![0xef, 0xbb, 0xbf];
        b.extend_from_slice(betik.as_bytes());
        fs::write(&yol, b).map_err(|er| er.to_string())?;
        // Yönetici yetkisi `yetki` ile alınır (gerekirse kayıtlı yönetici hesabı).
        let args: Vec<String> = ["-NoProfile", "-ExecutionPolicy", "Bypass", "-WindowStyle", "Hidden", "-File"]
            .map(String::from)
            .into_iter()
            .chain([yol.to_string_lossy().into_owned()])
            .collect();
        let st = crate::yetki::calistir(Path::new("powershell.exe"), &args);
        let _ = fs::remove_file(&yol);
        if st? != 0 {
            return Err(tr!("Kurulum yapılmadı (yönetici onayı verilmedi ya da hata oluştu).").into());
        }
    }
    #[cfg(not(windows))]
    {
        let betik = format!(
            "DEBIAN_FRONTEND=noninteractive apt-get install -y '{}' && systemctl enable --now {servis}.service",
            dosya.to_string_lossy().replace('\'', "")
        );
        if crate::yetki::calistir(Path::new("sh"), &["-c".into(), betik])? != 0 {
            return Err(tr!("Kurulum yapılmadı (yönetici onayı verilmedi ya da hata oluştu).").into());
        }
    }
    if let Some(a) = e.panel_adresi {
        std::thread::sleep(std::time::Duration::from_secs(2));
        crate::update::open_url(a);
    }
    Ok(tr!("{eklenti} {surum} bu bilgisayara kuruldu.", eklenti = e.ad, surum = surum))
}

/// Eklentiyi bu (yönetim) bilgisayardan kaldırır (yönetici onayı istenir). Eklentinin verileri kalır.
pub fn bu_bilgisayardan_kaldir(e: &Eklenti, ilerleme: &dyn Fn(String)) -> Result<String, String> {
    ilerleme(tr!("Kaldırılıyor (yönetici onayı istenecek)…").into());
    #[cfg(windows)]
    {
        let klasor = PathBuf::from(std::env::var_os("ProgramFiles").unwrap_or_else(|| "C:\\Program Files".into())).join(e.win_klasor);
        let exe = klasor.join(e.win_exe);
        let q = |p: &Path| p.to_string_lossy().replace('\'', "''");
        // `<program> kaldir` görevleri (sunucu dahil) ve güvenlik duvarı kuralını siler; sonra klasör silinir.
        let betik = format!(
            "if (Test-Path '{exe}') {{ & '{exe}' kaldir }}\r\n\
             Get-Process '{ad}' -ErrorAction SilentlyContinue | Stop-Process -Force\r\n\
             for ($i = 0; $i -lt 10 -and (Test-Path '{k}'); $i++) {{\r\n\
               Start-Sleep 1\r\n\
               Remove-Item -Recurse -Force '{k}' -ErrorAction SilentlyContinue\r\n\
             }}\r\n\
             if (Test-Path '{k}') {{ exit 1 }}\r\n\
             exit 0\r\n",
            k = q(&klasor),
            ad = e.win_exe.trim_end_matches(".exe"),
            exe = q(&exe)
        );
        let yol = std::env::temp_dir().join(format!("{}-kaldir.ps1", e.id));
        let mut b = vec![0xef, 0xbb, 0xbf];
        b.extend_from_slice(betik.as_bytes());
        fs::write(&yol, b).map_err(|er| er.to_string())?;
        let args: Vec<String> = ["-NoProfile", "-ExecutionPolicy", "Bypass", "-WindowStyle", "Hidden", "-File"]
            .map(String::from)
            .into_iter()
            .chain([yol.to_string_lossy().into_owned()])
            .collect();
        let st = crate::yetki::calistir(Path::new("powershell.exe"), &args);
        let _ = fs::remove_file(&yol);
        if st? != 0 {
            return Err(tr!("Kaldırılamadı (yönetici onayı verilmedi ya da hata oluştu).").into());
        }
    }
    #[cfg(not(windows))]
    {
        let betik = format!("DEBIAN_FRONTEND=noninteractive apt-get purge -y '{}'", e.deb);
        if crate::yetki::calistir(Path::new("sh"), &["-c".into(), betik])? != 0 {
            return Err(tr!("Kaldırılamadı (yönetici onayı verilmedi ya da hata oluştu).").into());
        }
    }
    Ok(tr!("{eklenti} bu bilgisayardan kaldırıldı.", eklenti = e.ad))
}
