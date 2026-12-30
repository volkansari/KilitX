//! KilitX servisi: öğrenci bilgisayarında yönetici (Windows: SYSTEM, Linux: root) yetkisiyle
//! çalışır ve yalnızca 127.0.0.1 üzerinden istemci ajanına hizmet verir.
//!
//! - Uzaktan güncelleme: ajan, yönetim panelinin istediği sürümü servise bildirir. Servis dosyaları
//!   panelden çeker, SHA-256 listesinin resmi KilitX imzasını ve dosyanın özetini doğrular, yalnızca
//!   daha yeni bir sürümse kurar. İmza denetimi sayesinde ne öğrenci ne de ağdaki sahte bir "yönetim"
//!   bu yolla bilgisayara başka bir program kurdurabilir.
//! - Çevrimdışı mobil kod: öğretmenlerin mobil kod anahtarları panelden şifreli gelir ve yalnızca
//!   servisin okuyabildiği klasörde saklanır (Linux: /var/lib/kilitx, Windows:
//!   %ProgramData%\KilitX\servis). Yönetime bağlı olmayan bilgisayarda girilen kodu servis doğrular.
//!
//! Kurulum: Linux'ta `kilitx-servis.service` (systemd), Windows'ta "KilitX\Servis" zamanlanmış
//! görevi (açılışta, SYSTEM). Windows'ta servis `kilitx-servis.exe` kopyasından çalışır; böylece
//! güncelleme sırasında asıl program dosyası kilitli kalmaz.

use std::collections::HashSet;
use std::fs;
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant};

use kilitx_common::net::{read_frame, write_frame};
use kilitx_common::eklenti;
use kilitx_common::protocol::{DirectDrive, KeyPackage, MobileOffer, MobileSecret, SealedKeys};
use kilitx_common::release::{self, UPDATE_FETCH_FOLDER};
use kilitx_common::sign::{self, Identity, PendingOffer};
use kilitx_common::tr;
use kilitx_common::yerel_eklenti::{self, YerelKomut};
use kilitx_common::{totp, transfer, SERVER_FILE_PORT, SERVICE_PORT, VERSION};
use serde::{Deserialize, Serialize};

/// Ajan -> servis
#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum SvcReq {
    Status,
    MobileOffer,
    MobileInstall(SealedKeys),
    MobileVerify { code: String },
    /// Korumalı klasördeki anahtarları yeniden oku (kurulumun `anahtar-yukle` komutundan sonra).
    /// Yalnızca diskteki, yöneticinin yazdığı dosyaları okur; zararsızdır.
    Reload,
    /// `version` sürümünü yönetimden (`server` adresi, dosya portu) çekip kur.
    Update { server: String, secret: String, version: String },
    /// Sınıf Drive hesabı için teklif (panel şifreli yetkiyle yanıtlar).
    DriveOffer,
    /// Panelden gelen şifreli sınıf Drive hesabı (düz metin `DirectDrive`; boşsa hesap silinir).
    DriveInstall(SealedKeys),
    /// Panelin imzaladığı uzaktan kaldırma komutu (bkz. `sign::check_uninstall`).
    Uninstall { unix: i64, sig: Vec<u8> },
    /// Telefonun bulut kaydını (komut / işlem) servisteki mobil anahtarla doğrulayıp açar.
    /// Mobil anahtarların gizli değerleri yalnızca serviste olduğundan öğrenci komut uyduramaz.
    CloudOpen { sid: String, kind: String, id: String, rec: kilitx_common::bulut::Kayit },
    /// Panelin buluta yazdığı imzalı geçerli anahtar listesi (silinen anahtarlar hemen reddedilsin).
    CloudKeys { sid: String, list: kilitx_common::bulut::ImzaliListe },
    /// Bilgisayarın ortak kaydını ister; kayıt yoksa `own` kaydedilir. `update`: ad ve grup `own`dan alınır.
    Machine { own: Machine, update: bool },
    /// Panelin imzaladığı eklenti komutu: dosyalar yönetimden (`server`, dosya portu) çekilir. Yanıtlar `Update` gibidir.
    Eklenti { server: String, secret: String, komut: eklenti::Komut, sig: Vec<u8> },
    /// Panelin imzaladığı, eklenti klasörüne kurma / silme komutu. Yanıtlar `Eklenti` gibidir.
    YerelEklenti { server: String, secret: String, komut: YerelKomut, sig: Vec<u8> },
    /// Otomatik giriş için teklif (panel ayarı şifreleyip imzalar).
    OtomatikGirisTeklif,
    /// Panelden gelen şifreli ve imzalı otomatik giriş ayarı (`otomatik_giris::Ayar`). Yanıt: `Done`.
    OtomatikGiris(SealedKeys),
    /// Telefonun otomatik giriş komutu (bulut kaydı olduğu gibi): servis yönetici anahtarını, zamanı ve
    /// hedefi kendisi denetler; ajan içeriği açmaz. Yanıt: `Done`.
    OtomatikGirisBulut { sid: String, id: String, rec: kilitx_common::bulut::Kayit },
    /// Panelin imzaladığı uygulama kaldırma komutu. Yanıtlar `Eklenti` gibidir (`Progress`…, `Done`).
    UygulamaKaldir { komut: kilitx_common::uygulama::KaldirKomut, sig: Vec<u8> },
    /// Telefonun uygulama kaldırma komutu (bulut kaydı olduğu gibi; bkz. `OtomatikGirisBulut`).
    UygulamaKaldirBulut { sid: String, id: String, rec: kilitx_common::bulut::Kayit },
    /// Panelin imzaladığı terminal komutu. Yanıtlar: çıktı parçaları (`Progress`), sonunda `TerminalBitti` ya da `Error`.
    Terminal { komut: kilitx_common::terminal::TerminalKomut, sig: Vec<u8> },
    /// Süren terminal komutunu durdurur. Yanıt: `Ok`.
    TerminalDurdur { no: String },
}

/// Bilgisayarın tüm kullanıcı hesaplarında ortak kaydı: panelde her hesap değil, her bilgisayar bir kez
/// görünür. Gizli bilgi içermez. Kimlik bir kez belirlenir, sonra değişmez.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Machine {
    pub id: String,
    pub name: String,
    pub group: String,
    /// Uygulanmış son kurulum adının kimliği (`KurulumAyarlari::name_id`)
    pub setup_id: String,
}

impl Machine {
    fn valid(&self) -> bool {
        (1..=64).contains(&self.id.len()) && self.name.len() <= 400 && self.group.len() <= 400
    }
}

/// Servis -> ajan
#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum SvcResp {
    Status {
        version: String,
        mobile_rev: String,
        mobile_keys: usize,
        /// USB anahtarlarının SHA-256 özetleri (panelin imzalı paketinden ya da kurulum paketinden)
        #[serde(default)]
        usb: Vec<String>,
        /// Sınıf Drive hesabının sürümü (yoksa boş)
        #[serde(default)]
        drive_rev: String,
        /// Servisin kalıcı açık anahtarı (panel uzaktan kaldırma komutunu buna imzalar)
        #[serde(default)]
        service_pub: Vec<u8>,
        /// Ağ kartlarında uyandırmayı (Wake on LAN/WLAN) açma sonucu
        #[serde(default)]
        wake: String,
        /// Kurulu eklentiler (`None`: eski servis, eklentileri bilmiyor)
        #[serde(default)]
        eklentiler: Option<Vec<eklenti::Kurulu>>,
        /// Oturum açabilen hesaplar ve otomatik giriş ayarı (`None`: eski servis)
        #[serde(default)]
        otomatik_giris: Option<kilitx_common::otomatik_giris::Durum>,
        /// Kurulu uygulamalar (`None`: eski servis ya da liste henüz hazırlanmadı)
        #[serde(default)]
        uygulamalar: Option<Vec<kilitx_common::uygulama::Uygulama>>,
        /// Uzak terminal (`None`: eski servis)
        #[serde(default)]
        terminal: Option<kilitx_common::terminal::Bilgi>,
        /// `SvcReq::YerelEklenti` destekleniyor
        #[serde(default)]
        yerel_kurulum: bool,
    },
    Offer(MobileOffer),
    Ok,
    Verified { teacher: Option<String>, message: String },
    /// Güncellemenin ara durumu (ardından başka yanıtlar gelir)
    Progress(String),
    /// Güncelleme bitti. `restart_agent`: ajan kendini yeni sürümle yeniden başlatmalı.
    Done { ok: bool, message: String, restart_agent: bool },
    Error(String),
    /// Doğrulanmış bulut kaydı: gönderen anahtar ve açılmış içerik (JSON)
    CloudOpened { key: u64, teacher: String, admin: bool, plain: Vec<u8> },
    Machine(Machine),
    /// Terminal komutu bitti: çıkış kodu (durdurulduysa `None`) ve bittiği klasör.
    TerminalBitti { kod: Option<i32>, klasor: String },
}

/// Bir dakikada en fazla bu kadar hatalı mobil kod denenebilir.
const MAX_FAILS: usize = 5;
const FAIL_WINDOW: Duration = Duration::from_secs(60);

// ---------------------------------------------------------------- ajan tarafı

fn connect_service(timeout: Duration) -> Result<TcpStream, String> {
    let addr = SocketAddr::from(([127, 0, 0, 1], SERVICE_PORT));
    let s = TcpStream::connect_timeout(&addr, Duration::from_millis(800)).map_err(|_| tr!("KilitX servisi çalışmıyor").to_string())?;
    let _ = s.set_read_timeout(Some(timeout));
    Ok(s)
}

/// Servis bu bilgisayarda kurulu mu (açılışta henüz başlamamış olabilir)?
pub fn installed() -> bool {
    #[cfg(windows)]
    {
        std::env::current_exe().is_ok_and(|e| e.with_file_name("kilitx-servis.exe").is_file())
    }
    #[cfg(not(windows))]
    {
        Path::new("/run/systemd/system").is_dir()
            && ["/lib/systemd/system", "/etc/systemd/system"].iter().any(|d| Path::new(d).join("kilitx-servis.service").is_file())
    }
}

/// Servise tek bir istek gönderir.
pub fn call(req: &SvcReq) -> Result<SvcResp, String> {
    let mut s = connect_service(Duration::from_secs(15))?;
    write_frame(&mut s, req).map_err(|e| e.to_string())?;
    read_frame(&mut s).map_err(|e| tr!("Servis yanıt vermedi: {hata}", hata = e))
}

/// Güncelleme ister; ara durumlar `progress` ile bildirilir. Dönen: (başarılı, mesaj, ajan yeniden başlamalı)
pub fn update(server: &str, secret: &str, version: &str, mut progress: impl FnMut(&str)) -> (bool, String, bool) {
    let mut run = || -> Result<(bool, String, bool), String> {
        let mut s = connect_service(Duration::from_secs(600))?;
        let req = SvcReq::Update { server: server.into(), secret: secret.into(), version: version.into() };
        write_frame(&mut s, &req).map_err(|e| e.to_string())?;
        loop {
            match read_frame::<_, SvcResp>(&mut s).map_err(|e| tr!("Servis bağlantısı koptu: {hata}", hata = e))? {
                SvcResp::Progress(m) => progress(&m),
                SvcResp::Done { ok, message, restart_agent } => return Ok((ok, message, restart_agent)),
                SvcResp::Error(e) => return Ok((false, e, false)),
                _ => return Err(tr!("Beklenmeyen servis yanıtı").into()),
            }
        }
    };
    run().unwrap_or_else(|e| (false, e, false))
}

/// Eklenti komutunu (`Eklenti` ya da `YerelEklenti`) servise iletir; ara durumlar `progress` ile bildirilir. Dönen: (başarılı, mesaj)
pub fn eklenti(req: SvcReq, mut progress: impl FnMut(&str)) -> (bool, String) {
    let mut run = || -> Result<(bool, String), String> {
        let mut s = connect_service(Duration::from_secs(900))?;
        write_frame(&mut s, &req).map_err(|e| e.to_string())?;
        loop {
            match read_frame::<_, SvcResp>(&mut s).map_err(|e| tr!("Servis bağlantısı koptu: {hata}", hata = e))? {
                SvcResp::Progress(m) => progress(&m),
                SvcResp::Done { ok, message, .. } => return Ok((ok, message)),
                SvcResp::Error(e) => return Ok((false, e)),
                _ => return Err(tr!("Beklenmeyen servis yanıtı").into()),
            }
        }
    };
    run().unwrap_or_else(|e| (false, e))
}

/// Uygulama kaldırma isteğini (`UygulamaKaldir` ya da `UygulamaKaldirBulut`) servise iletir; ara durumlar
/// `progress` ile bildirilir. Dönen: (başarılı, mesaj)
pub fn uygulama_kaldir(req: SvcReq, mut progress: impl FnMut(&str)) -> (bool, String) {
    let mut run = || -> Result<(bool, String), String> {
        let mut s = connect_service(Duration::from_secs(1800))?;
        write_frame(&mut s, &req).map_err(|e| e.to_string())?;
        loop {
            match read_frame::<_, SvcResp>(&mut s).map_err(|e| tr!("Servis bağlantısı koptu: {hata}", hata = e))? {
                SvcResp::Progress(m) => progress(&m),
                SvcResp::Done { ok, message, .. } => return Ok((ok, message)),
                SvcResp::Error(e) => return Ok((false, e)),
                _ => return Err(tr!("Beklenmeyen servis yanıtı").into()),
            }
        }
    };
    run().unwrap_or_else(|e| (false, e))
}

/// Terminal komutunu servise iletir; çıktı parçaları `cikti` ile bildirilir. Dönen: (çıkış kodu, klasör).
pub fn terminal(komut: kilitx_common::terminal::TerminalKomut, sig: Vec<u8>, mut cikti: impl FnMut(&str)) -> Result<(Option<i32>, String), String> {
    let mut s = connect_service(Duration::from_secs(kilitx_common::terminal::EN_FAZLA_SURE + 60))?;
    write_frame(&mut s, &SvcReq::Terminal { komut, sig }).map_err(|e| e.to_string())?;
    loop {
        match read_frame::<_, SvcResp>(&mut s).map_err(|e| tr!("Servis bağlantısı koptu: {hata}", hata = e))? {
            SvcResp::Progress(m) => cikti(&m),
            SvcResp::TerminalBitti { kod, klasor } => return Ok((kod, klasor)),
            SvcResp::Error(e) => return Err(e),
            _ => return Err(tr!("Beklenmeyen servis yanıtı").into()),
        }
    }
}

// ---------------------------------------------------------------- servis

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Store {
    rev: String,
    keys: Vec<MobileSecret>,
    /// USB anahtarlarının SHA-256 özetleri
    usb: Vec<String>,
    /// Panelin buluttaki imzalı geçerli anahtar listesinin zamanı (daha eskisi kabul edilmez)
    cloud_t: i64,
    /// O listedeki anahtarlar `(no, yönetici mi)`: listede olmayan mobil anahtarın kodu ve komutu
    /// reddedilir. Panel yeni anahtar paketi gönderince kalkar (paket zaten günceldir).
    cloud_keys: Option<Vec<(u64, bool)>>,
}

impl Store {
    /// Mobil anahtar geçerli mi; geçerliyse yönetici mi?
    fn allowed(&self, k: &MobileSecret) -> Option<bool> {
        match &self.cloud_keys {
            None => Some(k.admin),
            Some(list) => list.iter().find(|(no, _)| *no == k.id).map(|(_, a)| *a && k.admin),
        }
    }
}

/// Kurulum paketinden aktarılan anahtarların sürümü: ilk bağlantıda panel güncellerini gönderir.
const PACKAGE_REV: &str = "kurulum";

struct State {
    dir: PathBuf,
    id: Identity,
    pending: Option<PendingOffer>,
    pending_drive: Option<PendingOffer>,
    pending_otomatik: Option<PendingOffer>,
    store: Store,
    /// Sabitlenmiş yönetim paneli açık anahtarı (`panel.pub`); yalnızca onun imzaladığı paketler kabul edilir.
    panel_pub: Option<Vec<u8>>,
    fails: Vec<Instant>,
    used: HashSet<(u64, i64)>,
    updating: bool,
    /// Kurulu eklentiler (arka planda yenilenir: her durum sorgusunda program çalıştırılmasın)
    eklentiler: Vec<eklenti::Kurulu>,
    /// Otomatik giriş durumu (arka planda ve her ayardan sonra yenilenir)
    otomatik: kilitx_common::otomatik_giris::Durum,
    /// Uygulanmış telefon yönetici komutları (otomatik giriş, uygulama kaldırma): aynı kayıt ikinci kez uygulanmasın
    otomatik_used: HashSet<String>,
    /// Kurulu uygulamalar (arka planda yenilenir; `None`: henüz hazırlanmadı)
    uygulamalar: Option<Vec<kilitx_common::uygulama::Uygulama>>,
    /// Çalıştırılmış terminal komutlarının kimlikleri (aynı komut ikinci kez çalışmasın)
    terminal_used: HashSet<String>,
    /// Süren terminal komutları: kimlik -> durdurma isteği
    terminal_calisan: std::collections::HashMap<String, Arc<std::sync::atomic::AtomicBool>>,
}

type StateRef = Arc<Mutex<State>>;

fn lock(s: &StateRef) -> MutexGuard<'_, State> {
    s.lock().unwrap_or_else(|e| e.into_inner())
}

/// Servisin gizli klasörü.
pub fn service_dir() -> PathBuf {
    #[cfg(windows)]
    {
        let base = std::env::var_os("ProgramData").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(r"C:\ProgramData"));
        current_dir(base.join("LabKilit").join("servis"), base.join("KilitX").join("servis"))
    }
    #[cfg(not(windows))]
    {
        current_dir("/var/lib/lab-kilit", "/var/lib/kilitx")
    }
}

/// Yeni adlı klasör; henüz taşınmadıysa 1.20 ve öncesinin klasörü.
pub fn current_dir(old: impl Into<PathBuf>, new: impl Into<PathBuf>) -> PathBuf {
    let (old, new) = (old.into(), new.into());
    if !new.exists() && kilitx_common::util::is_real_dir(&old) { old } else { new }
}

/// 1.20 ve öncesinin servis klasörlerini (kimlik, panel anahtarı, kilit açma anahtarları) yeni adlarına taşır.
/// Yönetici yetkisiyle çalışan komutlar klasörü kullanmadan önce çağırır.
fn adopt_old_dirs() {
    #[cfg(windows)]
    {
        let base = std::env::var_os("ProgramData").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(r"C:\ProgramData"));
        adopt_old_dir(&base.join("LabKilit").join("servis"), &base.join("KilitX").join("servis"));
        // Boşaldıysa kalkar (doluysa başarısız olur).
        let _ = fs::remove_dir(base.join("LabKilit"));
    }
    #[cfg(not(windows))]
    {
        adopt_old_dir(Path::new("/var/lib/lab-kilit"), Path::new("/var/lib/kilitx"));
        adopt_old_dir(Path::new("/var/lib/lab-kilit-drive"), Path::new("/var/lib/kilitx-drive"));
    }
}

fn adopt_old_dir(old: &Path, new: &Path) {
    // Windows'ta herkes ProgramData altında klasör açabilir: yalnızca yöneticiye ait klasör taşınır; öğrencinin
    // güncellemeden önce yeni adla hazırladığı sahte klasör de gerçek anahtarların yerine geçemez.
    if !kilitx_common::util::is_real_dir(old) || !owned_by_admin(old) {
        return;
    }
    if fs::symlink_metadata(new).is_ok() {
        if kilitx_common::util::is_real_dir(new) && owned_by_admin(new) {
            return;
        }
        let _ = fs::remove_dir_all(new).or_else(|_| fs::remove_dir(new)).or_else(|_| fs::remove_file(new));
    }
    if let Some(parent) = new.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Err(e) = fs::rename(old, new) {
        eprintln!("[kilitx-servis] {} taşınamadı: {e}", old.display());
    }
}

#[cfg(unix)]
fn owned_by_admin(dir: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    fs::symlink_metadata(dir).is_ok_and(|m| m.uid() == 0)
}

/// Klasörün sahibi SYSTEM ya da Yöneticiler grubu mu?
#[cfg(windows)]
fn owned_by_admin(dir: &Path) -> bool {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Authorization::{GetNamedSecurityInfoW, SE_FILE_OBJECT};
    use windows_sys::Win32::Security::{
        IsWellKnownSid, WinBuiltinAdministratorsSid, WinLocalSystemSid, OWNER_SECURITY_INFORMATION,
    };
    let path: Vec<u16> = dir.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
    unsafe {
        let mut owner = std::ptr::null_mut();
        let mut sd = std::ptr::null_mut();
        let r = GetNamedSecurityInfoW(
            path.as_ptr(),
            SE_FILE_OBJECT,
            OWNER_SECURITY_INFORMATION,
            &mut owner,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            &mut sd,
        );
        if r != 0 {
            return false;
        }
        let ok = !owner.is_null()
            && (IsWellKnownSid(owner, WinLocalSystemSid) != 0 || IsWellKnownSid(owner, WinBuiltinAdministratorsSid) != 0);
        LocalFree(sd);
        ok
    }
}

/// Klasörü oluşturur ve yalnızca yöneticilerin erişebileceği hale getirir.
fn prepare_dir(dir: &Path) -> Result<(), String> {
    fs::create_dir_all(dir).map_err(|e| tr!("{klasor} oluşturulamadı (yönetici yetkisi gerekir): {hata}", klasor = dir.display(), hata = e))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(dir, fs::Permissions::from_mode(0o700)).map_err(|e| tr!("İzinler ayarlanamadı: {hata}", hata = e))?;
        // Kök kullanıcıya ait değilse (ör. servis yanlışlıkla normal kullanıcıyla çalıştı) reddet.
        use std::os::unix::fs::MetadataExt;
        let meta = fs::metadata(dir).map_err(|e| e.to_string())?;
        if meta.uid() != 0 {
            return Err(tr!("{klasor} kök kullanıcıya ait değil; servis root olarak çalışmalı.", klasor = dir.display()));
        }
    }
    #[cfg(windows)]
    {
        // Devralınan izinler kaldırılır: yalnızca SYSTEM ve Yöneticiler (SID ile; Türkçe Windows'ta da çalışır).
        let ok = crate::platform::hidden_status(
            "icacls",
            &[&dir.to_string_lossy(), "/inheritance:r", "/grant:r", "*S-1-5-18:(OI)(CI)F", "*S-1-5-32-544:(OI)(CI)F", "/q"],
        );
        if !ok {
            return Err(tr!("Servis klasörünün izinleri ayarlanamadı").into());
        }
    }
    Ok(())
}

fn write_private(path: &Path, data: &[u8]) -> std::io::Result<()> {
    let tmp = path.with_extension("yeni");
    fs::write(&tmp, data)?;
    fs::rename(&tmp, path)
}

fn load_identity(dir: &Path) -> Result<Identity, String> {
    let path = dir.join("kimlik.key");
    if let Ok(bytes) = fs::read(&path) {
        if let Ok(id) = Identity::from_pkcs8(&bytes) {
            return Ok(id);
        }
    }
    let bytes = Identity::generate_pkcs8()?;
    write_private(&path, &bytes).map_err(|e| tr!("Kimlik kaydedilemedi: {hata}", hata = e))?;
    Identity::from_pkcs8(&bytes)
}

/// Ortak bilgisayar kaydını okur; gerekiyorsa oluşturur ya da günceller.
fn machine(dir: &Path, own: Machine, update: bool) -> Result<Machine, String> {
    if !own.valid() {
        return Err("Geçersiz bilgisayar kaydı".into());
    }
    let path = dir.join("bilgisayar.json");
    let saved = fs::read(&path).ok().and_then(|b| serde_json::from_slice::<Machine>(&b).ok()).filter(Machine::valid);
    let new = match &saved {
        Some(m) if update => Machine { id: m.id.clone(), ..own },
        Some(m) => m.clone(),
        None => own,
    };
    if saved.as_ref() != Some(&new) {
        let data = serde_json::to_vec(&new).map_err(|e| e.to_string())?;
        write_private(&path, &data).map_err(|e| e.to_string())?;
    }
    Ok(new)
}

fn load_store(dir: &Path) -> Store {
    fs::read(dir.join("mobil.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

/// Sabitlenmiş panel anahtarı (`panel.pub`, base64).
fn load_panel_pub(dir: &Path) -> Option<Vec<u8>> {
    let text = fs::read_to_string(dir.join("panel.pub")).ok()?;
    kilitx_common::b64::decode(text.trim()).filter(|k| k.len() == 32)
}

fn save_panel_pub(dir: &Path, key: &[u8]) -> Result<(), String> {
    write_private(&dir.join("panel.pub"), kilitx_common::b64::encode(key).as_bytes())
        .map_err(|e| tr!("Panel anahtarı kaydedilemedi: {hata}", hata = e))
}

/// Yönetimden gelen anahtar paketinin panel imzasını denetler. Sabitlenmiş panel anahtarı varsa
/// paket yalnızca onunla imzalanmış olabilir. Yoksa (1.6'dan yükseltilen, kurulum paketi
/// kullanılmadan kurulan bilgisayar) ilk imzalı paketin anahtarı sabitlenir. Dönen: sabitlenecek anahtar.
/// 1.6 panelleri imza göndermez: panel anahtarı sabitlenmemişse geriye uyumluluk için kabul edilir.
fn check_panel(pinned: Option<&[u8]>, service_eph: &[u8], sealed: &SealedKeys) -> Result<Option<Vec<u8>>, String> {
    let msg = sign::panel_message(service_eph, &sealed.eph_pub, &sealed.data, &sealed.rev, &sealed.usb);
    match pinned {
        Some(pin) => {
            if sealed.panel_pub != pin {
                return Err(tr!(
                    "Anahtar paketi bu bilgisayarın bağlı olduğu yönetim panelinden gelmiyor; reddedildi. \
                     Yönetim paneli değiştiyse panelden yeni kurulum paketi oluşturup kurun."
                )
                .into());
            }
            if !sign::verify_panel(pin, &msg, &sealed.panel_sig) {
                return Err(tr!("Anahtar paketinin panel imzası geçersiz; reddedildi.").into());
            }
            Ok(None)
        }
        None if sealed.panel_pub.is_empty() => Ok(None),
        None => {
            if !sign::verify_panel(&sealed.panel_pub, &msg, &sealed.panel_sig) {
                return Err(tr!("Anahtar paketinin panel imzası geçersiz; reddedildi.").into());
            }
            Ok(Some(sealed.panel_pub.clone()))
        }
    }
}

/// `kilitx-istemci anahtar-yukle <dosya>`: kurulum paketindeki `anahtarlar.lkp` dosyasını (yönetici
/// yetkisiyle) servisin korumalı klasörüne aktarır. Panel anahtarı her zaman sabitlenir; kilit açma
/// anahtarları varsa saklanır ve bilgisayar yönetime hiç bağlanmadan da açılabilir.
pub fn import_package(args: &[String]) {
    let Some(path) = args.first() else {
        eprintln!("{}", tr!("Kullanım: kilitx-istemci anahtar-yukle <anahtarlar.lkp>"));
        std::process::exit(2);
    };
    let run = || -> Result<String, String> {
        let bytes = fs::read(path).map_err(|e| tr!("{dosya} okunamadı: {hata}", dosya = path, hata = e))?;
        // Şifreli `anahtarlar.lkp` (eski panellerin düz `anahtarlar.json` dosyası da olur).
        let pkg = KeyPackage::open(&bytes).map_err(|e| format!("{path}: {e}"))?;
        if pkg.panel_pub.len() != 32 {
            return Err(tr!("Anahtar dosyasında yönetim paneli anahtarı yok.").into());
        }
        adopt_old_dirs();
        let dir = service_dir();
        prepare_dir(&dir)?;
        save_panel_pub(&dir, &pkg.panel_pub)?;
        let mut msg = tr!("Yönetim paneli anahtarı kaydedildi.").to_string();
        if !pkg.mobile.is_empty() || !pkg.usb.is_empty() {
            // Buluttaki imzalı anahtar listesi korunur: eski bir paketteki silinmiş anahtar geri gelmesin.
            let old = load_store(&dir);
            let store = Store { rev: PACKAGE_REV.into(), keys: pkg.mobile, usb: pkg.usb, cloud_t: old.cloud_t, cloud_keys: old.cloud_keys };
            let data = serde_json::to_vec(&store).map_err(|e| e.to_string())?;
            write_private(&dir.join("mobil.json"), &data).map_err(|e| tr!("Anahtarlar kaydedilemedi: {hata}", hata = e))?;
            msg = tr!(
                "Yönetim paneli anahtarı kaydedildi. {mobil} mobil, {usb} USB anahtar kaydedildi; bilgisayar yönetime bağlanmadan da açılabilir.",
                mobil = store.keys.len(),
                usb = store.usb.len()
            );
        }
        // Çalışan servis yeni dosyaları okusun (çalışmıyorsa açılışta okur).
        let _ = call(&SvcReq::Reload);
        Ok(msg)
    };
    match run() {
        Ok(m) => println!("{m}"),
        Err(e) => {
            eprintln!("{}", tr!("Anahtarlar aktarılamadı: {hata}", hata = e));
            std::process::exit(1);
        }
    }
}

/// `kilitx-istemci panel-sifirla`: sabitlenmiş yönetim paneli anahtarını siler (yönetici). Panel başka bir
/// bilgisayara taşındıysa kullanılır; bir sonraki imzalı paketin anahtarı sabitlenir.
pub fn reset_panel() {
    adopt_old_dirs();
    let dir = service_dir();
    match fs::remove_file(dir.join("panel.pub")) {
        Ok(()) => {
            let _ = call(&SvcReq::Reload);
            println!("{}", tr!("Yönetim paneli anahtarı silindi; bir sonraki bağlantıda yeniden sabitlenir."));
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => println!("{}", tr!("Sabitlenmiş panel anahtarı yok.")),
        Err(e) => {
            eprintln!("{}", tr!("Silinemedi (yönetici yetkisi gerekir): {hata}", hata = e));
            std::process::exit(1);
        }
    }
}

impl State {
    fn save_store(&self) {
        let data = serde_json::to_vec(&self.store).unwrap_or_default();
        if let Err(e) = write_private(&self.dir.join("mobil.json"), &data) {
            eprintln!("[kilitx-servis] Mobil anahtarlar kaydedilemedi: {e}");
        }
    }

    fn verify(&mut self, code: &str) -> SvcResp {
        self.fails.retain(|t| t.elapsed() < FAIL_WINDOW);
        if self.fails.len() >= MAX_FAILS {
            return SvcResp::Verified { teacher: None, message: tr!("Çok fazla hatalı kod. Bir dakika sonra tekrar deneyin.").into() };
        }
        let now = totp::unix_now();
        let found = self
            .store
            .keys
            .iter()
            .filter(|k| self.store.allowed(k).is_some())
            .find_map(|k| totp::verify(&k.secret, code, now).map(|step| (k.id, step, k.teacher.clone())));
        match found {
            Some((id, step, teacher)) if self.used.insert((id, step)) => SvcResp::Verified { teacher: Some(teacher), message: String::new() },
            Some(_) => SvcResp::Verified { teacher: None, message: tr!("Bu kod bu bilgisayarda zaten kullanıldı. Yeni kodu bekleyin.").into() },
            None => {
                self.fails.push(Instant::now());
                SvcResp::Verified { teacher: None, message: tr!("Hatalı veya süresi geçmiş kod!").into() }
            }
        }
    }

    fn cloud_keys(&mut self, sid: &str, list: &kilitx_common::bulut::ImzaliListe) -> SvcResp {
        let Some(pin) = self.panel_pub.as_deref() else {
            return SvcResp::Error(tr!("Yönetim paneli anahtarı yok; anahtar listesi doğrulanamaz").into());
        };
        match list.verify(pin, sid) {
            Ok(g) if g.t > self.store.cloud_t => {
                eprintln!("[kilitx-servis] Buluttan geçerli anahtar listesi alındı ({} anahtar)", g.anahtarlar.len());
                self.store.cloud_t = g.t;
                self.store.cloud_keys = Some(g.anahtarlar);
                self.save_store();
                SvcResp::Ok
            }
            // Eski (ya da aynı) liste: yok sayılır.
            Ok(_) => SvcResp::Ok,
            Err(e) => SvcResp::Error(e),
        }
    }

    fn cloud_open(&self, sid: &str, kind: &str, id: &str, rec: &kilitx_common::bulut::Kayit) -> SvcResp {
        use kilitx_common::bulut::{aad, key_from_secret};
        if !matches!(kind, "komut" | "islem") {
            return SvcResp::Error(tr!("Geçersiz kayıt türü").into());
        }
        let Ok(no) = rec.k.parse::<u64>() else { return SvcResp::Error(tr!("Anahtar numarası yok").into()) };
        let Some(k) = self.store.keys.iter().find(|k| k.id == no) else {
            return SvcResp::Error(tr!("Bilinmeyen mobil anahtar (#{no})", no = no));
        };
        let Some(admin) = self.store.allowed(k) else {
            return SvcResp::Error(tr!("{ogretmen} anahtarı yönetim panelinde silinmiş (#{no})", ogretmen = k.teacher, no = no));
        };
        match rec.open_bytes(&key_from_secret(&k.secret), &aad(kind, sid, id)) {
            Ok(plain) => SvcResp::CloudOpened { key: no, teacher: k.teacher.clone(), admin, plain },
            Err(e) => SvcResp::Error(tr!("Kayıt doğrulanamadı: {hata}", hata = e)),
        }
    }

    /// Panelin otomatik giriş paketi: yalnızca bekleyen (tek kullanımlık) teklife ve sabitlenmiş panelin
    /// imzasıyla kabul edilir. Panel burada ilk kez sabitlenmez.
    fn otomatik_panel(&mut self, sealed: &SealedKeys) -> Result<kilitx_common::otomatik_giris::Ayar, String> {
        let p = self.pending_otomatik.take().ok_or(tr!("Bekleyen otomatik giriş teklifi yok"))?;
        if self.panel_pub.is_none() {
            return Err(tr!("Bu bilgisayar henüz bir yönetim paneline bağlanmamış (panel anahtarı yok); otomatik giriş uzaktan ayarlanamaz.").into());
        }
        check_panel(self.panel_pub.as_deref(), &p.eph_pub, sealed)?;
        let plain = sign::open(p, &sealed.eph_pub, &sealed.data)?;
        serde_json::from_slice(&plain).map_err(|e| e.to_string())
    }

    /// Telefonun otomatik giriş komutu: geçerli bir yönetici anahtarından, yeni, bu bilgisayara ve daha önce
    /// uygulanmamış olmalı. Dönen: (ayar, gönderen öğretmen).
    fn otomatik_bulut(&mut self, sid: &str, id: &str, rec: &kilitx_common::bulut::Kayit, now: i64) -> Result<(kilitx_common::otomatik_giris::Ayar, String), String> {
        match self.yonetici_komutu(sid, id, rec, now)? {
            (kilitx_common::bulut::Komut::OtomatikGiris { ayar, .. }, teacher) => Ok((ayar, teacher)),
            _ => Err(tr!("Kayıt bir otomatik giriş komutu değil").into()),
        }
    }

    /// Telefonun uygulama kaldırma komutu (bkz. [`Self::otomatik_bulut`]). Dönen: (uygulama adları, gönderen).
    fn uygulama_bulut(&mut self, sid: &str, id: &str, rec: &kilitx_common::bulut::Kayit, now: i64) -> Result<(Vec<String>, String), String> {
        match self.yonetici_komutu(sid, id, rec, now)? {
            (kilitx_common::bulut::Komut::UygulamaKaldir { uygulamalar, .. }, _) if uygulamalar.is_empty() || uygulamalar.len() > 100 => {
                Err(tr!("Geçersiz uygulama listesi").into())
            }
            (kilitx_common::bulut::Komut::UygulamaKaldir { uygulamalar, .. }, teacher) => Ok((uygulamalar, teacher)),
            _ => Err(tr!("Kayıt bir uygulama kaldırma komutu değil").into()),
        }
    }

    /// Telefonun yalnızca yöneticilere açık, bilgisayar listesi taşıyan komutu: geçerli bir yönetici
    /// anahtarından, yeni, bu bilgisayara ve daha önce uygulanmamış olmalı. Dönen: (komut, gönderen öğretmen).
    fn yonetici_komutu(&mut self, sid: &str, id: &str, rec: &kilitx_common::bulut::Kayit, now: i64) -> Result<(kilitx_common::bulut::Komut, String), String> {
        use kilitx_common::bulut::{id_time_ms, Istek, Komut, COMMAND_WINDOW_SECS};
        if self.otomatik_used.contains(id) {
            return Err(tr!("Bu komut zaten uygulandı").into());
        }
        let (teacher, admin, plain) = match self.cloud_open(sid, "komut", id, rec) {
            SvcResp::CloudOpened { teacher, admin, plain, .. } => (teacher, admin, plain),
            SvcResp::Error(e) => return Err(e),
            _ => return Err(tr!("Kayıt doğrulanamadı").into()),
        };
        if !admin {
            return Err(tr!("{ogretmen}: bu işlemi yalnızca yönetici anahtarı yapabilir", ogretmen = teacher));
        }
        let istek: Istek = serde_json::from_slice(&plain).map_err(|e| e.to_string())?;
        let fresh = id_time_ms(id).is_some_and(|t| (now * 1000 - t).abs() <= COMMAND_WINDOW_SECS * 1000);
        if !fresh || (now - istek.t).abs() > COMMAND_WINDOW_SECS {
            return Err(tr!("Komutun süresi geçmiş").into());
        }
        let bilgisayarlar = match &istek.komut {
            Komut::OtomatikGiris { bilgisayarlar, .. } | Komut::UygulamaKaldir { bilgisayarlar, .. } => bilgisayarlar,
            _ => return Err(tr!("Bu komut servise gönderilemez").into()),
        };
        let me = machine_id(&self.dir).ok_or(tr!("Bilgisayarın kimliği bilinmiyor"))?;
        if !bilgisayarlar.iter().any(|b| *b == me) {
            return Err(tr!("Komut bu bilgisayara değil").into());
        }
        self.otomatik_used.insert(id.to_string());
        Ok((istek.komut, teacher))
    }
}

/// Bilgisayarın ortak kaydındaki kimlik (bkz. [`Machine`]).
fn machine_id(dir: &Path) -> Option<String> {
    fs::read(dir.join("bilgisayar.json")).ok().and_then(|b| serde_json::from_slice::<Machine>(&b).ok()).filter(Machine::valid).map(|m| m.id)
}

/// Doğrulanmış otomatik giriş ayarını uygular, durumu yeniler. `kim`: isteyen (günlük için).
fn otomatik_uygula(state: &StateRef, ayar: Result<kilitx_common::otomatik_giris::Ayar, String>, kim: String) -> SvcResp {
    let result = ayar.and_then(|a| {
        let r = crate::otomatik_giris::uygula(&a);
        match &r {
            Ok(m) => eprintln!("[kilitx-servis] Otomatik giriş ({kim}): {m}"),
            Err(e) => eprintln!("[kilitx-servis] Otomatik giriş ayarlanamadı ({kim}): {e}"),
        }
        r
    });
    lock(state).otomatik = crate::otomatik_giris::durum();
    match result {
        Ok(message) => SvcResp::Done { ok: true, message, restart_agent: false },
        Err(e) => SvcResp::Done { ok: false, message: tr!("Otomatik giriş ayarlanamadı: {hata}", hata = e), restart_agent: false },
    }
}

pub fn run() {
    // Güncellemeden sonra eski servis birkaç saniye daha portu tutabilir.
    let mut listener = None;
    for _ in 0..90 {
        match TcpListener::bind(("127.0.0.1", SERVICE_PORT)) {
            Ok(l) => {
                listener = Some(l);
                break;
            }
            Err(_) => thread::sleep(Duration::from_secs(1)),
        }
    }
    let Some(listener) = listener else {
        eprintln!("[kilitx-servis] {SERVICE_PORT} portu kullanımda (servis zaten çalışıyor olabilir).");
        std::process::exit(1);
    };

    // Port alındı: eski sürümün servisi durdu, klasörü güvenle taşınabilir.
    adopt_old_dirs();
    let dir = service_dir();
    if let Err(e) = prepare_dir(&dir) {
        eprintln!("[kilitx-servis] {e}");
        std::process::exit(1);
    }
    let id = match load_identity(&dir) {
        Ok(id) => id,
        Err(e) => {
            eprintln!("[kilitx-servis] {e}");
            std::process::exit(1);
        }
    };
    let store = load_store(&dir);
    let panel_pub = load_panel_pub(&dir);

    #[cfg(windows)]
    {
        win::after_update(&dir);
        win::cover_background_sessions();
        win::guard();
        thread::spawn(|| loop {
            crate::otomatik_giris::keep();
            thread::sleep(Duration::from_secs(20));
        });
    }

    eprintln!("[kilitx-servis] {VERSION} çalışıyor, {} mobil anahtar", store.keys.len());

    crate::servis_drive::start(dir.clone());
    crate::uyandirma::start_service();
    let state: StateRef = Arc::new(Mutex::new(State {
        dir,
        id,
        pending: None,
        pending_drive: None,
        pending_otomatik: None,
        store,
        panel_pub,
        fails: Vec::new(),
        used: HashSet::new(),
        updating: false,
        eklentiler: crate::servis_eklenti::kurulular(),
        otomatik: crate::otomatik_giris::durum(),
        otomatik_used: HashSet::new(),
        uygulamalar: None,
        terminal_used: HashSet::new(),
        terminal_calisan: Default::default(),
    }));
    {
        // Uygulama listesi (Linux'ta paket sorguları birkaç saniye sürebilir): açılışı geciktirmesin.
        let state = state.clone();
        thread::spawn(move || loop {
            let list = crate::uygulama::liste();
            lock(&state).uygulamalar = Some(list);
            thread::sleep(Duration::from_secs(600));
        });
    }
    {
        let state = state.clone();
        thread::spawn(move || loop {
            thread::sleep(Duration::from_secs(120));
            let k = crate::servis_eklenti::kurulular();
            let o = crate::otomatik_giris::durum();
            let mut s = lock(&state);
            s.eklentiler = k;
            s.otomatik = o;
        });
    }
    for stream in listener.incoming().flatten() {
        let state = state.clone();
        thread::spawn(move || handle(state, stream));
    }
}

fn handle(state: StateRef, mut stream: TcpStream) {
    if !stream.peer_addr().is_ok_and(|a| a.ip().is_loopback()) {
        return;
    }
    let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
    let Ok(req) = read_frame::<_, SvcReq>(&mut stream) else { return };
    let resp = match req {
        SvcReq::Status => {
            let s = lock(&state);
            SvcResp::Status {
                version: VERSION.into(),
                mobile_rev: s.store.rev.clone(),
                mobile_keys: s.store.keys.len(),
                usb: s.store.usb.clone(),
                drive_rev: crate::servis_drive::account_rev(&s.dir),
                service_pub: s.id.public(),
                wake: crate::uyandirma::status(),
                eklentiler: Some(s.eklentiler.clone()),
                otomatik_giris: Some(s.otomatik.clone()),
                uygulamalar: s.uygulamalar.clone(),
                terminal: Some(kilitx_common::terminal::bilgi()),
                yerel_kurulum: true,
            }
        }
        SvcReq::Terminal { komut, sig } => {
            let _ = stream.set_read_timeout(None);
            run_terminal(&state, &mut stream, &komut, &sig);
            return;
        }
        SvcReq::TerminalDurdur { no } => {
            if let Some(f) = lock(&state).terminal_calisan.get(&no) {
                f.store(true, std::sync::atomic::Ordering::Relaxed);
            }
            SvcResp::Ok
        }
        SvcReq::UygulamaKaldir { komut, sig } => {
            let _ = stream.set_read_timeout(None);
            let checked = {
                let s = lock(&state);
                kilitx_common::uygulama::komut_dogrula(s.panel_pub.as_deref(), &s.id.public(), &komut, totp::unix_now(), &sig)
            };
            let (ok, message) = match checked {
                Ok(()) => run_kaldir(&state, &mut stream, &komut.uygulamalar, tr!("yönetim paneli").into()),
                Err(e) => {
                    eprintln!("[kilitx-servis] Uygulama kaldırma reddedildi: {e}");
                    (false, e)
                }
            };
            let _ = write_frame(&mut stream, &SvcResp::Done { ok, message, restart_agent: false });
            return;
        }
        SvcReq::UygulamaKaldirBulut { sid, id, rec } => {
            let _ = stream.set_read_timeout(None);
            let opened = lock(&state).uygulama_bulut(&sid, &id, &rec, totp::unix_now());
            let (ok, message) = match opened {
                Ok((adlar, teacher)) => run_kaldir(&state, &mut stream, &adlar, tr!("{ogretmen} (telefon)", ogretmen = teacher)),
                Err(e) => {
                    eprintln!("[kilitx-servis] Uygulama kaldırma reddedildi: {e}");
                    (false, e)
                }
            };
            let _ = write_frame(&mut stream, &SvcResp::Done { ok, message, restart_agent: false });
            return;
        }
        SvcReq::OtomatikGirisTeklif => {
            let mut s = lock(&state);
            match sign::make_offer(&s.id) {
                Ok((pending, sig)) => {
                    let offer = MobileOffer { service_pub: s.id.public(), eph_pub: pending.eph_pub.clone(), sig, rev: String::new() };
                    s.pending_otomatik = Some(pending);
                    SvcResp::Offer(offer)
                }
                Err(e) => SvcResp::Error(e),
            }
        }
        SvcReq::OtomatikGiris(sealed) => {
            let ayar = lock(&state).otomatik_panel(&sealed);
            otomatik_uygula(&state, ayar, tr!("yönetim paneli").into())
        }
        SvcReq::OtomatikGirisBulut { sid, id, rec } => {
            let opened = lock(&state).otomatik_bulut(&sid, &id, &rec, totp::unix_now());
            match opened {
                Ok((ayar, teacher)) => otomatik_uygula(&state, Ok(ayar), tr!("{ogretmen} (telefon)", ogretmen = teacher)),
                Err(e) => otomatik_uygula(&state, Err(e), String::new()),
            }
        }
        SvcReq::MobileOffer => {
            let mut s = lock(&state);
            match sign::make_offer(&s.id) {
                Ok((pending, sig)) => {
                    let offer = MobileOffer { service_pub: s.id.public(), eph_pub: pending.eph_pub.clone(), sig, rev: s.store.rev.clone() };
                    s.pending = Some(pending);
                    SvcResp::Offer(offer)
                }
                Err(e) => SvcResp::Error(e),
            }
        }
        SvcReq::MobileInstall(sealed) => {
            let mut s = lock(&state);
            match s.pending.take() {
                None => SvcResp::Error(tr!("Bekleyen anahtar teklifi yok").into()),
                Some(p) => {
                    let checked = check_panel(s.panel_pub.as_deref(), &p.eph_pub, &sealed);
                    match checked.and_then(|pin| {
                        sign::open(p, &sealed.eph_pub, &sealed.data)
                            .and_then(|plain| serde_json::from_slice::<Vec<MobileSecret>>(&plain).map_err(|e| e.to_string()))
                            .map(|keys| (pin, keys))
                    }) {
                        Ok((pin, keys)) => {
                            if let Some(pin) = pin {
                                match save_panel_pub(&s.dir, &pin) {
                                    Ok(()) => s.panel_pub = Some(pin),
                                    Err(e) => eprintln!("[kilitx-servis] {e}"),
                                }
                            }
                            let cloud_t = s.store.cloud_t;
                            s.store = Store { rev: sealed.rev, keys, usb: sealed.usb, cloud_t, cloud_keys: None };
                            s.used.clear();
                            s.save_store();
                            SvcResp::Ok
                        }
                        Err(e) => {
                            eprintln!("[kilitx-servis] {e}");
                            SvcResp::Error(e)
                        }
                    }
                }
            }
        }
        SvcReq::MobileVerify { code } => lock(&state).verify(&code),
        SvcReq::Uninstall { unix, sig } => {
            let s = lock(&state);
            match sign::check_uninstall(s.panel_pub.as_deref(), &s.id.public(), unix, totp::unix_now(), &sig).and_then(|()| uninstall()) {
                Ok(()) => {
                    eprintln!("[kilitx-servis] Yönetim panelinin isteğiyle KilitX kaldırılıyor");
                    SvcResp::Ok
                }
                Err(e) => {
                    eprintln!("[kilitx-servis] Kaldırma reddedildi: {e}");
                    SvcResp::Error(e)
                }
            }
        }
        SvcReq::CloudOpen { sid, kind, id, rec } => lock(&state).cloud_open(&sid, &kind, &id, &rec),
        SvcReq::CloudKeys { sid, list } => lock(&state).cloud_keys(&sid, &list),
        SvcReq::Machine { own, update } => {
            let s = lock(&state);
            machine(&s.dir, own, update).map_or_else(SvcResp::Error, SvcResp::Machine)
        }
        SvcReq::DriveOffer => {
            let mut s = lock(&state);
            match sign::make_offer(&s.id) {
                Ok((pending, sig)) => {
                    let rev = crate::servis_drive::account_rev(&s.dir);
                    let offer = MobileOffer { service_pub: s.id.public(), eph_pub: pending.eph_pub.clone(), sig, rev };
                    s.pending_drive = Some(pending);
                    SvcResp::Offer(offer)
                }
                Err(e) => SvcResp::Error(e),
            }
        }
        SvcReq::DriveInstall(sealed) => {
            let mut s = lock(&state);
            match s.pending_drive.take() {
                None => SvcResp::Error(tr!("Bekleyen Drive teklifi yok").into()),
                Some(p) => {
                    let checked = check_panel(s.panel_pub.as_deref(), &p.eph_pub, &sealed);
                    let opened = checked.and_then(|pin| {
                        sign::open(p, &sealed.eph_pub, &sealed.data)
                            .and_then(|plain| serde_json::from_slice::<DirectDrive>(&plain).map_err(|e| e.to_string()))
                            .map(|d| (pin, d))
                    });
                    match opened {
                        Ok((pin, drive)) => {
                            if let Some(pin) = pin {
                                match save_panel_pub(&s.dir, &pin) {
                                    Ok(()) => s.panel_pub = Some(pin),
                                    Err(e) => eprintln!("[kilitx-servis] {e}"),
                                }
                            }
                            let acc = crate::servis_drive::Account { rev: sealed.rev, drive };
                            match crate::servis_drive::save_account(&s.dir, &acc) {
                                Ok(()) => SvcResp::Ok,
                                Err(e) => SvcResp::Error(tr!("Drive hesabı kaydedilemedi: {hata}", hata = e)),
                            }
                        }
                        Err(e) => {
                            eprintln!("[kilitx-servis] {e}");
                            SvcResp::Error(e)
                        }
                    }
                }
            }
        }
        SvcReq::Reload => {
            let mut s = lock(&state);
            s.store = load_store(&s.dir);
            s.panel_pub = load_panel_pub(&s.dir);
            s.used.clear();
            SvcResp::Ok
        }
        SvcReq::Eklenti { server, secret, komut, sig } => {
            let _ = stream.set_read_timeout(None);
            let (ok, message) = run_eklenti(&state, &mut stream, &server, &secret, &komut, &sig);
            let _ = write_frame(&mut stream, &SvcResp::Done { ok, message, restart_agent: false });
            return;
        }
        SvcReq::YerelEklenti { server, secret, komut, sig } => {
            let _ = stream.set_read_timeout(None);
            let (ok, message) = run_yerel_eklenti(&state, &mut stream, &server, &secret, &komut, &sig);
            let _ = write_frame(&mut stream, &SvcResp::Done { ok, message, restart_agent: false });
            return;
        }
        SvcReq::Update { server, secret, version } => {
            let _ = stream.set_read_timeout(None);
            let (ok, message, restart_agent) = run_update(&state, &mut stream, &server, &secret, &version);
            let _ = write_frame(&mut stream, &SvcResp::Done { ok, message, restart_agent });
            if ok && restart_agent {
                // Linux: yeni paket kuruldu; servis çıkar, systemd yeni sürümle yeniden başlatır.
                thread::sleep(Duration::from_secs(2));
                std::process::exit(0);
            }
            return;
        }
    };
    let _ = write_frame(&mut stream, &resp);
}

fn file_sha256(path: &Path) -> Result<String, String> {
    fs::read(path).map(|b| kilitx_common::crypto::sha256_hex(&b)).map_err(|e| e.to_string())
}

/// İndirilen sürümü doğrular: imzalı SHA-256 listesi + dosyanın özeti.
pub fn verify_download(sums: &[u8], sig: &[u8], file_name: &str, file: &Path) -> Result<(), String> {
    if !sign::verify_release(sums, sig) {
        return Err(tr!("İmza geçersiz: dosyalar resmi bir KilitX sürümüne ait değil.").into());
    }
    let list = String::from_utf8_lossy(sums);
    let want = release::sum_for(&list, file_name).ok_or_else(|| tr!("{dosya} imzalı listede yok.", dosya = file_name))?;
    let got = file_sha256(file)?;
    if got != want {
        return Err(tr!("{dosya} bozuk ya da değiştirilmiş (SHA-256 uyuşmuyor).", dosya = file_name));
    }
    Ok(())
}

fn run_update(state: &StateRef, stream: &mut TcpStream, server: &str, secret: &str, version: &str) -> (bool, String, bool) {
    if !release::is_newer(version, VERSION) {
        return (false, tr!("Bu bilgisayarda zaten {surum} sürümü var.", surum = VERSION), false);
    }
    let Some(files) = release::client_files(version, &release::platform()) else {
        return (false, tr!("{platform} için uzaktan güncelleme yok.", platform = release::platform()), false);
    };
    let dir = {
        let mut s = lock(state);
        if s.updating {
            return (false, tr!("Bir güncelleme zaten sürüyor.").into(), false);
        }
        s.updating = true;
        s.dir.join("indirilen")
    };
    let mut progress = |m: String| {
        let _ = write_frame(stream, &SvcResp::Progress(m));
    };
    let result = (|| -> Result<(String, bool), String> {
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        for name in [files.sums.clone(), files.sig(), files.file.clone()] {
            progress(tr!("İndiriliyor: {dosya}", dosya = name));
            transfer::fetch_file(server, SERVER_FILE_PORT, secret, UPDATE_FETCH_FOLDER, &name, &dir.join(&name))
                .map_err(|e| tr!("{dosya} indirilemedi: {hata}", dosya = name, hata = e))?;
        }
        let sums = fs::read(dir.join(&files.sums)).map_err(|e| e.to_string())?;
        let sig = fs::read(dir.join(files.sig())).map_err(|e| e.to_string())?;
        let file = dir.join(&files.file);
        verify_download(&sums, &sig, &files.file, &file)?;
        progress(tr!("İmza doğrulandı, {surum} kuruluyor…", surum = version));
        install(&dir, &file, version)
    })();
    lock(state).updating = false;
    match result {
        Ok((message, restart)) => (true, message, restart),
        Err(e) => (false, e, false),
    }
}


/// Panelin imzaladığı eklenti komutunu doğrular ve uygular. Dönen: (başarılı, mesaj)
fn run_eklenti(state: &StateRef, stream: &mut TcpStream, server: &str, secret: &str, komut: &eklenti::Komut, sig: &[u8]) -> (bool, String) {
    let (e, dir) = {
        let mut s = lock(state);
        let e = match eklenti::komut_dogrula(s.panel_pub.as_deref(), &s.id.public(), komut, totp::unix_now(), sig) {
            Ok(e) => e,
            Err(e) => {
                eprintln!("[kilitx-servis] Eklenti komutu reddedildi: {e}");
                return (false, e);
            }
        };
        if s.updating {
            return (false, tr!("Bir kurulum zaten sürüyor.").into());
        }
        s.updating = true;
        (e, s.dir.join("eklenti-indirilen"))
    };
    let mut progress = |m: String| {
        let _ = write_frame(stream, &SvcResp::Progress(m));
    };
    let sonuc = crate::servis_eklenti::uygula(e, &komut.islem, server, secret, &dir, &mut progress);
    let kurulular = crate::servis_eklenti::kurulular();
    {
        let mut s = lock(state);
        s.updating = false;
        s.eklentiler = kurulular;
    }
    match sonuc {
        Ok(m) => {
            eprintln!("[kilitx-servis] {m}");
            (true, m)
        }
        Err(m) => (false, m),
    }
}

/// Panelin imzaladığı, eklenti klasörüne kurma / silme komutunu doğrular ve uygular. Dönen: (başarılı, mesaj)
fn run_yerel_eklenti(state: &StateRef, stream: &mut TcpStream, server: &str, secret: &str, komut: &YerelKomut, sig: &[u8]) -> (bool, String) {
    let dir = {
        let mut s = lock(state);
        if let Err(e) = yerel_eklenti::komut_dogrula(s.panel_pub.as_deref(), &s.id.public(), komut, totp::unix_now(), sig) {
            eprintln!("[kilitx-servis] Eklenti komutu reddedildi: {e}");
            return (false, e);
        }
        if s.updating {
            return (false, tr!("Bir kurulum zaten sürüyor.").into());
        }
        s.updating = true;
        s.dir.join("yerel-eklenti-indirilen")
    };
    let mut progress = |m: String| {
        let _ = write_frame(stream, &SvcResp::Progress(m));
    };
    let kok = crate::eklentiler::kok();
    let sonuc = crate::eklentiler::uzaktan(komut, (server, SERVER_FILE_PORT, secret), &dir, &kok, &mut progress);
    lock(state).updating = false;
    match sonuc {
        Ok(m) => {
            eprintln!("[kilitx-servis] {m}");
            (true, m)
        }
        Err(m) => (false, m),
    }
}

/// En fazla bu kadar terminal komutu aynı anda çalışır.
const EN_FAZLA_TERMINAL: usize = 4;

/// Panelin imzaladığı terminal komutunu doğrular, çalıştırır ve çıktıyı akıtır.
fn run_terminal(state: &StateRef, stream: &mut TcpStream, komut: &kilitx_common::terminal::TerminalKomut, sig: &[u8]) {
    let flag = {
        let mut s = lock(state);
        let checked = kilitx_common::terminal::komut_dogrula(s.panel_pub.as_deref(), &s.id.public(), komut, totp::unix_now(), sig).and_then(|()| {
            if s.terminal_used.contains(&komut.no) {
                Err(tr!("Bu terminal komutu zaten çalıştırıldı").to_string())
            } else if s.terminal_calisan.len() >= EN_FAZLA_TERMINAL {
                Err(tr!("Aynı anda en fazla {n} terminal komutu çalışabilir", n = EN_FAZLA_TERMINAL))
            } else {
                Ok(())
            }
        });
        if let Err(e) = checked {
            eprintln!("[kilitx-servis] Terminal komutu reddedildi: {e}");
            let _ = write_frame(stream, &SvcResp::Error(e));
            return;
        }
        // Komutlar süreleri dolunca zaten geçersizdir: liste sınırsız büyümesin.
        if s.terminal_used.len() > 10_000 {
            s.terminal_used.clear();
        }
        s.terminal_used.insert(komut.no.clone());
        let f = Arc::new(std::sync::atomic::AtomicBool::new(false));
        s.terminal_calisan.insert(komut.no.clone(), f.clone());
        f
    };
    eprintln!("[kilitx-servis] Terminal (yönetim paneli): {}", komut.satir.lines().next().unwrap_or("").chars().take(200).collect::<String>());
    let (kod, klasor) = crate::terminal::calistir(komut, &flag, &mut |m| {
        let _ = write_frame(stream, &SvcResp::Progress(m));
    });
    lock(state).terminal_calisan.remove(&komut.no);
    let _ = write_frame(stream, &SvcResp::TerminalBitti { kod, klasor });
}

/// Doğrulanmış kaldırma isteğini uygular (aynı anda tek kurulum/kaldırma), listeyi yeniler. `kim`: isteyen (günlük için).
fn run_kaldir(state: &StateRef, stream: &mut TcpStream, adlar: &[String], kim: String) -> (bool, String) {
    {
        let mut s = lock(state);
        if s.updating {
            return (false, tr!("Bir kurulum zaten sürüyor.").into());
        }
        s.updating = true;
    }
    let mut progress = |m: String| {
        let _ = write_frame(stream, &SvcResp::Progress(m));
    };
    let (ok, message) = crate::uygulama::kaldir(adlar, &mut progress);
    eprintln!("[kilitx-servis] Uygulama kaldırma ({kim}): {message}");
    let list = crate::uygulama::liste();
    {
        let mut s = lock(state);
        s.updating = false;
        s.uygulamalar = Some(list);
    }
    (ok, message)
}

/// Doğrulanmış dosyayı kurar. Dönen: (mesaj, ajan yeniden başlamalı)
#[cfg(not(windows))]
fn install(_dir: &Path, file: &Path, version: &str) -> Result<(String, bool), String> {
    use std::process::Command;
    let out = Command::new("apt-get")
        .args(["install", "-y", "-o", "Dpkg::Options::=--force-confdef", "-o", "Dpkg::Options::=--force-confold"])
        .arg(file)
        .env("DEBIAN_FRONTEND", "noninteractive")
        // Paket betikleri bu servisi kurulum sırasında yeniden başlatmasın (kurulumu bu servis yürütüyor).
        .env("KILITX_SERVIS", "1")
        .output()
        .or_else(|_| Command::new("dpkg").arg("-i").arg(file).env("KILITX_SERVIS", "1").output())
        .map_err(|e| tr!("Paket yöneticisi çalıştırılamadı: {hata}", hata = e))?;
    if !out.status.success() {
        let text = String::from_utf8_lossy(&out.stderr);
        let tail: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).rev().take(4).collect();
        return Err(tr!("Kurulum başarısız: {hata}", hata = tail.into_iter().rev().collect::<Vec<_>>().join(" / ")));
    }
    Ok((tr!("{surum} sürümü kuruldu.", surum = version), true))
}

/// KilitX istemcisini kaldırır (panelin imzalı isteğiyle). Kaldırma bu servisi de durdurduğu için
/// servisten bağımsız bir süreçte, birkaç saniye sonra başlar; yanıt önce panele ulaşsın.
#[cfg(not(windows))]
fn uninstall() -> Result<(), String> {
    use std::process::{Command, Stdio};
    // lab-istemci: 1.24 ve öncesinden güncellenmiş bilgisayarda paketin adı (ya da ondan kalan kayıt).
    let status = |name: &str| {
        let out = Command::new("dpkg-query").args(["-W", "-f=${Status}", name]).output();
        out.map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default()
    };
    let found = ["kilitx-istemci", "lab-istemci"].map(|n| (n, status(n)));
    let script = if found.iter().any(|(_, s)| s.contains("ok installed")) {
        let names: Vec<&str> =
            found.iter().filter(|(_, s)| s.contains("ok installed") || s.contains("ok config-files")).map(|(n, _)| *n).collect();
        let names = names.join(" ");
        format!("sleep 3; DEBIAN_FRONTEND=noninteractive apt-get purge -y {names} || dpkg --purge {names}")
    } else {
        // kur.sh ile kurulmuş: paketteki kaldir.sh'nin adımları
        let path = Path::new("/var/tmp/kilitx-kaldir.sh");
        fs::write(path, kilitx_common::kurulum::linux_uninstall_script()).map_err(|e| tr!("Kaldırma betiği yazılamadı: {hata}", hata = e))?;
        format!("sleep 3; sh {0}; rm -f {0}", path.display())
    };
    // systemd-run: servis durdurulunca kaldırma işlemi de sonlanmasın (servisin cgroup'u dışında çalışır).
    let ok = Command::new("systemd-run")
        .args(["--collect", "--unit=kilitx-kaldir", "/bin/sh", "-c", &script])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success());
    if ok {
        return Ok(());
    }
    Command::new("setsid")
        .args(["/bin/sh", "-c", &script])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(|_| ())
        .map_err(|e| tr!("Kaldırma başlatılamadı: {hata}", hata = e))
}

#[cfg(windows)]
fn uninstall() -> Result<(), String> {
    win::run_uninstall()
}

#[cfg(windows)]
fn install(dir: &Path, file: &Path, version: &str) -> Result<(String, bool), String> {
    win::run_installer(dir, file, version)?;
    Ok((tr!("{surum} kurulumu başladı; bilgisayar kısa süre içinde yeni sürümle yeniden bağlanacak.", surum = version), false))
}

/// Windows: zamanlanmış görev kaydı (kurulum programı çağırır).
pub fn install_task() {
    #[cfg(windows)]
    {
        match win::install_task() {
            Ok(()) => println!("{}", tr!("KilitX servisi kuruldu ve başlatıldı.")),
            Err(e) => {
                eprintln!("{}", tr!("KilitX servisi kurulamadı: {hata}", hata = e));
                std::process::exit(1);
            }
        }
    }
    #[cfg(not(windows))]
    println!("{}", tr!("Linux'ta servis paketle gelir: systemctl enable --now kilitx-servis"));
}

pub fn uninstall_task() {
    #[cfg(windows)]
    win::uninstall_task();
    #[cfg(not(windows))]
    println!("{}", tr!("Linux'ta servis paketle kaldırılır."));
}

#[cfg(windows)]
mod win {
    use super::*;
    use std::os::windows::process::CommandExt;
    use std::process::Command;
    use windows_sys::Win32::System::RemoteDesktop::{
        WTSActive, WTSDisconnected, WTSEnumerateSessionsW, WTSFreeMemory, WTSQueryUserToken, WTS_CONNECTSTATE_CLASS, WTS_SESSION_INFOW,
    };

    const TASK: &str = r"KilitX\Servis";
    /// 1.20 ve öncesinin görevi ve programı
    const OLD_TASK: &str = r"LabKilit\Servis";
    const OLD_EXE: &str = "lab-kilit-servis.exe";
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    const CREATE_BREAKAWAY_FROM_JOB: u32 = 0x0100_0000;
    const MARKER: &str = "guncelleme.json";

    #[derive(Serialize, Deserialize)]
    struct Marker {
        version: String,
        unix: i64,
    }

    fn xml_escape(s: &str) -> String {
        s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
    }

    /// Dakikalık tetik servisin bekçisidir: servis kapandıysa yeniden başlar, çalışıyorsa (IgnoreNew) bir şey
    /// yapmaz. Bu yüzden kurulum, dosyaları değiştirmeden önce görevi devre dışı bırakır; "servis-kur" yeniden açar.
    pub fn task_xml(exe: &Path) -> String {
        format!(
            r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <RegistrationInfo><Description>KilitX servisi: uzaktan güncelleme ve çevrimdışı mobil kod</Description></RegistrationInfo>
  <Triggers>
    <BootTrigger><Enabled>true</Enabled></BootTrigger>
    <TimeTrigger><Repetition><Interval>PT1M</Interval></Repetition><StartBoundary>2020-01-01T00:00:00</StartBoundary><Enabled>true</Enabled></TimeTrigger>
  </Triggers>
  <Principals><Principal id="Author"><UserId>S-1-5-18</UserId><RunLevel>HighestAvailable</RunLevel></Principal></Principals>
  <Settings>
    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
    <AllowHardTerminate>true</AllowHardTerminate>
    <StartWhenAvailable>true</StartWhenAvailable>
    <RunOnlyIfNetworkAvailable>false</RunOnlyIfNetworkAvailable>
    <IdleSettings><StopOnIdleEnd>false</StopOnIdleEnd><RestartOnIdle>false</RestartOnIdle></IdleSettings>
    <AllowStartOnDemand>true</AllowStartOnDemand>
    <Enabled>true</Enabled>
    <Hidden>false</Hidden>
    <RunOnlyIfIdle>false</RunOnlyIfIdle>
    <ExecutionTimeLimit>PT0S</ExecutionTimeLimit>
    <Priority>7</Priority>
    <RestartOnFailure><Interval>PT1M</Interval><Count>999</Count></RestartOnFailure>
  </Settings>
  <Actions Context="Author"><Exec><Command>"{}"</Command><Arguments>servis</Arguments></Exec></Actions>
</Task>
"#,
            xml_escape(&exe.to_string_lossy())
        )
    }

    fn schtasks(args: &[&str]) -> Result<(), String> {
        let out = Command::new("schtasks").args(args).creation_flags(CREATE_NO_WINDOW).output().map_err(|e| e.to_string())?;
        if out.status.success() {
            Ok(())
        } else {
            Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
        }
    }

    /// Eski adlı görevi ve servisi kaldırır: iki servis aynı portu ve anahtarları kullanmaya çalışmasın.
    fn remove_old_task() {
        // "/End" kullanılmaz: uzaktan güncellemede bu kurulumu eski görev başlatmış olabilir, onunla birlikte sonlanırdı.
        let _ = schtasks(&["/Delete", "/TN", OLD_TASK, "/F"]);
        crate::platform::hidden_status("taskkill", &["/f", "/im", OLD_EXE]);
    }

    pub fn install_task() -> Result<(), String> {
        remove_old_task();
        if !crate::guc::uykuyu_kapat() {
            eprintln!("[kilitx-servis] Uyku modu kapatılamadı");
        }
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        // schtasks /XML, UTF-16 (BOM'lu) dosya ister.
        let mut bytes = vec![0xff, 0xfe];
        for u in task_xml(&exe).encode_utf16() {
            bytes.extend_from_slice(&u.to_le_bytes());
        }
        let path = std::env::temp_dir().join("kilitx-servis.xml");
        fs::write(&path, bytes).map_err(|e| e.to_string())?;
        let res = schtasks(&["/Create", "/TN", TASK, "/XML", &path.to_string_lossy(), "/F"]);
        let _ = fs::remove_file(&path);
        res?;
        schtasks(&["/Run", "/TN", TASK])
    }

    pub fn uninstall_task() {
        let _ = schtasks(&["/End", "/TN", TASK]);
        let _ = schtasks(&["/Delete", "/TN", TASK, "/F"]);
        remove_old_task();
        crate::eklentiler::hepsini_durdur();
        let _ = fs::remove_dir_all(service_dir());
        // Taşınamamış eski klasör kaldıysa o da silinir.
        let _ = fs::remove_dir_all(service_dir());
    }

    pub fn run_installer(dir: &Path, file: &Path, version: &str) -> Result<(), String> {
        let marker = Marker { version: version.into(), unix: totp::unix_now() };
        fs::write(dir.parent().unwrap_or(dir).join(MARKER), serde_json::to_vec(&marker).unwrap_or_default())
            .map_err(|e| e.to_string())?;
        // Kurulum programı bu servisi ve istemciyi kapatır; servisle birlikte sonlanmasın diye
        // zamanlanmış görevin iş nesnesinden ayrılarak başlatılır.
        // Bileşenler açıkça verilir: kur.bat ile kurulmuş (kurulum kaydı olmayan) bilgisayarda
        // varsayılan "öğretmen" türü seçilmesin. Yönetim paneli de kuruluysa o da güncellenir.
        let with_panel = std::env::current_exe().ok().and_then(|e| e.parent().map(release::panel_installed_in)).unwrap_or(false);
        let components = if with_panel { "/COMPONENTS=istemci,yonetim" } else { "/COMPONENTS=istemci" };
        let args = ["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/SP-", components];
        Command::new(file)
            .args(args)
            .creation_flags(CREATE_NO_WINDOW | CREATE_BREAKAWAY_FROM_JOB)
            .spawn()
            .or_else(|_| Command::new(file).args(args).creation_flags(CREATE_NO_WINDOW).spawn())
            .map(|_| ())
            .map_err(|e| tr!("Kurulum programı başlatılamadı: {hata}", hata = e))
    }

    /// Uzaktan kaldırma: kurulum programıyla kurulduysa onun kaldırıcısı (Programlar listesinden de
    /// silinir), panelin kurulum paketiyle (kur.bat) kurulduysa kaldir.bat adımları çalışır.
    pub fn run_uninstall() -> Result<(), String> {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let dir = exe.parent().ok_or(tr!("Program klasörü bulunamadı"))?.to_path_buf();
        // Öğretmen bilgisayarında panel de kuruluysa kaldırıcı onu da siler: uzaktan yapılmaz.
        if release::panel_installed_in(&dir) {
            return Err(tr!("Bu bilgisayarda yönetim paneli de kurulu; uzaktan kaldırılmadı. Programlar listesinden kaldırın.").into());
        }
        let flags = CREATE_NO_WINDOW | CREATE_BREAKAWAY_FROM_JOB;
        let unins = dir.join("unins000.exe");
        let (prog, args): (PathBuf, Vec<String>) = if unins.is_file() {
            (unins, vec!["/VERYSILENT".into(), "/SUPPRESSMSGBOXES".into(), "/NORESTART".into()])
        } else {
            // kaldir.bat: yönetici denetimi ve "pause" satırları olmadan, bu klasör için.
            let script: String = kilitx_common::kurulum::windows_uninstall_script()
                .lines()
                .skip_while(|l| !l.starts_with("set \"HEDEF="))
                .skip(1)
                .filter(|l| l.trim() != "pause")
                .map(|l| format!("{l}\r\n"))
                .collect();
            let body = format!(
                "@echo off\r\nping -n 4 127.0.0.1 >nul\r\nset \"HEDEF={}\"\r\n{script}",
                dir.display()
            );
            let bat = std::env::temp_dir().join("kilitx-kaldir.bat");
            fs::write(&bat, body).map_err(|e| tr!("Kaldırma betiği yazılamadı: {hata}", hata = e))?;
            (PathBuf::from("cmd.exe"), vec!["/c".into(), bat.to_string_lossy().to_string()])
        };
        Command::new(&prog)
            .args(&args)
            .creation_flags(flags)
            .spawn()
            .or_else(|_| Command::new(&prog).args(&args).creation_flags(CREATE_NO_WINDOW).spawn())
            .map(|_| ())
            .map_err(|e| tr!("Kaldırma başlatılamadı: {hata}", hata = e))
    }

    /// Uzaktan güncellemeyle kurulduysa (işaret dosyası), kurulumun kapattığı istemciyi oturumdaki
    /// kullanıcı adına yeniden başlatır.
    pub fn after_update(dir: &Path) {
        let path = dir.join(MARKER);
        let Ok(bytes) = fs::read(&path) else { return };
        let _ = fs::remove_file(&path);
        let Ok(m) = serde_json::from_slice::<Marker>(&bytes) else { return };
        if (totp::unix_now() - m.unix).abs() > 30 * 60 {
            return;
        }
        let Some(exe) = std::env::current_exe().ok().and_then(|e| e.parent().map(|d| d.join("kilitx-istemci.exe"))) else { return };
        thread::spawn(move || {
            // Kurulum programının bitmesi için kısa bir bekleme.
            thread::sleep(Duration::from_secs(5));
            launch_in_sessions(&exe, WTSActive);
        });
    }

    /// Kurulum sırasında arka planda açık duran diğer kullanıcı oturumlarında ("Kullanıcı değiştir") istemciyi
    /// başlatır: otomatik başlatma kaydı onlarda ancak yeniden oturum açılınca işlerdi. İstemci, oturumu ekrana
    /// gelene kadar bekler; orada zaten çalışıyorsa ikincisi kendiliğinden kapanır.
    pub fn cover_background_sessions() {
        let Some(exe) = std::env::current_exe().ok().and_then(|e| e.parent().map(|d| d.join("kilitx-istemci.exe"))) else { return };
        thread::spawn(move || {
            // Kurulum, ayar dosyasını ve anahtarları servis başladıktan sonra yazar.
            thread::sleep(Duration::from_secs(15));
            launch_in_sessions(&exe, WTSDisconnected);
        });
    }

    /// Bekçi: ekrandaki oturumda istemci çalışmıyorsa başlatır.
    ///
    /// - Yeni açılan oturumda beklemeden başlatır: Windows otomatik başlatma kayıtlarını masaüstünden sonra
    ///   geciktirerek işler, otomatik girişte masaüstü o sürede kilitsiz kalırdı. Kayıttan başlayan ikinci
    ///   istemci kendiliğinden kapanır.
    /// - Kapatılan (Görev Yöneticisi, taskkill) ya da çöken istemciyi yeniden başlatır.
    ///
    /// Servis başlarken zaten açık olan oturuma, orada bir istemci görülene kadar karışılmaz: kurulumu yapan
    /// kişinin ekranı kurulum biter bitmez kilitlenmesin.
    pub fn guard() {
        use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};
        const ARA: Duration = Duration::from_secs(10);
        // Masaüstü de yoksa oturum kapanıyor olabilir: kapanan oturumda program başlatılmaz.
        const MASAUSTU_YOK: Duration = Duration::from_secs(30);

        let Some(exe) = std::env::current_exe().ok().and_then(|e| e.parent().map(|d| d.join("kilitx-istemci.exe"))) else { return };
        let mut muaf: HashSet<u32> = if System::uptime() > 5 * 60 {
            sessions(WTSActive).into_iter().chain(sessions(WTSDisconnected)).collect()
        } else {
            HashSet::new()
        };
        thread::spawn(move || {
            let kind = ProcessRefreshKind::nothing().with_exe(UpdateKind::OnlyIfNotSet).with_cmd(UpdateKind::OnlyIfNotSet);
            let mut sys = System::new();
            // Masaüstü ya da istemci bir kez görüldüyse kullanıcının profili hazırdır.
            let mut hazir: HashSet<u32> = HashSet::new();
            let mut son: std::collections::HashMap<u32, Instant> = Default::default();
            let mut masaustu_son: std::collections::HashMap<u32, Instant> = Default::default();
            loop {
                let ekranda = sessions(WTSActive);
                let acik: HashSet<u32> = ekranda.iter().copied().chain(sessions(WTSDisconnected)).collect();
                hazir.retain(|id| acik.contains(id));
                muaf.retain(|id| acik.contains(id));
                son.retain(|id, _| acik.contains(id));
                masaustu_son.retain(|id, _| acik.contains(id));
                sys.refresh_processes_specifics(ProcessesToUpdate::All, true, kind);
                for id in &ekranda {
                    let mut ajan = false;
                    let mut masaustu = false;
                    for p in sys.processes().values().filter(|p| p.session_id().is_some_and(|s| s.as_u32() == *id)) {
                        masaustu |= p.name().eq_ignore_ascii_case("explorer.exe");
                        ajan |= p.exe().is_some_and(|e| e.as_os_str().eq_ignore_ascii_case(exe.as_os_str())) && crate::bekci::ajan_mi(p.cmd());
                    }
                    if ajan {
                        muaf.remove(id);
                    }
                    if ajan || masaustu {
                        hazir.insert(*id);
                        masaustu_son.insert(*id, Instant::now());
                    }
                    if ajan || muaf.contains(id) || !hazir.contains(id) || son.get(id).is_some_and(|t| t.elapsed() < ARA) {
                        continue;
                    }
                    if !masaustu && masaustu_son.get(id).is_some_and(|t| t.elapsed() < MASAUSTU_YOK) {
                        continue;
                    }
                    son.insert(*id, Instant::now());
                    match launch_in_session(&exe, *id) {
                        Ok(()) => eprintln!("[kilitx-servis] İstemci çalışmıyordu, başlatıldı (oturum {id})"),
                        Err(e) => eprintln!("[kilitx-servis] İstemci başlatılamadı (oturum {id}): {e}"),
                    }
                }
                // Yeni oturumun masaüstü beklenirken daha sık bakılır.
                let bekleyen = ekranda.iter().any(|id| !hazir.contains(id));
                thread::sleep(Duration::from_secs(if bekleyen { 1 } else { 3 }));
            }
        });
    }

    /// Programı, durumu `state` olan tüm kullanıcı oturumlarında başlatır.
    fn launch_in_sessions(exe: &Path, state: WTS_CONNECTSTATE_CLASS) {
        for id in sessions(state) {
            match launch_in_session(exe, id) {
                Ok(()) => eprintln!("[kilitx-servis] İstemci başlatıldı (oturum {id})"),
                Err(e) => eprintln!("[kilitx-servis] İstemci başlatılamadı (oturum {id}): {e}"),
            }
        }
    }

    /// Verilen durumdaki oturumlar (servislerin 0 numaralı oturumu hariç).
    fn sessions(state: WTS_CONNECTSTATE_CLASS) -> Vec<u32> {
        let mut list: *mut WTS_SESSION_INFOW = std::ptr::null_mut();
        let mut n = 0u32;
        unsafe {
            if WTSEnumerateSessionsW(std::ptr::null_mut(), 0, 1, &mut list, &mut n) == 0 || list.is_null() {
                return Vec::new();
            }
            let all = std::slice::from_raw_parts(list, n as usize);
            let ids = all.iter().filter(|s| s.State == state && s.SessionId != 0).map(|s| s.SessionId).collect();
            WTSFreeMemory(list.cast());
            ids
        }
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    /// Programı oturumdaki kullanıcının masaüstünde, o kullanıcının yetkisiyle başlatır.
    fn launch_in_session(exe: &Path, session: u32) -> Result<(), String> {
        use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
        use windows_sys::Win32::System::Environment::{CreateEnvironmentBlock, DestroyEnvironmentBlock};
        use windows_sys::Win32::System::Threading::{
            CreateProcessAsUserW, CREATE_UNICODE_ENVIRONMENT, PROCESS_INFORMATION, STARTUPINFOW,
        };

        unsafe {
            let mut token: HANDLE = std::ptr::null_mut();
            if WTSQueryUserToken(session, &mut token) == 0 {
                return Err("Oturum açmış kullanıcı yok".into());
            }
            let mut env: *mut core::ffi::c_void = std::ptr::null_mut();
            let has_env = CreateEnvironmentBlock(&mut env, token, 0) != 0;
            let mut desktop = wide("winsta0\\default");
            let mut si: STARTUPINFOW = std::mem::zeroed();
            si.cb = std::mem::size_of::<STARTUPINFOW>() as u32;
            si.lpDesktop = desktop.as_mut_ptr();
            let dir = wide(&exe.parent().map(|d| d.to_string_lossy().to_string()).unwrap_or_default());
            let mut ok = 0;
            for flags in [CREATE_UNICODE_ENVIRONMENT | CREATE_BREAKAWAY_FROM_JOB, CREATE_UNICODE_ENVIRONMENT] {
                let mut cmd = wide(&format!("\"{}\"", exe.display()));
                let mut pi: PROCESS_INFORMATION = std::mem::zeroed();
                ok = CreateProcessAsUserW(
                    token,
                    std::ptr::null(),
                    cmd.as_mut_ptr(),
                    std::ptr::null(),
                    std::ptr::null(),
                    0,
                    flags,
                    if has_env { env } else { std::ptr::null_mut() },
                    dir.as_ptr(),
                    &si,
                    &mut pi,
                );
                if ok != 0 {
                    CloseHandle(pi.hProcess);
                    CloseHandle(pi.hThread);
                    break;
                }
            }
            if has_env {
                DestroyEnvironmentBlock(env);
            }
            CloseHandle(token);
            if ok == 0 {
                return Err(format!("CreateProcessAsUser hatası: {}", std::io::Error::last_os_error()));
            }
        }
        Ok(())
    }

    #[cfg(test)]
    mod tests {
        #[test]
        fn xml_has_escaped_path() {
            let x = super::task_xml(std::path::Path::new(r"C:\A&B\kilitx-servis.exe"));
            assert!(x.contains(r#"<Command>"C:\A&amp;B\kilitx-servis.exe"</Command>"#));
            assert!(x.contains("<UserId>S-1-5-18</UserId>"));
            assert!(x.contains("<Interval>PT1M</Interval></Repetition>") && x.contains("IgnoreNew"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn panel() -> Identity {
        Identity::from_pkcs8(&Identity::generate_pkcs8().unwrap()).unwrap()
    }

    fn signed(p: &Identity, service_eph: &[u8]) -> SealedKeys {
        let mut k = SealedKeys { eph_pub: vec![7; 32], data: b"sifreli".to_vec(), rev: "r".into(), usb: vec!["ab".into()], ..Default::default() };
        k.panel_pub = p.public();
        k.panel_sig = p.sign(&sign::panel_message(service_eph, &k.eph_pub, &k.data, &k.rev, &k.usb));
        k
    }

    #[test]
    fn panel_pinning() {
        let (a, b) = (panel(), panel());
        let eph = [1u8; 32];
        // Sabitlenmiş anahtar yokken ilk imzalı paketin anahtarı sabitlenir.
        assert_eq!(check_panel(None, &eph, &signed(&a, &eph)).unwrap(), Some(a.public()));
        // Sabitlenmiş panelin paketi kabul edilir, başka panelinki reddedilir.
        assert_eq!(check_panel(Some(&a.public()), &eph, &signed(&a, &eph)).unwrap(), None);
        assert!(check_panel(Some(&a.public()), &eph, &signed(&b, &eph)).is_err());
        // Başka bir teklif için atılmış imza ya da değiştirilmiş USB listesi kabul edilmez.
        assert!(check_panel(Some(&a.public()), &[2u8; 32], &signed(&a, &eph)).is_err());
        let mut k = signed(&a, &eph);
        k.usb.push("cd".into());
        assert!(check_panel(Some(&a.public()), &eph, &k).is_err());
        assert!(check_panel(None, &eph, &k).is_err());
        // İmzasız paket (1.6 paneli) yalnızca panel sabitlenmemişse kabul edilir.
        let unsigned = SealedKeys { eph_pub: vec![7; 32], data: b"x".to_vec(), rev: "r".into(), ..Default::default() };
        assert_eq!(check_panel(None, &eph, &unsigned).unwrap(), None);
        assert!(check_panel(Some(&a.public()), &eph, &unsigned).is_err());
    }

    #[test]
    fn rejects_unsigned_download() {
        let dir = std::env::temp_dir().join(format!("kilitx-servis-test-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join("kilitx-istemci_9.9.9-1_amd64.deb");
        fs::write(&file, b"paket").unwrap();
        let sums = format!("{}  kilitx-istemci_9.9.9-1_amd64.deb\n", kilitx_common::crypto::sha256_hex(b"paket"));
        let err = verify_download(sums.as_bytes(), &[0u8; 64], "kilitx-istemci_9.9.9-1_amd64.deb", &file).unwrap_err();
        assert!(err.contains("İmza geçersiz"), "{err}");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn one_record_for_all_accounts() {
        let dir = std::env::temp_dir().join(format!("kilitx-servis-kayit-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let m = |id: &str, name: &str, group: &str| Machine { id: id.into(), name: name.into(), group: group.into(), ..Default::default() };
        // İlk hesap kaydı oluşturur, ikincisi onu alır.
        assert_eq!(machine(&dir, m("a", "", "10-A"), false).unwrap(), m("a", "", "10-A"));
        assert_eq!(machine(&dir, m("b", "x", ""), false).unwrap(), m("a", "", "10-A"));
        // Ad ve grup değişir, kimlik değişmez.
        assert_eq!(machine(&dir, m("b", "Tahta", "10-B"), true).unwrap(), m("a", "Tahta", "10-B"));
        assert_eq!(machine(&dir, m("c", "", ""), false).unwrap(), m("a", "Tahta", "10-B"));
        assert!(machine(&dir, m("", "", ""), false).is_err());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn auto_login_from_phone_is_checked() {
        use kilitx_common::bulut::{aad, key_from_secret, Istek, Kayit, Komut};
        use kilitx_common::otomatik_giris::Ayar;
        let dir = std::env::temp_dir().join(format!("kilitx-servis-otogiris-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("bilgisayar.json"), r#"{"id":"pc1","name":"Tahta","group":"10-A"}"#).unwrap();
        let (admin_secret, teacher_secret) = (totp::generate_secret(), totp::generate_secret());
        let mut s = State {
            dir: dir.clone(),
            id: Identity::from_pkcs8(&Identity::generate_pkcs8().unwrap()).unwrap(),
            pending: None,
            pending_drive: None,
            pending_otomatik: None,
            store: Store {
                rev: "r".into(),
                keys: vec![
                    MobileSecret { id: 1, teacher: "Müdür".into(), secret: admin_secret.clone(), admin: true },
                    MobileSecret { id: 2, teacher: "Ayşe".into(), secret: teacher_secret.clone(), admin: false },
                ],
                ..Default::default()
            },
            panel_pub: None,
            fails: Vec::new(),
            used: HashSet::new(),
            updating: false,
            eklentiler: Vec::new(),
            otomatik: Default::default(),
            otomatik_used: HashSet::new(),
            uygulamalar: None,
            terminal_used: HashSet::new(),
            terminal_calisan: Default::default(),
        };
        let now = 1_800_000_000;
        let sid = "OKUL1234567890abcdefgh";
        let rec = |no: &str, secret: &str, id: &str, t: i64, pcs: &[&str]| {
            let komut = Komut::OtomatikGiris {
                bilgisayarlar: pcs.iter().map(|p| p.to_string()).collect(),
                ayar: Ayar { hesap: "ogrenci".into(), sifre: "gizli".into() },
            };
            Kayit::seal(no, &key_from_secret(secret), &aad("komut", sid, id), &Istek { t, komut })
        };
        let id = |ms: i64, ek: &str| format!("{ms}{ek}");
        let fresh = id(now * 1000, "a");
        // Öğretmen anahtarı reddedilir.
        assert!(s.otomatik_bulut(sid, &fresh, &rec("2", &teacher_secret, &fresh, now, &["pc1"]), now).is_err());
        // Başka bilgisayara giden komut uygulanmaz.
        assert!(s.otomatik_bulut(sid, &fresh, &rec("1", &admin_secret, &fresh, now, &["pc2"]), now).is_err());
        // Süresi geçmiş komut reddedilir.
        let old = id((now - 3600) * 1000, "b");
        assert!(s.otomatik_bulut(sid, &old, &rec("1", &admin_secret, &old, now - 3600, &["pc1"]), now).is_err());
        // Kayıt başka bir kimliğe taşınamaz (AAD).
        let other = id(now * 1000, "c");
        assert!(s.otomatik_bulut(sid, &other, &rec("1", &admin_secret, &fresh, now, &["pc1"]), now).is_err());
        // Geçerli komut bir kez uygulanır.
        let (ayar, kim) = s.otomatik_bulut(sid, &fresh, &rec("1", &admin_secret, &fresh, now, &["pc1", "pc2"]), now).unwrap();
        assert_eq!((ayar.hesap.as_str(), ayar.sifre.as_str(), kim.as_str()), ("ogrenci", "gizli", "Müdür"));
        assert!(s.otomatik_bulut(sid, &fresh, &rec("1", &admin_secret, &fresh, now, &["pc1"]), now).is_err());
        // Uygulama kaldırma komutu otomatik giriş yerine kullanılamaz; kendi yolundan bir kez kabul edilir.
        let kaldir = |id: &str, pcs: &[&str], adlar: &[&str]| {
            let komut = Komut::UygulamaKaldir {
                bilgisayarlar: pcs.iter().map(|p| p.to_string()).collect(),
                uygulamalar: adlar.iter().map(|p| p.to_string()).collect(),
            };
            Kayit::seal("1", &key_from_secret(&admin_secret), &aad("komut", sid, id), &Istek { t: now, komut })
        };
        let k1 = id(now * 1000, "d");
        assert!(s.otomatik_bulut(sid, &k1, &kaldir(&k1, &["pc1"], &["Oyun"]), now).is_err());
        let k2 = id(now * 1000, "e");
        assert!(s.uygulama_bulut(sid, &k2, &kaldir(&k2, &["pc1"], &[]), now).is_err());
        let k3 = id(now * 1000, "f");
        assert_eq!(s.uygulama_bulut(sid, &k3, &kaldir(&k3, &["pc1"], &["Oyun"]), now).unwrap(), (vec!["Oyun".to_string()], "Müdür".to_string()));
        assert!(s.uygulama_bulut(sid, &k3, &kaldir(&k3, &["pc1"], &["Oyun"]), now).is_err());
        let k4 = id(now * 1000, "g");
        assert!(s.uygulama_bulut(sid, &k4, &rec("1", &admin_secret, &k4, now, &["pc1"]), now).is_err());
        // Panel paketi bekleyen teklif ve sabitlenmiş panel olmadan kabul edilmez.
        let sealed = SealedKeys { eph_pub: vec![], data: vec![], rev: String::new(), usb: vec![], panel_pub: vec![], panel_sig: vec![] };
        assert!(s.otomatik_panel(&sealed).is_err());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn auto_login_from_panel_needs_pinned_panel() {
        let panel = Identity::from_pkcs8(&Identity::generate_pkcs8().unwrap()).unwrap();
        let fake = Identity::from_pkcs8(&Identity::generate_pkcs8().unwrap()).unwrap();
        let service = Identity::from_pkcs8(&Identity::generate_pkcs8().unwrap()).unwrap();
        let ayar = kilitx_common::otomatik_giris::Ayar { hesap: "ogrenci".into(), sifre: "gizli".into() };
        let seal_with = |s: &mut State, signer: &Identity| {
            let (pending, sig) = sign::make_offer(&s.id).unwrap();
            let (eph, data) = sign::seal(&s.id.public(), &pending.eph_pub, &sig, &serde_json::to_vec(&ayar).unwrap()).unwrap();
            let msg = sign::panel_message(&pending.eph_pub, &eph, &data, "", &[]);
            s.pending_otomatik = Some(pending);
            SealedKeys { eph_pub: eph, data, rev: String::new(), usb: vec![], panel_pub: signer.public(), panel_sig: signer.sign(&msg) }
        };
        let mut s = State {
            dir: std::env::temp_dir(),
            id: service,
            pending: None,
            pending_drive: None,
            pending_otomatik: None,
            store: Store::default(),
            panel_pub: None,
            fails: Vec::new(),
            used: HashSet::new(),
            updating: false,
            eklentiler: Vec::new(),
            otomatik: Default::default(),
            otomatik_used: HashSet::new(),
            uygulamalar: None,
            terminal_used: HashSet::new(),
            terminal_calisan: Default::default(),
        };
        // Panel sabitlenmemişse (ilk görüş) kabul edilmez.
        let p = seal_with(&mut s, &panel);
        assert!(s.otomatik_panel(&p).is_err());
        s.panel_pub = Some(panel.public());
        // Başka bir panelin imzası reddedilir.
        let p = seal_with(&mut s, &fake);
        assert!(s.otomatik_panel(&p).is_err());
        let p = seal_with(&mut s, &panel);
        assert_eq!(s.otomatik_panel(&p).unwrap(), ayar);
        // Teklif tek kullanımlık: aynı paket ikinci kez açılmaz.
        assert!(s.otomatik_panel(&p).is_err());
    }

    #[test]
    fn mobile_codes_offline() {
        let id = Identity::from_pkcs8(&Identity::generate_pkcs8().unwrap()).unwrap();
        let secret = totp::generate_secret();
        let mut s = State {
            dir: std::env::temp_dir(),
            id,
            pending: None,
            pending_drive: None,
            pending_otomatik: None,
            store: Store {
                rev: "r".into(),
                keys: vec![MobileSecret { id: 1, teacher: "Ayşe".into(), secret: secret.clone(), admin: false }],
                usb: Vec::new(),
                ..Default::default()
            },
            panel_pub: None,
            fails: Vec::new(),
            used: HashSet::new(),
            updating: false,
            eklentiler: Vec::new(),
            otomatik: Default::default(),
            otomatik_used: HashSet::new(),
            uygulamalar: None,
            terminal_used: HashSet::new(),
            terminal_calisan: Default::default(),
        };
        let code = totp::code_at(&secret, totp::step_of(totp::unix_now()));
        assert!(matches!(s.verify(&code), SvcResp::Verified { teacher: Some(t), .. } if t == "Ayşe"));
        // Aynı kod ikinci kez kullanılamaz.
        assert!(matches!(s.verify(&code), SvcResp::Verified { teacher: None, .. }));
        for _ in 0..MAX_FAILS {
            s.verify("00000");
        }
        assert!(matches!(s.verify(&code), SvcResp::Verified { teacher: None, message } if message.contains("Çok fazla")));

        // Telefonun bulut kaydı yalnızca kendi yerinde (tür, okul, kimlik) açılır.
        use kilitx_common::bulut::{aad, key_from_secret, Kayit};
        let rec = Kayit::seal("1", &key_from_secret(&secret), &aad("komut", "okul", "17"), &1u8);
        assert!(matches!(s.cloud_open("okul", "komut", "17", &rec), SvcResp::CloudOpened { key: 1, admin: false, ref plain, .. } if plain == b"1"));
        assert!(matches!(s.cloud_open("okul", "komut", "18", &rec), SvcResp::Error(_)));
        assert!(matches!(s.cloud_open("okul", "islem", "17", &rec), SvcResp::Error(_)));
        let other = Kayit { k: "2".into(), ..rec.clone() };
        assert!(matches!(s.cloud_open("okul", "komut", "17", &other), SvcResp::Error(_)));

        // Panelde silinen anahtar: imzalı listeyle kodu da komutu da reddedilir.
        use kilitx_common::bulut::{GecerliAnahtarlar, ImzaliListe};
        let dir = std::env::temp_dir().join(format!("kilitx-servis-bulut-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        s.dir = dir.clone();
        let panel = Identity::from_pkcs8(&Identity::generate_pkcs8().unwrap()).unwrap();
        let list = |t, keys| ImzaliListe::sign(&panel, "okul", &GecerliAnahtarlar { t, anahtarlar: keys });
        // Panel anahtarı sabitlenmemişse liste kabul edilmez.
        assert!(matches!(s.cloud_keys("okul", &list(10, vec![])), SvcResp::Error(_)));
        s.panel_pub = Some(panel.public());
        assert!(matches!(s.cloud_keys("okul", &list(10, vec![])), SvcResp::Ok));
        assert!(matches!(s.cloud_open("okul", "komut", "17", &rec), SvcResp::Error(e) if e.contains("silinmiş")));
        s.fails.clear();
        s.used.clear();
        let code = totp::code_at(&secret, totp::step_of(totp::unix_now()));
        assert!(matches!(s.verify(&code), SvcResp::Verified { teacher: None, .. }));
        // Eski liste (silinmeden önceki) geri getiremez; başka okulun listesi reddedilir.
        assert!(matches!(s.cloud_keys("okul", &list(5, vec![(1, true)])), SvcResp::Ok));
        assert!(matches!(s.cloud_keys("baska", &list(20, vec![(1, true)])), SvcResp::Error(_)));
        assert!(matches!(s.cloud_open("okul", "komut", "17", &rec), SvcResp::Error(_)));
        // Yeni listede yeniden varsa kabul edilir; yöneticilik listeden ve anahtardan birlikte gelir.
        assert!(matches!(s.cloud_keys("okul", &list(11, vec![(1, true)])), SvcResp::Ok));
        assert!(matches!(s.cloud_open("okul", "komut", "17", &rec), SvcResp::CloudOpened { admin: false, .. }));
        // Kayıtlı liste diskten de okunur.
        assert_eq!(load_store(&dir).cloud_keys, Some(vec![(1, true)]));
        let _ = fs::remove_dir_all(&dir);
    }
}
