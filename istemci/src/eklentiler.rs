//! Eklenti klasörü: KilitX programının yanındaki `eklentiler` klasöründe duran uygulamalar istemciye kendiliğinden
//! yüklenir (Linux: `/usr/lib/kilitx/eklentiler`).
//!
//! Bir eklenti ya `eklenti.json` ve programını içeren bir alt klasördür ya da tek başına bir program dosyasıdır
//! (`.exe`). Klasör düzenli taranır: yeni eklenti istemci yeniden başlatılmadan yüklenir, silinen durdurulur.
//!
//! - `baslat` verilmişse (tek programda her zaman) program istemciyle birlikte başlar.
//! - `olaylar` verilmişse program o olaylarda çalıştırılır: `acilis` (eklenti yüklendi), `zil-once` (zil, komut
//!   bitene kadar bekler), `zil-sonra`.
//!
//! Panel, kurulu bir eklentiyi bu bilgisayarda kapatabilir (`BilgisayarAyari::kapali_eklentiler`): kapalı eklenti
//! yüklenmez, olaylarda çalışmaz.
//!
//! Güvenlik: klasöre yalnızca yönetici yazabilir (Program Files / `/usr/lib`), kurma ve silme yönetici onayı ister;
//! böylece öğrenci eklenti ekleyemez ve silemez. Eklentiler servisin değil, oturumdaki kullanıcının yetkisiyle
//! çalışır. Panelden uzaktan kurulan imzalı eklentiler (KilitX Pano) ayrıdır, bkz. `servis_eklenti`.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use kilitx_common::models::YerelEklenti;
use kilitx_common::tr;
use serde::Deserialize;
use sysinfo::{ProcessesToUpdate, System};

/// Eklentinin tanım dosyası
pub const TANIM: &str = "eklenti.json";
const ZIL_ONCE: &str = "zil-once";
const ZIL_SONRA: &str = "zil-sonra";
const TARAMA: Duration = Duration::from_secs(5);
/// Olay komutu en fazla bu kadar sürer (zil sonsuza dek beklemesin).
const EN_UZUN_OLAY: Duration = Duration::from_secs(10);
const EN_UZUN_BEKLEME: u64 = 10_000;
/// Kurulan klasörün sınırları: yanlışlıkla İndirilenler gibi bir klasör kopyalanmasın.
const EN_COK_DOSYA: usize = 2000;
const EN_BUYUK_KLASOR: u64 = 500 * 1024 * 1024;

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct Tanim {
    pub id: String,
    pub ad: String,
    pub surum: String,
    pub aciklama: String,
    /// Eklenti klasöründeki program
    pub program: String,
    /// Verildiyse program istemciyle birlikte bu argümanlarla başlar
    pub baslat: Option<Vec<String>>,
    pub olaylar: BTreeMap<String, Olay>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct Olay {
    pub arg: Vec<String>,
    /// Komut başarıyla bittikten sonra beklenecek süre
    pub bekle_ms: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Eklenti {
    pub tanim: Tanim,
    /// Silinecek yol: eklentinin klasörü ya da tek program dosyası
    pub yol: PathBuf,
    pub program: PathBuf,
    /// Dosya değişince eklenti yeniden yüklenir
    degisme: Option<SystemTime>,
}

impl Eklenti {
    /// "AKAC 1.0"
    pub fn baslik(&self) -> String {
        format!("{} {}", self.tanim.ad, self.tanim.surum).trim().to_string()
    }

    /// Panele bildirilen özeti
    fn ozet(&self) -> YerelEklenti {
        let t = &self.tanim;
        YerelEklenti {
            id: t.id.clone(),
            ad: t.ad.clone(),
            surum: t.surum.clone(),
            aciklama: t.aciklama.clone(),
            zil: t.olaylar.contains_key(ZIL_ONCE) || t.olaylar.contains_key(ZIL_SONRA),
        }
    }
}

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

fn gecerli_id(id: &str) -> bool {
    (1..=40).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-') && !id.starts_with('-')
}

/// Program adından eklenti kimliği: "Zil Saati.exe" -> "zil-saati"
fn addan_id(ad: &str) -> String {
    let s: String = ad.to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).take(40).collect();
    s.trim_matches('-').to_string()
}

fn calistirilabilir(p: &Path) -> bool {
    if !p.is_file() {
        return false;
    }
    #[cfg(windows)]
    {
        p.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe"))
    }
    #[cfg(not(windows))]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::metadata(p).is_ok_and(|m| m.permissions().mode() & 0o111 != 0)
    }
}

fn degisme(p: &Path) -> Option<SystemTime> {
    fs::metadata(p).and_then(|m| m.modified()).ok()
}

/// Tanım dosyası olmayan tek program: istemciyle birlikte başlar.
fn tek_program(program: &Path, yol: &Path) -> Result<Eklenti, String> {
    let ad = program.file_stem().unwrap_or_default().to_string_lossy().to_string();
    let id = addan_id(&ad);
    if !gecerli_id(&id) {
        return Err(tr!("{ad}: program adı eklenti kimliği olamıyor", ad = ad));
    }
    let program_adi = program.file_name().unwrap_or_default().to_string_lossy().to_string();
    let tanim = Tanim { id, ad, program: program_adi, baslat: Some(Vec::new()), ..Default::default() };
    Ok(Eklenti { tanim, yol: yol.into(), program: program.into(), degisme: degisme(program) })
}

/// Eklenti klasörünü okur ve denetler.
fn klasoru_oku(klasor: &Path) -> Result<Eklenti, String> {
    let ad = klasor.file_name().unwrap_or_default().to_string_lossy().to_string();
    let dosya = klasor.join(TANIM);
    if !dosya.is_file() {
        let mut programlar: Vec<PathBuf> = fs::read_dir(klasor).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| calistirilabilir(p)).collect();
        return match (programlar.pop(), programlar.is_empty()) {
            (Some(p), true) => tek_program(&p, klasor),
            _ => Err(tr!("{ad}: {dosya} yok", ad = ad, dosya = TANIM)),
        };
    }
    let metin = fs::read_to_string(&dosya).map_err(|e| format!("{ad}: {e}"))?;
    let mut tanim: Tanim =
        serde_json::from_str(metin.trim_start_matches('\u{feff}')).map_err(|e| tr!("{ad}: {dosya} okunamadı: {hata}", ad = ad, dosya = TANIM, hata = e))?;
    if !gecerli_id(&tanim.id) {
        return Err(tr!("{ad}: geçersiz kimlik (küçük harf, rakam ve - olabilir)", ad = ad));
    }
    if tanim.ad.trim().is_empty() {
        tanim.ad = tanim.id.clone();
    }
    // Program eklentinin kendi klasöründe olmalı.
    let goreli = Path::new(&tanim.program);
    let icerde = goreli.components().count() > 0 && goreli.components().all(|c| matches!(c, Component::Normal(_)));
    let program = klasor.join(goreli);
    if !icerde || !program.is_file() {
        return Err(tr!("{ad}: program bulunamadı: {program}", ad = ad, program = tanim.program));
    }
    let degisme = degisme(&program);
    Ok(Eklenti { tanim, yol: klasor.into(), program, degisme })
}

/// Klasördeki eklentiler ve yüklenemeyenlerin nedenleri.
pub fn tara(kok: &Path) -> (Vec<Eklenti>, Vec<String>) {
    let mut yollar: Vec<PathBuf> = fs::read_dir(kok).into_iter().flatten().flatten().map(|e| e.path()).collect();
    yollar.sort();
    let (mut iyi, mut kotu): (Vec<Eklenti>, _) = (Vec::new(), Vec::new());
    for yol in yollar {
        // Nokta ile başlayanlar: süren kurulumun geçici klasörü
        if yol.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.')) {
            continue;
        }
        let sonuc = if yol.is_dir() {
            klasoru_oku(&yol)
        } else if calistirilabilir(&yol) {
            tek_program(&yol, &yol)
        } else {
            continue;
        };
        match sonuc {
            Ok(e) if iyi.iter().any(|x| x.tanim.id == e.tanim.id) => kotu.push(tr!("{ad}: aynı kimlikte başka bir eklenti var", ad = e.tanim.id)),
            Ok(e) => iyi.push(e),
            Err(e) => kotu.push(e),
        }
    }
    (iyi, kotu)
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
/// Çalmakta olan zilin öncesinde çalıştırılanlar
static ZILDE: Mutex<Vec<Eklenti>> = Mutex::new(Vec::new());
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

/// `kilitx_common::bell` her zilden önce ve sonra çağırır. Zil sonrası, öncesinde yüklü olan eklentilerde çalışır:
/// zil çalarken panelden kapatılan eklenti açtığını (ör. anfi) açık bırakmasın.
fn zil_kancasi(basliyor: bool, tur: &str) {
    let zilde = || ZILDE.lock().unwrap_or_else(|e| e.into_inner());
    if basliyor {
        let yuklu: Vec<Eklenti> = kilit().iter().map(|y| y.e.clone()).collect();
        *zilde() = yuklu.clone();
        olay(ZIL_ONCE, tur, yuklu);
    } else {
        let kalan = std::mem::take(&mut *zilde());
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
    let ortak = |p: &Path| if cfg!(windows) { PathBuf::from(p.to_string_lossy().to_lowercase()) } else { p.to_path_buf() };
    let yol = ortak(yol);
    let mut sys = System::new();
    sys.refresh_processes(ProcessesToUpdate::All, true);
    for p in sys.processes().values() {
        if p.exe().is_some_and(|x| ortak(x).starts_with(&yol)) {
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

/// Klasörü kopyalar; sembolik bağlantılar atlanır.
fn kopyala(kaynak: &Path, hedef: &Path, dosya: &mut usize, boyut: &mut u64) -> Result<(), String> {
    fs::create_dir_all(hedef).map_err(|e| e.to_string())?;
    for e in fs::read_dir(kaynak).map_err(|e| e.to_string())? {
        let e = e.map_err(|e| e.to_string())?;
        let tur = e.file_type().map_err(|e| e.to_string())?;
        let yeni = hedef.join(e.file_name());
        if tur.is_dir() {
            kopyala(&e.path(), &yeni, dosya, boyut)?;
        } else if tur.is_file() {
            *dosya += 1;
            *boyut += e.metadata().map(|m| m.len()).unwrap_or(0);
            if *dosya > EN_COK_DOSYA || *boyut > EN_BUYUK_KLASOR {
                return Err(tr!("Klasör çok büyük. Eklentinin dosyalarını ayrı bir klasöre koyun.").into());
            }
            fs::copy(e.path(), &yeni).map_err(|h| format!("{}: {h}", e.path().display()))?;
        }
    }
    Ok(())
}

/// Seçilen klasörden, `eklenti.json` dosyasından ya da tek programdan eklenti kurar; aynı kimlikteki eskisinin
/// yerine geçer. Dönen: kurulan eklentinin adı.
pub fn kur(kaynak: &Path, kok: &Path) -> Result<String, String> {
    let kaynak = kaynak.canonicalize().map_err(|e| format!("{}: {e}", kaynak.display()))?;
    let klasor = if kaynak.is_dir() {
        Some(kaynak.clone())
    } else {
        // Tanım dosyası ya da onun yanındaki program seçildiyse klasörün tamamı kurulur.
        kaynak.parent().filter(|k| k.join(TANIM).is_file()).map(Path::to_path_buf)
    };
    let e = match &klasor {
        Some(k) => klasoru_oku(k)?,
        None if calistirilabilir(&kaynak) => tek_program(&kaynak, &kaynak)?,
        None => return Err(tr!("Eklenti değil: bir program ya da {dosya} seçin", dosya = TANIM)),
    };
    fs::create_dir_all(kok).map_err(|e| e.to_string())?;
    if kok.canonicalize().is_ok_and(|k| kaynak.starts_with(k)) {
        return Err(tr!("Bu eklenti zaten kurulu").into());
    }
    let gecici = kok.join(format!(".yeni-{}", e.tanim.id));
    kaldir_yol(&gecici)?;
    let sonuc = (|| {
        match &klasor {
            Some(k) => kopyala(k, &gecici, &mut 0, &mut 0)?,
            None => {
                fs::create_dir_all(&gecici).map_err(|e| e.to_string())?;
                fs::copy(&kaynak, gecici.join(&e.tanim.program)).map_err(|e| e.to_string())?;
            }
        }
        // Eski sürüm başka bir adla (ör. elle konmuş klasör) duruyor olabilir.
        for eski in tara(kok).0.iter().filter(|x| x.tanim.id == e.tanim.id) {
            kaldir_yol(&eski.yol)?;
        }
        let hedef = kok.join(&e.tanim.id);
        kaldir_yol(&hedef)?;
        fs::rename(&gecici, &hedef).map_err(|e| e.to_string())?;
        klasoru_oku(&hedef).map(|e| e.baslik())
    })();
    if sonuc.is_err() {
        let _ = kaldir_yol(&gecici);
    }
    sonuc
}

/// Eklentiyi siler. `id`: kimlik ya da (yüklenemeyen eklentide) klasördeki ad.
pub fn sil(id: &str, kok: &Path) -> Result<String, String> {
    if let Some(e) = tara(kok).0.into_iter().find(|e| e.tanim.id == id) {
        kaldir_yol(&e.yol)?;
        return Ok(e.baslik());
    }
    let mut parca = Path::new(id).components();
    let yol = kok.join(id);
    if !matches!((parca.next(), parca.next()), (Some(Component::Normal(_)), None)) || fs::symlink_metadata(&yol).is_err() {
        return Err(tr!("Böyle bir eklenti yok: {ad}", ad = id));
    }
    kaldir_yol(&yol)?;
    Ok(id.to_string())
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
        fs::remove_dir_all(&k).unwrap();
        esitle(&kok, &acik, &mut b);
        assert!(kilit().is_empty());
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
