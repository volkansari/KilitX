//! Eklentilerin Android uygulamaları (ör. KilitX Pano ekranı: TV kutusu, akıllı TV, tablet).
//!
//! Android'de KilitX servisi yoktur; panel APK'yı iki yolla kurar:
//!
//! - **İndirme adresi (QR):** imzası doğrulanmış APK yerel ağda [`APK_PORTU`]'ndan sunulur. Kutunun
//!   tarayıcısından ya da telefonla QR okutularak indirilip kurulur.
//! - **ADB (ağ üzerinden hata ayıklama):** geliştirici seçeneklerinde ağ ADB'si açık kutulara panel doğrudan
//!   bağlanır: kurar, günceller, kaldırır, ana ekran uygulaması yapar ve kanal koduyla eşleştirir. İlk
//!   bağlantıda kutunun ekranında bu bilgisayarın anahtarı için onay istenir ("her zaman izin ver"). Anahtar
//!   panelin veri klasöründe saklanır (`adbkey`), öğrenci bilgisayarlarına gitmez.

use std::io::{BufRead, BufReader, Write};
use std::net::{SocketAddr, TcpListener, TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use adb_client::tcp::ADBTcpDevice;
use adb_client::ADBDeviceExt;
use kilitx_common::eklenti::{Android, Eklenti, Eslestirme};
use kilitx_common::tr;
use serde::{Deserialize, Serialize};

/// APK indirme adresinin portu (Windows güvenlik duvarı kuralı kurulumda açılır).
pub const APK_PORTU: u16 = 7883;
/// Ağ üzerinden ADB'nin varsayılan portu.
pub const ADB_PORTU: u16 = 5555;

/// Panelin ADB'ye eklediği Android cihazı (ayarlarda saklanır).
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct AndroidCihaz {
    /// IP ya da IP:port
    pub adres: String,
    /// Pano ekran adı (boşsa cihaz modeli)
    pub ad: String,
}

/// ADB ile öğrenilen durum.
#[derive(Clone, Debug, Default)]
pub struct AndroidDurum {
    pub model: String,
    pub android: String,
    /// Kurulu sürüm (yoksa `None`)
    pub kurulu: Option<String>,
}

// ---------------------------------------------------------------- APK indirme adresi

/// Yerel ağda tek bir APK'yı sunan küçük HTTP sunucusu. Düşürülünce (`Drop`) kapanır.
pub struct ApkSunucu {
    dur: Arc<AtomicBool>,
    pub adres: String,
}

impl Drop for ApkSunucu {
    fn drop(&mut self) {
        self.dur.store(true, Ordering::SeqCst);
    }
}

/// `apk` dosyasını `http://<bu bilgisayar>:7883/<ad>` adresinden sunar.
pub fn apk_sun(apk: PathBuf, ad: &str, baslik: &str) -> Result<ApkSunucu, String> {
    let dinleyici = TcpListener::bind(("0.0.0.0", APK_PORTU)).map_err(|e| tr!("Port {port} açılamadı: {hata}", port = APK_PORTU, hata = e))?;
    dinleyici.set_nonblocking(true).map_err(|e| e.to_string())?;
    let ip = kilitx_common::net::local_ip().map(|i| i.to_string()).unwrap_or_else(|| "127.0.0.1".into());
    let adres = format!("http://{ip}:{APK_PORTU}/{ad}");
    let dur = Arc::new(AtomicBool::new(false));
    let d = dur.clone();
    let (ad, baslik) = (ad.to_string(), html_kacis(baslik));
    std::thread::spawn(move || {
        while !d.load(Ordering::SeqCst) {
            match dinleyici.accept() {
                Ok((s, _)) => {
                    let (apk, ad, baslik) = (apk.clone(), ad.clone(), baslik.clone());
                    std::thread::spawn(move || {
                        let _ = apk_istegi(s, &apk, &ad, &baslik);
                    });
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => std::thread::sleep(Duration::from_millis(200)),
                Err(_) => std::thread::sleep(Duration::from_millis(500)),
            }
        }
    });
    Ok(ApkSunucu { dur, adres })
}

fn html_kacis(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn apk_istegi(s: TcpStream, apk: &Path, ad: &str, baslik: &str) -> std::io::Result<()> {
    s.set_nonblocking(false)?;
    s.set_read_timeout(Some(Duration::from_secs(10)))?;
    let mut r = BufReader::new(s.try_clone()?);
    let mut satir = String::new();
    r.read_line(&mut satir)?;
    // Başlıkları oku (gövde yok).
    let mut h = String::new();
    while r.read_line(&mut h)? > 2 {
        h.clear();
    }
    let yol = satir.split_whitespace().nth(1).unwrap_or("/");
    let mut w = s;
    if yol == format!("/{ad}") {
        let mut f = std::fs::File::open(apk)?;
        let boyut = f.metadata()?.len();
        write!(
            w,
            "HTTP/1.1 200 OK\r\nContent-Type: application/vnd.android.package-archive\r\nContent-Length: {boyut}\r\n\
             Content-Disposition: attachment; filename=\"{ad}\"\r\nConnection: close\r\n\r\n"
        )?;
        std::io::copy(&mut f, &mut w)?;
    } else if yol == "/" {
        // Kutunun tarayıcısında adres yazmak yerine kök adres de yeter.
        let sayfa = format!(
            "<!DOCTYPE html><html><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width\"><title>{baslik}</title></head>\
             <body style=\"font:20px sans-serif;margin:40px\"><h2>{baslik}</h2><p><a href=\"/{ad}\" style=\"font-size:28px\">⬇ {ad}</a></p></body></html>"
        );
        write!(w, "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{sayfa}", sayfa.len())?;
    } else {
        w.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")?;
    }
    w.flush()
}

// ---------------------------------------------------------------- ADB

/// "192.168.1.20" ya da "192.168.1.20:5555" → soket adresi.
pub fn adres_coz(adres: &str) -> Result<SocketAddr, String> {
    let a = adres.trim();
    if a.is_empty() {
        return Err(tr!("IP adresi boş.").into());
    }
    let tam = if a.parse::<std::net::Ipv6Addr>().is_ok() || a.contains(':') { a.to_string() } else { format!("{a}:{ADB_PORTU}") };
    tam.to_socket_addrs()
        .ok()
        .and_then(|mut i| i.next())
        .ok_or_else(|| tr!("Geçersiz adres: {adres}", adres = a).to_string())
}

/// Panelin ADB anahtarı: yoksa bir kez üretilir. Kutular bu anahtarı "her zaman izin ver" ile hatırlar.
fn anahtar_yolu() -> Result<PathBuf, String> {
    let yol = kilitx_common::util::data_dir().join("adbkey");
    anahtar_hazirla(&yol)?;
    Ok(yol)
}

fn anahtar_hazirla(yol: &Path) -> Result<(), String> {
    if !yol.is_file() {
        use rsa::pkcs8::{EncodePrivateKey, LineEnding};
        // ADB 2048 bit RSA anahtar ister.
        let k = rsa::PrivateKey::new(&mut rand::rngs::SysRng, 2048).map_err(|e| e.to_string())?;
        let pem = k.to_pkcs8_pem(LineEnding::LF).map_err(|e| e.to_string())?;
        if let Some(d) = yol.parent() {
            std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
        }
        std::fs::write(yol, pem.as_bytes()).map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn baglan(adres: &str) -> Result<ADBTcpDevice, String> {
    let a = adres_coz(adres)?;
    // Kapalı ya da ADB'si kapalı cihazda bağlantı uzun beklemesin.
    TcpStream::connect_timeout(&a, Duration::from_secs(4))
        .map_err(|e| tr!("{adres} bağlantı kurulamadı ({hata}). Ağ üzerinden hata ayıklama (ADB) açık mı?", adres = a, hata = e))?;
    ADBTcpDevice::new_with_custom_private_key(a, anahtar_yolu()?).map_err(|e| {
        tr!(
            "{adres} ADB bağlantısı reddedildi ({hata}). Cihazın ekranındaki \"hata ayıklamaya izin ver\" onayını verip \
             (\"bu bilgisayara her zaman izin ver\") yeniden deneyin.",
            adres = a,
            hata = e
        )
        .to_string()
    })
}

fn kabuk(d: &ADBTcpDevice, komut: &str) -> Result<String, String> {
    let mut cikti = Vec::new();
    d.shell_command(komut, Some(&mut cikti), None).map_err(|e| e.to_string())?;
    Ok(String::from_utf8_lossy(&cikti).trim().to_string())
}

/// `dumpsys package` çıktısından sürüm adı.
fn surum_adi(dumpsys: &str) -> Option<String> {
    dumpsys.lines().find_map(|l| l.trim().strip_prefix("versionName=")).map(|v| v.trim().to_string()).filter(|v| !v.is_empty())
}

/// Cihazın modeli, Android sürümü ve kurulu uygulama sürümü.
pub fn durum(adres: &str, a: &Android) -> Result<AndroidDurum, String> {
    let d = baglan(adres)?;
    Ok(AndroidDurum {
        model: kabuk(&d, "getprop ro.product.model")?,
        android: kabuk(&d, "getprop ro.build.version.release")?,
        kurulu: surum_adi(&kabuk(&d, &format!("dumpsys package {}", a.paket))?),
    })
}

/// APK'yı kurar (ya da günceller), açılışta başlaması için izin verir, istenirse ana ekran uygulaması
/// yapar, uygulamayı açar ve kod verilmişse eşleştirir.
pub fn kur(adres: &str, e: &Eklenti, apk: &Path, ayar: &Eslestirme, ad: &str, ana_ekran: bool, ilerleme: &dyn Fn(String)) -> Result<String, String> {
    let a = e.android.as_ref().ok_or_else(|| tr!("{eklenti} için Android uygulaması yok.", eklenti = e.ad))?;
    ilerleme(tr!("Bağlanılıyor…").into());
    let d = baglan(adres)?;
    ilerleme(tr!("Kuruluyor…").into());
    d.install(&apk, None).map_err(|er| tr!("Kurulamadı: {hata}", hata = er))?;
    let bilesen = format!("{}/{}", a.paket, a.aktivite);
    // Android 10+: açılışta panoyu öne getirebilmesi için "diğer uygulamaların üzerinde göster" izni.
    let _ = kabuk(&d, &format!("appops set {} SYSTEM_ALERT_WINDOW allow", a.paket));
    let mut notlar = Vec::new();
    if ana_ekran {
        let r = kabuk(&d, &format!("cmd package set-home-activity {bilesen}")).unwrap_or_default();
        if r.to_lowercase().contains("error") || r.to_lowercase().contains("unknown") {
            notlar.push(tr!("ana ekran uygulaması yapılamadı; cihazın ayarlarından seçin").to_string());
        }
    }
    let _ = kabuk(&d, &format!("am start -n {bilesen}"));
    let kod = ayar.kod.trim();
    if let (Some(port), false) = (a.eslestirme_portu, kod.is_empty()) {
        ilerleme(tr!("Eşleştiriliyor…").into());
        match eslestir(adres, port, kod, ad, ayar.grup.trim()) {
            Ok(true) => notlar.push(tr!("eşleştirildi").to_string()),
            Ok(false) => notlar.push(tr!("zaten eşleşmiş").to_string()),
            Err(er) => notlar.push(er),
        }
    }
    let surum = surum_adi(&kabuk(&d, &format!("dumpsys package {}", a.paket)).unwrap_or_default()).unwrap_or_default();
    let mut m = tr!("v{surum} kuruldu", surum = surum).to_string();
    if !notlar.is_empty() {
        m.push_str(" · ");
        m.push_str(&notlar.join(" · "));
    }
    Ok(m)
}

/// Uygulamanın yerel ağdaki eşleştirme sayfasına kodu gönderir. Sayfa yalnızca eşleşmemiş uygulamada açıktır:
/// açılmazsa (`Ok(false)`) uygulama zaten eşleşmiştir.
fn eslestir(adres: &str, port: u16, kod: &str, ad: &str, grup: &str) -> Result<bool, String> {
    let ip = adres_coz(adres)?.ip();
    let hedef = SocketAddr::new(ip, port);
    let son = Instant::now() + Duration::from_secs(20);
    while TcpStream::connect_timeout(&hedef, Duration::from_secs(2)).is_err() {
        if Instant::now() > son {
            return Ok(false);
        }
        std::thread::sleep(Duration::from_secs(1));
    }
    let url = format!("http://{hedef}/eslestir");
    match ureq::AgentBuilder::new().timeout(Duration::from_secs(10)).build().post(&url).send_json(serde_json::json!({ "kod": kod, "ad": ad, "grup": grup })) {
        Ok(_) => Ok(true),
        Err(ureq::Error::Status(_, r)) => Err(tr!("eşleştirilemedi: {hata}", hata = r.into_string().unwrap_or_default())),
        Err(er) => Err(tr!("eşleştirilemedi: {hata}", hata = er)),
    }
}

pub fn kaldir(adres: &str, a: &Android) -> Result<String, String> {
    let d = baglan(adres)?;
    d.uninstall(a.paket, None).map_err(|e| tr!("Kaldırılamadı: {hata}", hata = e))?;
    Ok(tr!("Kaldırıldı").into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adresler() {
        assert_eq!(adres_coz("192.168.1.20").unwrap().to_string(), "192.168.1.20:5555");
        assert_eq!(adres_coz(" 10.0.0.7:5556 ").unwrap().to_string(), "10.0.0.7:5556");
        assert!(adres_coz("").is_err());
        assert!(adres_coz("bozuk adres").is_err());
    }

    #[test]
    fn anahtar_bir_kez_uretilir_ve_okunur() {
        use rsa::pkcs8::DecodePrivateKey;
        use rsa::traits::PublicKeyParts;
        let yol = std::env::temp_dir().join(format!("kilitx-adbkey-{}", std::process::id()));
        let _ = std::fs::remove_file(&yol);
        anahtar_hazirla(&yol).unwrap();
        let ilk = std::fs::read_to_string(&yol).unwrap();
        anahtar_hazirla(&yol).unwrap();
        assert_eq!(std::fs::read_to_string(&yol).unwrap(), ilk);
        let k = rsa::PrivateKey::from_pkcs8_pem(&ilk).unwrap();
        assert_eq!(k.size(), 256);
        let _ = std::fs::remove_file(&yol);
    }

    #[test]
    fn kapali_cihaz_hemen_hata_verir() {
        let t = Instant::now();
        assert!(baglan("127.0.0.1:1").is_err());
        assert!(t.elapsed() < Duration::from_secs(6));
    }

    #[test]
    fn surum_ayiklanir() {
        let d = "Packages:\n  Package [com.kilitx.pano] (abc):\n    versionCode=300 minSdk=21\n    versionName=0.3.0\n";
        assert_eq!(surum_adi(d).as_deref(), Some("0.3.0"));
        assert_eq!(surum_adi("Unable to find package"), None);
    }

    #[test]
    fn apk_yerel_agdan_iner() {
        let dizin = std::env::temp_dir().join(format!("kilitx-apk-{}", std::process::id()));
        std::fs::create_dir_all(&dizin).unwrap();
        let apk = dizin.join("a.apk");
        std::fs::write(&apk, b"APKDATA").unwrap();
        let s = apk_sun(apk, "kilitx-pano-android.apk", "KilitX <Pano>").unwrap();
        let al = |yol: &str| ureq::get(&format!("http://127.0.0.1:{APK_PORTU}{yol}")).call();
        assert_eq!(al("/kilitx-pano-android.apk").unwrap().into_string().unwrap(), "APKDATA");
        assert!(al("/").unwrap().into_string().unwrap().contains("KilitX &lt;Pano&gt;"));
        assert!(al("/baska").is_err());
        assert!(s.adres.ends_with(":7883/kilitx-pano-android.apk"));
        drop(s);
        let _ = std::fs::remove_dir_all(&dizin);
    }
}
