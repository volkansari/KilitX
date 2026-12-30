//! Eklenti klasörü: KilitX programının yanındaki `eklentiler` klasöründe duran uygulamalar istemciye kendiliğinden
//! yüklenir (Linux: `/usr/lib/kilitx/eklentiler`).
//!
//! Bir eklenti ya `eklenti.json` ve programını içeren bir alt klasördür ya da tek başına bir program dosyasıdır
//! (`.exe`). Klasör düzenli taranır: yeni eklenti istemci yeniden başlatılmadan yüklenir, silinen durdurulur.
//!
//! - `baslat` verilmişse (tek programda her zaman) program istemciyle birlikte başlar.
//! - `olaylar` verilmişse program o olaylarda çalıştırılır: `acilis` (eklenti yüklendi), `zil-once` (zil, komut
//!   bitene kadar bekler), `zil-sonra`. Uzaktan çalınan müzik ve sesli anons da zil gibi
//!   bildirilir (`KILITX_ZIL=muzik`, `anons`).
//!
//! Panel, kurulu bir eklentiyi bu bilgisayarda kapatabilir (`BilgisayarAyari::kapali_eklentiler`): kapalı eklenti
//! yüklenmez, olaylarda çalışmaz.
//!
//! Güvenlik: klasöre yalnızca yönetici yazabilir (Program Files / `/usr/lib`), kurma ve silme yönetici onayı ister;
//! böylece öğrenci eklenti ekleyemez ve silemez. Panel, imzalı komutla uzaktan kurup silebilir ([`uzaktan`]).
//! Eklentiler servisin değil, oturumdaki kullanıcının yetkisiyle çalışır. KilitX Pano gibi kendi deposu ve imzası
//! olan eklentiler ayrıdır, bkz. `servis_eklenti`.

use std::collections::{BTreeSet, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

use kilitx_common::models::YerelEklenti;
use kilitx_common::yerel_eklenti::{self as ortak, Olay, Paket, YerelIslem, YerelKomut, YEREL_FETCH_FOLDER, ZIL_ONCE, ZIL_SONRA};
pub use kilitx_common::yerel_eklenti::{tara, Eklenti, TANIM};
use kilitx_common::{release, tr, transfer};
use sysinfo::{ProcessesToUpdate, System};

const TARAMA: Duration = Duration::from_secs(5);
/// Olay komutu en fazla bu kadar sürer (zil sonsuza dek beklemesin).
const EN_UZUN_OLAY: Duration = Duration::from_secs(10);
const EN_UZUN_BEKLEME: u64 = 10_000;

/// Eklentilerin klasörü.
pub fn kok() -> PathBuf {
    #[cfg(windows)]
    {
        let exe = std::env::current_exe().unwrap_or_default();
        exe.parent().unwrap_or(Path::new(".")).join("eklentiler")
    }
    #[cfg(not(windows))]
    {
        "/usr/lib/kilitx/eklentiler".into()
    }
}

// ---------------------------------------------------------------- çalıştırma (ajan)

struct Yuklu {
    e: Eklenti,
    surec: Option<Child>,
}

type Gunluk = Box<dyn Fn(String) + Send + Sync>;

static YUKLU: Mutex<Vec<Yuklu>> = Mutex::new(Vec::new());
/// Klasördeki bütün eklentiler, panelden kapatılmış olanlar da (`None`: henüz taranmadı)
static KURULU: Mutex<Option<Vec<YerelEklenti>>> = Mutex::new(None);
/// Süren sesler (zil, müzik) ve onlardan önce çalıştırılan eklentiler. Kilidi olay komutları bitene kadar tutulur:
/// biten müziğin "kapat" komutu, başlayan zilin "aç" komutundan sonraya kalmasın.
static SESTE: Mutex<(BTreeSet<&'static str>, Vec<Eklenti>)> = Mutex::new((BTreeSet::new(), Vec::new()));
static GUNLUK: OnceLock<Gunluk> = OnceLock::new();

fn kilit() -> MutexGuard<'static, Vec<Yuklu>> {
    YUKLU.lock().unwrap_or_else(|e| e.into_inner())
}

/// Panele bildirilen liste.
pub fn kurulular() -> Option<Vec<YerelEklenti>> {
    KURULU.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

fn yaz(metin: String) {
    match GUNLUK.get() {
        Some(g) => g(metin),
        None => eprintln!("[kilitx-istemci] {metin}"),
    }
}

fn komut(e: &Eklenti, arg: &[String]) -> Command {
    let mut c = Command::new(&e.program);
    c.args(arg).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    if let Some(k) = e.program.parent() {
        c.current_dir(k);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    c
}

/// Olay komutunu çalıştırır ve bitmesini bekler; başarılıysa `true`.
fn olay_calistir(e: &Eklenti, o: &Olay, ad: &str, zil: &str) -> bool {
    let mut c = komut(e, &o.arg);
    c.env("KILITX_OLAY", ad).env("KILITX_ZIL", zil);
    let mut surec = match c.spawn() {
        Ok(s) => s,
        Err(h) => {
            yaz(tr!("🧩 {eklenti} çalıştırılamadı: {hata}", eklenti = e.tanim.ad, hata = h));
            return false;
        }
    };
    let bas = Instant::now();
    loop {
        match surec.try_wait() {
            Ok(Some(d)) if d.success() => return true,
            Ok(Some(d)) => {
                yaz(tr!("🧩 {eklenti}: {olay} başarısız (çıkış kodu {kod})", eklenti = e.tanim.ad, olay = ad, kod = d.code().unwrap_or(-1)));
                return false;
            }
            Ok(None) if bas.elapsed() < EN_UZUN_OLAY => thread::sleep(Duration::from_millis(20)),
            _ => {
                let _ = surec.kill();
                let _ = surec.wait();
                yaz(tr!("🧩 {eklenti}: {olay} zamanında bitmedi, durduruldu", eklenti = e.tanim.ad, olay = ad));
                return false;
            }
        }
    }
}

/// Olayı bekleyen eklentileri aynı anda çalıştırır; hepsi bitince döner.
fn olay(ad: &'static str, zil: &str, eklentiler: Vec<Eklenti>) {
    let isler: Vec<(Eklenti, Olay)> = eklentiler.into_iter().filter_map(|e| e.tanim.olaylar.get(ad).cloned().map(|o| (e, o))).collect();
    let kollar: Vec<_> = isler
        .into_iter()
        .map(|(e, o)| {
            let zil = zil.to_string();
            thread::spawn(move || if olay_calistir(&e, &o, ad, &zil) { o.bekle_ms.min(EN_UZUN_BEKLEME) } else { 0 })
        })
        .collect();
    let bekle = kollar.into_iter().filter_map(|k| k.join().ok()).max().unwrap_or(0);
    thread::sleep(Duration::from_millis(bekle));
}

/// `kilitx_common::bell` her zilden önce ve sonra çağırır.
fn zil_kancasi(basliyor: bool, tur: &str) {
    crate::muzik::zil(basliyor);
    ses_olayi_tur("zil", basliyor, tur);
}

/// Zil ya da müzik (`ses`) başlıyor / bitti: eklentilerin `zil-once` / `zil-sonra` komutları çalışır. Sonraki komut,
/// sürmekte olan son ses de bitince ve öncesinde yüklü olan eklentilerde çalışır: müzik çalarken biten zil anfiyi
/// kapatmasın, zil çalarken panelden kapatılan eklenti de açtığını açık bırakmasın.
pub fn ses_olayi(ses: &'static str, basliyor: bool) {
    ses_olayi_tur(ses, basliyor, ses);
}

fn ses_olayi_tur(ses: &'static str, basliyor: bool, tur: &str) {
    let mut s = SESTE.lock().unwrap_or_else(|e| e.into_inner());
    if basliyor {
        let yuklu: Vec<Eklenti> = kilit().iter().map(|y| y.e.clone()).collect();
        s.0.insert(ses);
        s.1.retain(|e| !yuklu.iter().any(|y| y.tanim.id == e.tanim.id));
        s.1.extend(yuklu.iter().cloned());
        olay(ZIL_ONCE, tur, yuklu);
    } else if s.0.remove(ses) && s.0.is_empty() {
        let kalan = std::mem::take(&mut s.1);
        olay(ZIL_SONRA, tur, kalan.into_iter().filter(|e| e.program.is_file()).collect());
    }
}

fn yukle(e: Eklenti) {
    yaz(tr!("🧩 Eklenti yüklendi: {eklenti}", eklenti = e.baslik()));
    let surec = e.tanim.baslat.as_ref().and_then(|arg| {
        komut(&e, arg).spawn().map_err(|h| yaz(tr!("🧩 {eklenti} çalıştırılamadı: {hata}", eklenti = e.tanim.ad, hata = h))).ok()
    });
    let acilis = e.tanim.olaylar.get("acilis").cloned();
    kilit().push(Yuklu { e: e.clone(), surec });
    if let Some(o) = acilis {
        thread::spawn(move || olay_calistir(&e, &o, "acilis", ""));
    }
}

fn bosalt(mut y: Yuklu, kapatildi: bool) {
    if let Some(s) = &mut y.surec {
        let _ = s.kill();
        let _ = s.wait();
    }
    if kapatildi {
        yaz(tr!("🧩 Eklenti panelden kapatıldı: {eklenti}", eklenti = y.e.baslik()));
    } else {
        yaz(tr!("🧩 Eklenti kaldırıldı: {eklenti}", eklenti = y.e.baslik()));
    }
}

/// Yüklü eklentileri klasörle ve panelin ayarıyla eşitler. Dönen: kurulu eklentiler değişti mi?
fn esitle(kok: &Path, kapali: &BTreeSet<String>, bildirilen: &mut HashSet<String>) -> bool {
    let (mut bulunan, hatalar) = tara(kok);
    let ozet: Option<Vec<YerelEklenti>> = Some(bulunan.iter().map(Eklenti::ozet).collect());
    let degisti = {
        let mut k = KURULU.lock().unwrap_or_else(|e| e.into_inner());
        std::mem::replace(&mut *k, ozet.clone()) != ozet
    };
    bulunan.retain(|e| !kapali.contains(&e.tanim.id));
    for h in &hatalar {
        if !bildirilen.contains(h) {
            yaz(tr!("🧩 Eklenti yüklenemedi: {hata}", hata = h));
        }
    }
    *bildirilen = hatalar.into_iter().collect();
    let giden = {
        let mut y = kilit();
        let (kalan, giden): (Vec<Yuklu>, Vec<Yuklu>) = std::mem::take(&mut *y).into_iter().partition(|y| bulunan.contains(&y.e));
        *y = kalan;
        giden
    };
    for y in giden {
        let kapatildi = kapali.contains(&y.e.tanim.id);
        bosalt(y, kapatildi);
    }
    for y in kilit().iter_mut() {
        // Kendisi kapanan program bırakılır (zombi kalmasın); bir sonraki açılışta yeniden başlar.
        if y.surec.as_mut().is_some_and(|s| !matches!(s.try_wait(), Ok(None))) {
            y.surec = None;
        }
    }
    for e in bulunan {
        if !kilit().iter().any(|y| y.e == e) {
            yukle(e);
        }
    }
    degisti
}

/// Eklenti klasörünü izlemeye başlar. `kapali`: panelden kapatılan eklentilerin kimlikleri; `degisti`: kurulu
/// eklentilerin listesi değişince çağrılır.
pub fn baslat(gunluk: Gunluk, kapali: impl Fn() -> BTreeSet<String> + Send + 'static, degisti: impl Fn() + Send + 'static) {
    let _ = GUNLUK.set(gunluk);
    kilitx_common::bell::set_hook(zil_kancasi);
    thread::spawn(move || {
        let kok = kok();
        // Önceki istemciden (güncelleme, çökme) kalan eklenti süreçleri iki kez çalışmasın.
        durdur(&kok);
        let mut bildirilen = HashSet::new();
        loop {
            if esitle(&kok, &kapali(), &mut bildirilen) {
                degisti();
            }
            thread::sleep(TARAMA);
        }
    });
}

/// İstemci çıkarken: birlikte başlattığı programlar arkada kalmasın.
pub fn birak() {
    for y in kilit().iter_mut() {
        if let Some(mut s) = y.surec.take() {
            let _ = s.kill();
            let _ = s.wait();
        }
    }
}

/// KilitX kaldırılırken: çalışan eklentiler klasörün silinmesini engellemesin.
#[cfg(windows)]
pub fn hepsini_durdur() {
    durdur(&kok());
}

// ---------------------------------------------------------------- kurma ve silme (yönetici)

/// `yol` altındaki programlardan çalışan süreçleri kapatır.
fn durdur(yol: &Path) {
    if !yol.exists() {
        return;
    }
    // Windows'ta yolların harf büyüklüğü farklı yazılmış olabilir.
    let duz = |p: &Path| if cfg!(windows) { PathBuf::from(p.to_string_lossy().to_lowercase()) } else { p.to_path_buf() };
    let yol = duz(yol);
    let mut sys = System::new();
    sys.refresh_processes(ProcessesToUpdate::All, true);
    for p in sys.processes().values() {
        if p.exe().is_some_and(|x| duz(x).starts_with(&yol)) {
            p.kill();
        }
    }
}

fn sil_yol(yol: &Path) -> std::io::Result<()> {
    if fs::symlink_metadata(yol)?.is_dir() {
        fs::remove_dir_all(yol)
    } else {
        fs::remove_file(yol)
    }
}

/// Çalışan programları durdurup yolu siler. Kapanan süreç dosyayı birkaç saniye daha tutabilir.
fn kaldir_yol(yol: &Path) -> Result<(), String> {
    let mut son = String::new();
    for _ in 0..10 {
        if fs::symlink_metadata(yol).is_err() {
            return Ok(());
        }
        durdur(yol);
        match sil_yol(yol) {
            Ok(()) => return Ok(()),
            Err(e) => son = e.to_string(),
        }
        thread::sleep(Duration::from_millis(500));
    }
    Err(son)
}

pub fn kur(kaynak: &Path, kok: &Path) -> Result<String, String> {
    ortak::kur(kaynak, kok, &kaldir_yol)
}

pub fn sil(id: &str, kok: &Path) -> Result<String, String> {
    ortak::sil(id, kok, &kaldir_yol)
}

/// Dosyayı panelden çeker ve özetini denetler.
fn indir(sunucu: &str, port: u16, gizli: &str, ad: &str, gorunen: &str, ozet: &str, hedef: &Path) -> Result<Vec<u8>, String> {
    if let Some(k) = hedef.parent() {
        fs::create_dir_all(k).map_err(|e| e.to_string())?;
    }
    transfer::fetch_file(sunucu, port, gizli, YEREL_FETCH_FOLDER, ad, hedef).map_err(|e| tr!("{dosya} indirilemedi: {hata}", dosya = gorunen, hata = e))?;
    let b = fs::read(hedef).map_err(|e| e.to_string())?;
    if kilitx_common::crypto::sha256_hex(&b) != ozet {
        return Err(tr!("{dosya} bozuk ya da değiştirilmiş (SHA-256 uyuşmuyor).", dosya = gorunen));
    }
    Ok(b)
}

/// Servis: panelin imzası doğrulanmış komutunu uygular (kurma ya da silme). `dizin`: yalnızca servisin yazabildiği
/// geçici klasör. Dönen: panelde gösterilecek sonuç.
pub fn uzaktan(
    k: &YerelKomut,
    (sunucu, port, gizli): (&str, u16, &str),
    dizin: &Path,
    kok: &Path,
    ilerleme: &mut dyn FnMut(String),
) -> Result<String, String> {
    let YerelIslem::Kur { liste } = &k.islem else {
        return sil(&k.id, kok).map(|a| tr!("{eklenti} kaldırıldı.", eklenti = a));
    };
    let _ = fs::remove_dir_all(dizin);
    let sonuc = (|| {
        let ham = indir(sunucu, port, gizli, &format!("{}.paket", k.id), TANIM, liste, &dizin.join("liste.json"))?;
        let paket: Paket = serde_json::from_slice(&ham).map_err(|e| e.to_string())?;
        paket.denetle()?;
        if ortak::windows_programi(&paket.program) != cfg!(windows) {
            return Err(tr!("{eklenti} {platform} için yok.", eklenti = k.id, platform = release::platform_label(&release::platform())));
        }
        let klasor = dizin.join("paket");
        for (i, d) in paket.dosyalar.iter().enumerate() {
            ilerleme(tr!("İndiriliyor: {dosya}", dosya = d.yol));
            indir(sunucu, port, gizli, &format!("{}.{i}", k.id), &d.yol, &d.sha256, &klasor.join(&d.yol))?;
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(klasor.join(&paket.program), fs::Permissions::from_mode(0o755)).map_err(|e| e.to_string())?;
        }
        if ortak::klasoru_oku(&klasor)?.tanim.id != k.id || paket.id != k.id {
            return Err(tr!("{ad}: geçersiz kimlik (küçük harf, rakam ve - olabilir)", ad = k.id));
        }
        kur(&klasor, kok).map(|a| tr!("{eklenti} kuruldu.", eklenti = a))
    })();
    let _ = fs::remove_dir_all(dizin);
    sonuc
}

/// `eklenti-kur <yol>`, `eklenti-sil <kimlik>`, `eklenti-liste`. Başarısızsa çıkış kodu 1.
pub fn komut_satiri(islem: &str, args: &[String]) {
    let kok = kok();
    // KilitX penceresinden (yönetici onayıyla) çağrıldıysa konsol yoktur: hata pencerede gösterilir.
    let pencere = args.iter().any(|a| a == "--pencere");
    let hedef = args.iter().find(|a| *a != "--pencere").map(String::as_str).unwrap_or("");
    let sonuc = match islem {
        "eklenti-liste" => {
            let (iyi, kotu) = tara(&kok);
            println!("{}", kok.display());
            iyi.iter().for_each(|e| println!("  {}  {}  {}", e.tanim.id, e.baslik(), e.tanim.aciklama));
            kotu.iter().for_each(|h| println!("  ! {h}"));
            return;
        }
        _ if hedef.is_empty() => Err(tr!("Kullanım: eklenti-kur <klasör ya da program> | eklenti-sil <kimlik>").to_string()),
        "eklenti-kur" => kur(Path::new(hedef), &kok).map(|a| tr!("{eklenti} kuruldu.", eklenti = a)),
        _ => sil(hedef, &kok).map(|a| tr!("{eklenti} kaldırıldı.", eklenti = a)),
    };
    match sonuc {
        Ok(m) => println!("{m}"),
        Err(e) => {
            eprintln!("{e}");
            if pencere {
                hata_penceresi(&e);
            }
            std::process::exit(1);
        }
    }
}

#[cfg(windows)]
fn genis(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

#[cfg(windows)]
fn hata_penceresi(metin: &str) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR, MB_SETFOREGROUND};
    unsafe {
        MessageBoxW(std::ptr::null_mut(), genis(metin).as_ptr(), genis("KilitX").as_ptr(), MB_ICONERROR | MB_SETFOREGROUND);
    }
}

#[cfg(not(windows))]
fn hata_penceresi(_metin: &str) {}

/// Bu programı yönetici onayı isteyerek çalıştırır ve bitmesini bekler.
#[cfg(windows)]
pub fn yonetici_calistir(islem: &str, hedef: &str) -> Result<(), String> {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{GetExitCodeProcess, WaitForSingleObject, INFINITE};
    use windows_sys::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW};
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let (fiil, dosya) = (genis("runas"), genis(&exe.to_string_lossy()));
    // Windows yollarında tırnak olamaz; sondaki ters bölü ise kapanış tırnağını bozar.
    let arg = genis(&format!("{islem} \"{}\" --pencere", hedef.trim_end_matches('\\')));
    unsafe {
        let mut b: SHELLEXECUTEINFOW = std::mem::zeroed();
        b.cbSize = std::mem::size_of::<SHELLEXECUTEINFOW>() as u32;
        b.fMask = SEE_MASK_NOCLOSEPROCESS;
        b.lpVerb = fiil.as_ptr();
        b.lpFile = dosya.as_ptr();
        b.lpParameters = arg.as_ptr();
        if ShellExecuteExW(&mut b) == 0 || b.hProcess.is_null() {
            return Err(tr!("Yönetici onayı verilmedi").into());
        }
        WaitForSingleObject(b.hProcess, INFINITE);
        let mut kod = 1u32;
        GetExitCodeProcess(b.hProcess, &mut kod);
        CloseHandle(b.hProcess);
        if kod == 0 {
            Ok(())
        } else {
            Err(tr!("İşlem tamamlanamadı").into())
        }
    }
}

#[cfg(not(windows))]
pub fn yonetici_calistir(islem: &str, hedef: &str) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let cikti = Command::new("pkexec").arg(exe).args([islem, hedef]).output().map_err(|e| tr!("Yönetici onayı alınamadı: {hata}", hata = e))?;
    if cikti.status.success() {
        return Ok(());
    }
    let hata = String::from_utf8_lossy(&cikti.stderr).trim().to_string();
    Err(if hata.is_empty() { tr!("Yönetici onayı verilmedi").into() } else { hata })
}

#[cfg(test)]
mod tests {
    use super::*;
    use kilitx_common::yerel_eklenti::{gecerli_id, paketle, Tanim};

    const PROGRAM: &str = if cfg!(windows) { "deneme.exe" } else { "deneme" };

    fn klasor(ad: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("kilitx-eklentiler-{ad}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    fn program_yaz(yol: &Path, icerik: &str) {
        fs::write(yol, icerik).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(yol, fs::Permissions::from_mode(0o755)).unwrap();
        }
    }

    fn eklenti_yaz(kok: &Path, ad: &str, json: &str) -> PathBuf {
        let k = kok.join(ad);
        fs::create_dir_all(&k).unwrap();
        fs::write(k.join(TANIM), json).unwrap();
        program_yaz(&k.join(PROGRAM), "#!/bin/sh\n");
        k
    }

    fn json(id: &str, surum: &str, program: &str) -> String {
        format!(r#"{{"id":"{id}","ad":"Deneme","surum":"{surum}","program":"{program}","olaylar":{{"zil-once":{{"arg":["ac"],"bekle_ms":5}}}}}}"#)
    }

    #[test]
    fn scans_folders_and_single_programs() {
        let kok = klasor("tara");
        eklenti_yaz(&kok, "a", &json("bir", "1.0", PROGRAM));
        eklenti_yaz(&kok, "b", &json("bir", "2.0", PROGRAM)); // aynı kimlik
        eklenti_yaz(&kok, "c", &json("../kotu", "1", PROGRAM));
        eklenti_yaz(&kok, "d", &json("iki", "1", "../a/deneme"));
        eklenti_yaz(&kok, "e", "{bozuk");
        eklenti_yaz(&kok, ".yeni-x", &json("gizli", "1", PROGRAM));
        program_yaz(&kok.join(if cfg!(windows) { "Zil Saati.exe" } else { "Zil Saati" }), "x");
        fs::write(kok.join("notlar.txt"), "x").unwrap();
        let (iyi, kotu) = tara(&kok);
        let mut idler: Vec<&str> = iyi.iter().map(|e| e.tanim.id.as_str()).collect();
        idler.sort();
        assert_eq!(idler, ["bir", "zil-saati"]);
        assert_eq!(kotu.len(), 4, "{kotu:?}");
        let bir = iyi.iter().find(|e| e.tanim.id == "bir").unwrap();
        assert_eq!((bir.baslik().as_str(), bir.tanim.baslat.is_none()), ("Deneme 1.0", true));
        assert_eq!(bir.tanim.olaylar["zil-once"], Olay { arg: vec!["ac".into()], bekle_ms: 5 });
        // Tek program istemciyle birlikte başlar.
        assert_eq!(iyi.iter().find(|e| e.tanim.id == "zil-saati").unwrap().tanim.baslat, Some(vec![]));
        assert_eq!(tara(&kok.join("yok")).0.len(), 0);
        let _ = fs::remove_dir_all(&kok);
    }

    /// Yüklü eklentilerin listesi ortaktır: onu kullanan testler sırayla çalışır.
    static SIRA: Mutex<()> = Mutex::new(());

    #[test]
    fn panel_setting_turns_plugins_off() {
        let _sira = SIRA.lock().unwrap_or_else(|e| e.into_inner());
        let kok = klasor("ayar");
        eklenti_yaz(&kok, "a", &json("bir", "1.0", PROGRAM));
        eklenti_yaz(&kok, "b", &json("iki", "1.0", PROGRAM));
        let yuklu = || kilit().iter().map(|y| y.e.tanim.id.clone()).collect::<Vec<_>>();
        let kapali: BTreeSet<String> = ["bir".to_string()].into();
        let mut hatalar = HashSet::new();
        assert!(esitle(&kok, &kapali, &mut hatalar));
        assert_eq!(yuklu(), ["iki"]);
        // Kapalı eklenti de panele bildirilir: yeniden açılabilsin.
        let liste = kurulular().unwrap();
        assert_eq!(liste.iter().map(|e| (e.id.as_str(), e.zil)).collect::<Vec<_>>(), [("bir", true), ("iki", true)]);
        assert!(!esitle(&kok, &BTreeSet::new(), &mut hatalar));
        assert_eq!(yuklu(), ["iki", "bir"]);
        assert!(!esitle(&kok, &kapali, &mut hatalar));
        assert_eq!(yuklu(), ["iki"]);
        let _ = fs::remove_dir_all(&kok);
        assert!(esitle(&kok, &kapali, &mut hatalar));
        assert!(yuklu().is_empty());
    }

    #[test]
    fn installs_updates_and_removes() {
        let (kaynak, kok) = (klasor("kaynak"), klasor("kok"));
        let k = eklenti_yaz(&kaynak, "paket", &json("bir", "1.0", PROGRAM));
        fs::create_dir_all(k.join("veri")).unwrap();
        fs::write(k.join("veri/a.txt"), "a").unwrap();
        assert_eq!(kur(&k, &kok).unwrap(), "Deneme 1.0");
        assert!(kok.join("bir/veri/a.txt").is_file());
        // Tanım dosyası seçilerek güncelleme: eski dosyalar kalmaz.
        fs::remove_dir_all(k.join("veri")).unwrap();
        fs::write(k.join(TANIM), json("bir", "2.0", PROGRAM)).unwrap();
        assert_eq!(kur(&k.join(TANIM), &kok).unwrap(), "Deneme 2.0");
        assert!(!kok.join("bir/veri").exists());
        assert_eq!(tara(&kok).0.len(), 1);
        // Kurulu eklentinin kendisi kaynak olamaz; eklenti olmayan dosya kurulmaz.
        assert!(kur(&kok.join("bir"), &kok).is_err());
        fs::write(kaynak.join("not.txt"), "x").unwrap();
        assert!(kur(&kaynak.join("not.txt"), &kok).is_err());
        // Tek program
        let tek = kaynak.join(if cfg!(windows) { "Tek.exe" } else { "Tek" });
        program_yaz(&tek, "x");
        assert_eq!(kur(&tek, &kok).unwrap(), "Tek");
        // Silme klasörün dışına çıkamaz.
        for kotu in ["../kaynak", "yok", "", ".", ".."] {
            assert!(sil(kotu, &kok).is_err(), "{kotu}");
        }
        assert_eq!(sil("bir", &kok).unwrap(), "Deneme 2.0");
        assert_eq!(sil("tek", &kok).unwrap(), "Tek");
        assert_eq!(fs::read_dir(&kok).unwrap().count(), 0);
        assert!(k.is_dir());
        let _ = fs::remove_dir_all(&kaynak);
        let _ = fs::remove_dir_all(&kok);
    }

    #[cfg(unix)]
    #[test]
    fn loads_runs_events_and_unloads() {
        let _sira = SIRA.lock().unwrap_or_else(|e| e.into_inner());
        let kok = klasor("olay");
        let k = eklenti_yaz(&kok, "a", &json("olay-deneme", "1.0", PROGRAM));
        program_yaz(&k.join(PROGRAM), "#!/bin/sh\necho \"$1 $KILITX_OLAY $KILITX_ZIL\" >> kayit.txt\n");
        let (mut b, acik) = (HashSet::new(), BTreeSet::new());
        esitle(&kok, &acik, &mut b);
        assert_eq!(kilit().len(), 1);
        zil_kancasi(true, "bitis");
        zil_kancasi(false, "bitis"); // bu eklenti zil-sonra istemiyor
        assert_eq!(fs::read_to_string(k.join("kayit.txt")).unwrap(), "ac zil-once bitis\n");
        // Zil çalarken panelden kapatılan eklentinin zil sonrası komutu yine çalışır; sonraki zilde çalışmaz.
        let tanim = json("olay-deneme", "2.0", PROGRAM).replace(r#""olaylar":{"#, r#""olaylar":{"zil-sonra":{"arg":["kapat"]},"#);
        fs::write(k.join(TANIM), tanim).unwrap();
        fs::remove_file(k.join("kayit.txt")).unwrap();
        esitle(&kok, &acik, &mut b);
        zil_kancasi(true, "el");
        esitle(&kok, &["olay-deneme".to_string()].into(), &mut b);
        assert!(kilit().is_empty());
        zil_kancasi(false, "el");
        zil_kancasi(true, "el");
        zil_kancasi(false, "el");
        assert_eq!(fs::read_to_string(k.join("kayit.txt")).unwrap(), "ac zil-once el\nkapat zil-sonra el\n");
        esitle(&kok, &acik, &mut b);
        assert_eq!(kilit().len(), 1);
        // Müzik sürerken biten zil anfiyi kapatmaz; müzik bitince kapanır.
        fs::remove_file(k.join("kayit.txt")).unwrap();
        ses_olayi("muzik", true);
        zil_kancasi(true, "el");
        zil_kancasi(false, "el");
        ses_olayi("muzik", false);
        ses_olayi("muzik", false);
        assert_eq!(fs::read_to_string(k.join("kayit.txt")).unwrap(), "ac zil-once muzik\nac zil-once el\nkapat zil-sonra muzik\n");
        fs::remove_dir_all(&k).unwrap();
        esitle(&kok, &acik, &mut b);
        assert!(kilit().is_empty());
        let _ = fs::remove_dir_all(&kok);
    }

    #[test]
    fn installs_and_removes_from_panel() {
        use std::sync::Arc;
        let (kaynak, kok, dizin) = (klasor("uzak-kaynak"), klasor("uzak-kok"), klasor("uzak-gecici"));
        let k = eklenti_yaz(&kaynak, "uzak", &json("uzak", "1.0", PROGRAM));
        fs::create_dir_all(k.join("veri")).unwrap();
        fs::write(k.join("veri/a.txt"), "a").unwrap();
        let paket = paketle(&tara(&kaynak).0[0]).unwrap();
        assert_eq!(paket.dosyalar.len(), 3);
        let ham = serde_json::to_vec(&paket).unwrap();
        let liste = kaynak.join("liste.json");
        fs::write(&liste, &ham).unwrap();
        let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let (k2, p2) = (k.clone(), paket.clone());
        let sun: transfer::FetchFn = Arc::new(move |klasor: &str, ad: &str| {
            let sira = ad.strip_prefix("uzak.").filter(|_| klasor == YEREL_FETCH_FOLDER)?;
            if sira == "paket" {
                return Some(liste.clone());
            }
            Some(k2.join(&p2.dosyalar.get(sira.parse::<usize>().ok()?)?.yol))
        });
        let gizli: transfer::SecretFn = Arc::new(|| Some("gizli".into()));
        transfer::serve_fetch(port, gizli, sun).unwrap();
        let calistir = |islem: YerelIslem| {
            uzaktan(&YerelKomut { id: "uzak".into(), islem, unix: 0 }, ("127.0.0.1", port, "gizli"), &dizin, &kok, &mut |_| ())
        };
        let ozet = kilitx_common::crypto::sha256_hex(&ham);
        calistir(YerelIslem::Kur { liste: ozet.clone() }).unwrap();
        assert_eq!(tara(&kok).0[0].baslik(), "Deneme 1.0");
        assert_eq!(fs::read_to_string(kok.join("uzak/veri/a.txt")).unwrap(), "a");
        // İmzalanandan farklı liste ya da sonradan değişen dosya kurulmaz; kurulu olan bozulmaz.
        assert!(calistir(YerelIslem::Kur { liste: "0".repeat(64) }).is_err());
        fs::write(k.join("veri/a.txt"), "b").unwrap();
        assert!(calistir(YerelIslem::Kur { liste: ozet }).is_err());
        assert_eq!(fs::read_to_string(kok.join("uzak/veri/a.txt")).unwrap(), "a");
        calistir(YerelIslem::Sil).unwrap();
        assert!(tara(&kok).0.is_empty());
        assert!(calistir(YerelIslem::Sil).is_err());
        assert!(!dizin.exists());
        let _ = fs::remove_dir_all(&kaynak);
        let _ = fs::remove_dir_all(&kok);
    }

    /// Depodaki eklenti tanımları okunabilir ve AKAC zilden önce açıp sonra kapatır.
    #[test]
    fn akac_definition() {
        let t: Tanim = serde_json::from_str(include_str!("../../eklentiler/akac/eklenti.json")).unwrap();
        assert!(gecerli_id(&t.id));
        assert_eq!(t.program, "akac.exe");
        assert_eq!(t.olaylar["zil-once"].arg, ["ac"]);
        assert_eq!(t.olaylar["zil-sonra"].arg, ["kapat"]);
        assert_eq!(t.olaylar["acilis"].arg, ["kapat"]);
    }
}
