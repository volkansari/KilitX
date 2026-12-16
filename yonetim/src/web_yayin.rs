//! KilitX Mobil web uygulamasını okulun kendi Firebase Hosting sitesinde yayınlama.
//!
//! Anahtarı (Firebase hizmet hesabı JSON dosyası) kullanıcı panelden verir; programda ya da depoda gömülü
//! anahtar yoktur. Anahtar yalnızca bu bilgisayarda, ayarlardan ayrı bir dosyada saklanır: ekranda gösterilmez,
//! öğrenci bilgisayarlarına ve telefonlara gitmez. Yayınlanan dosyalar panelin sürümüyle aynı olan, imzası
//! doğrulanmış GitHub paketidir (`KilitXMobil-web-<sürüm>.zip`).

use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use kilitx_common::{b64, crypto, tr};
use ring::signature::{RsaKeyPair, RSA_PKCS1_SHA256};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

const TOKEN_URL: &str = "https://oauth2.googleapis.com/token";
const HOSTING_URL: &str = "https://firebasehosting.googleapis.com/v1beta1";
const SCOPE: &str = "https://www.googleapis.com/auth/firebase";
/// Resmi sitenin sunucu başlıkları (önbellek, kamera izni) okulun sitesinde de kullanılır.
const FIREBASE_JSON: &str = include_str!("../../mobil/firebase.json");

/// Firebase hizmet hesabı anahtarının gereken alanları.
#[derive(Clone, Serialize, Deserialize)]
pub struct ServiceKey {
    #[serde(rename = "type")]
    kind: String,
    pub project_id: String,
    pub client_email: String,
    private_key: String,
}

impl ServiceKey {
    /// Firebase konsolundan indirilen JSON dosyasını okur ve denetler.
    pub fn parse(text: &str) -> Result<ServiceKey, String> {
        let bad = || tr!("Bu, Firebase hizmet hesabı anahtar dosyası değil (konsoldan indirilen JSON dosyasını seçin).").to_string();
        // Ayrıştırma hatasının metni dosya içeriği taşıyabilir; gösterilmez.
        let k: ServiceKey = serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|_| bad())?;
        let plain = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || "-_.:@".contains(c));
        if k.kind != "service_account" || !plain(&k.project_id) || !plain(&k.client_email) {
            return Err(bad());
        }
        k.pair()?;
        Ok(k)
    }

    fn pair(&self) -> Result<RsaKeyPair, String> {
        let bad = || tr!("Anahtar dosyasındaki özel anahtar okunamadı; konsoldan yeni bir anahtar oluşturun.").to_string();
        let body: String = self.private_key.lines().map(str::trim).filter(|l| !l.starts_with("-----")).collect();
        let der = b64::decode(&body).ok_or_else(bad)?;
        RsaKeyPair::from_pkcs8(&der).map_err(|_| bad())
    }

    /// Google'ın erişim belirteci karşılığında kabul ettiği imzalı istek (JWT, RS256).
    fn assertion(&self, now: u64) -> Result<String, String> {
        let part = |v: Value| b64url(v.to_string().as_bytes());
        let claims = json!({ "iss": self.client_email, "scope": SCOPE, "aud": TOKEN_URL, "iat": now, "exp": now + 3600 });
        let text = format!("{}.{}", part(json!({ "alg": "RS256", "typ": "JWT" })), part(claims));
        let pair = self.pair()?;
        let mut sig = vec![0; pair.public().modulus_len()];
        pair.sign(&RSA_PKCS1_SHA256, &ring::rand::SystemRandom::new(), text.as_bytes(), &mut sig)
            .map_err(|_| tr!("Özel anahtarla imza atılamadı.").to_string())?;
        Ok(format!("{text}.{}", b64url(&sig)))
    }
}

fn b64url(data: &[u8]) -> String {
    b64::encode(data).trim_end_matches('=').replace('+', "-").replace('/', "_")
}

// ---------------------------------------------------------------- Anahtarın saklanması

fn key_path() -> PathBuf {
    kilitx_common::util::data_dir().join("firebase-hizmet-anahtari.json")
}

pub fn load_key() -> Option<ServiceKey> {
    ServiceKey::parse(&fs::read_to_string(key_path()).ok()?).ok()
}

pub fn save_key(key: &ServiceKey) -> Result<(), String> {
    write_private(&key_path(), &serde_json::to_vec(key).map_err(|e| e.to_string())?)
        .map_err(|e| tr!("Anahtar kaydedilemedi: {hata}", hata = e))
}

pub fn delete_key() -> Result<(), String> {
    match fs::remove_file(key_path()) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(tr!("Anahtar silinemedi: {hata}", hata = e)),
        _ => Ok(()),
    }
}

/// Dosyayı yalnızca bu kullanıcının okuyabileceği şekilde yazar (Windows'ta `%APPDATA%` zaten kullanıcıya özeldir).
fn write_private(path: &Path, data: &[u8]) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("tmp");
    let _ = fs::remove_file(&tmp);
    let mut o = fs::OpenOptions::new();
    o.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
    o.open(&tmp)?.write_all(data)?;
    fs::rename(tmp, path)
}

// ---------------------------------------------------------------- Firebase Hosting

struct Hosting {
    agent: ureq::Agent,
    base: String,
    token: String,
}

impl Hosting {
    fn connect(key: &ServiceKey) -> Result<Hosting, String> {
        let agent = crate::http::builder().timeout_connect(Duration::from_secs(15)).timeout_read(Duration::from_secs(120)).build();
        let now = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        let v: Value = agent
            .post(TOKEN_URL)
            .send_form(&[("grant_type", "urn:ietf:params:oauth:grant-type:jwt-bearer"), ("assertion", &key.assertion(now)?)])
            .map_err(api_err)?
            .into_json()
            .map_err(|e| e.to_string())?;
        let token = v["access_token"].as_str().ok_or(tr!("Google erişim anahtarı vermedi."))?.to_string();
        Ok(Hosting { agent, base: HOSTING_URL.into(), token })
    }

    fn call(&self, method: &str, path: &str, body: Option<Value>) -> Result<Value, String> {
        let req = self.agent.request(method, &format!("{}/{path}", self.base)).set("Authorization", &format!("Bearer {}", self.token));
        let resp = match body {
            Some(b) => req.send_json(b),
            None => req.call(),
        };
        resp.map_err(api_err)?.into_json().map_err(|e| e.to_string())
    }

    /// Projedeki site adları.
    fn sites(&self, project: &str) -> Result<Vec<String>, String> {
        let v = self.call("GET", &format!("projects/{project}/sites?pageSize=100"), None)?;
        let names = v["sites"].as_array().into_iter().flatten().filter_map(|s| s["name"].as_str()?.rsplit('/').next().map(str::to_string));
        let mut names: Vec<String> = names.collect();
        names.sort();
        Ok(names)
    }

    /// Dosyaları yeni bir sürüm olarak yükler ve yayına alır. Yarıda kalırsa sitedeki eski içerik değişmez.
    fn deploy(&self, site: &str, files: &[(String, Vec<u8>)], progress: &dyn Fn(String)) -> Result<(), String> {
        let unexpected = || tr!("Firebase beklenmeyen bir yanıt verdi.").to_string();
        let v = self.call("POST", &format!("sites/{site}/versions"), Some(json!({ "config": { "headers": site_headers() } })))?;
        let version = v["name"].as_str().ok_or_else(unexpected)?.to_string();
        let (mut hashes, mut blobs) = (Map::new(), BTreeMap::new());
        for (name, data) in files {
            let gz = gzip(data);
            let hash = crypto::sha256_hex(&gz);
            hashes.insert(format!("/{name}"), hash.clone().into());
            blobs.insert(hash, gz);
        }
        let v = self.call("POST", &format!("{version}:populateFiles"), Some(json!({ "files": hashes })))?;
        let need: Vec<&str> = v["uploadRequiredHashes"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
        let url = v["uploadUrl"].as_str().unwrap_or_default();
        for (i, hash) in need.iter().enumerate() {
            progress(tr!("Dosyalar yükleniyor ({n}/{toplam})…", n = i + 1, toplam = need.len()));
            let gz = blobs.get(*hash).ok_or_else(unexpected)?;
            self.agent
                .post(&format!("{url}/{hash}"))
                .set("Authorization", &format!("Bearer {}", self.token))
                .set("Content-Type", "application/octet-stream")
                .send_bytes(gz)
                .map_err(api_err)?;
        }
        progress(tr!("Yayına alınıyor…").into());
        self.call("PATCH", &format!("{version}?updateMask=status"), Some(json!({ "status": "FINALIZED" })))?;
        self.call("POST", &format!("sites/{site}/releases?versionName={version}"), Some(json!({})))?;
        Ok(())
    }
}

fn api_err(e: ureq::Error) -> String {
    let (code, resp) = match e {
        ureq::Error::Status(code, resp) => (code, resp),
        ureq::Error::Transport(t) => return tr!("İnternet bağlantı hatası: {hata}", hata = crate::http::transport_error(&t)),
    };
    let body = resp.into_string().unwrap_or_default();
    if body.contains("invalid_grant") {
        return tr!("Google anahtarı kabul etmedi: anahtar konsoldan silinmiş ya da bu bilgisayarın saati yanlış olabilir.").into();
    }
    if body.contains("SERVICE_DISABLED") {
        return no_hosting();
    }
    if code == 403 {
        return tr!("Bu anahtarın Hosting yetkisi yok. Google Cloud konsolunda (IAM) hizmet hesabına \"Firebase Hosting Admin\" rolünü verin.").into();
    }
    let v: Value = serde_json::from_str(&body).unwrap_or_default();
    let msg = v["error"]["message"].as_str().or(v["error_description"].as_str()).map(str::to_string);
    tr!("Google hatası ({kod}): {mesaj}", kod = code, mesaj = msg.unwrap_or_else(|| body.chars().take(200).collect()))
}

fn no_hosting() -> String {
    tr!("Bu Firebase projesinde Hosting açık değil. Konsolda Hosting sayfasını açıp \"Başlayın\" deyin.").into()
}

/// `firebase.json` başlıklarının Hosting API biçimi.
fn site_headers() -> Value {
    let cfg: Value = serde_json::from_str(FIREBASE_JSON).expect("mobil/firebase.json");
    let rule = |h: &Value| {
        let pairs = h["headers"].as_array().into_iter().flatten();
        let map: Map<String, Value> = pairs.filter_map(|x| Some((x["key"].as_str()?.to_string(), x["value"].clone()))).collect();
        json!({ "glob": h["source"], "headers": map })
    };
    cfg["hosting"]["headers"].as_array().into_iter().flatten().map(rule).collect()
}

/// Hosting dosyaları gzip'li ister ve özetini gzip'li hâlden hesaplar.
fn gzip(data: &[u8]) -> Vec<u8> {
    let mut out = vec![0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 0, 0xff];
    out.extend(miniz_oxide::deflate::compress_to_vec(data, 8));
    out.extend(crate::qr_resim::crc32(data).to_le_bytes());
    out.extend((data.len() as u32).to_le_bytes());
    out
}

/// Web paketindeki dosyalar (klasörler ve gizli dosyalar hariç).
fn site_files(zip: &[u8]) -> Result<Vec<(String, Vec<u8>)>, String> {
    let bad = || tr!("Web uygulaması paketi okunamadı.").to_string();
    let mut out = Vec::new();
    for e in crate::tablo::zip_entries(zip).map_err(|_| bad())? {
        if e.0.ends_with('/') || e.0.split('/').any(|p| p.starts_with('.')) {
            continue;
        }
        let data = crate::tablo::zip_read(zip, &e).map_err(|_| bad())?;
        out.push((e.0, data));
    }
    if !out.iter().any(|(n, _)| n == "index.html") {
        return Err(bad());
    }
    Ok(out)
}

/// Anahtarı dener ve projedeki siteleri döndürür.
pub fn list_sites(key: &ServiceKey) -> Result<Vec<String>, String> {
    let sites = Hosting::connect(key)?.sites(&key.project_id)?;
    if sites.is_empty() {
        return Err(no_hosting());
    }
    Ok(sites)
}

/// Panelin sürümündeki web uygulamasını indirir, doğrular ve `site` sitesinde yayınlar.
pub fn publish(key: &ServiceKey, site: &str, progress: &dyn Fn(String)) -> Result<(), String> {
    let path = crate::update::download_web(progress)?;
    let files = site_files(&fs::read(path).map_err(|e| e.to_string())?)?;
    progress(tr!("Firebase'e bağlanılıyor…").into());
    Hosting::connect(key)?.deploy(site, &files, progress)
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader, Read};
    use std::net::TcpListener;
    use std::sync::mpsc::channel;

    use super::*;

    #[test]
    fn rejects_other_files() {
        for t in [
            "",
            "{}",
            r#"{"type":"authorized_user","project_id":"p","client_email":"a@b","private_key":"gizli"}"#,
            r#"{"type":"service_account","project_id":"p/../q","client_email":"a@b","private_key":"gizli"}"#,
            r#"{"type":"service_account","project_id":"p","client_email":"a@b","private_key":"gizli"}"#,
        ] {
            let e = ServiceKey::parse(t).err().expect(t);
            assert!(!e.contains("gizli"));
        }
    }

    #[test]
    fn headers_follow_firebase_json() {
        let h = site_headers();
        assert_eq!(h[0]["glob"], "**");
        assert_eq!(h[0]["headers"]["X-Content-Type-Options"], "nosniff");
        assert_eq!(h[1]["headers"]["Cache-Control"], "no-cache");
    }

    #[test]
    fn package_files() {
        let z = |n: &[&str]| crate::qr_resim::zip(&n.iter().map(|n| (n.to_string(), b"x".to_vec())).collect::<Vec<_>>());
        let names: Vec<String> = site_files(&z(&["index.html", ".last_build_id", "a/b.js"])).unwrap().into_iter().map(|f| f.0).collect();
        assert_eq!(names, ["index.html", "a/b.js"]);
        assert!(site_files(&z(&["a.txt"])).is_err());
    }

    /// Sahte Hosting sunucusuyla tüm yayın adımları: yalnızca istenen dosya yüklenir, sonra yayına alınır.
    #[test]
    fn deploy_steps() {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", l.local_addr().unwrap());
        let wanted = crypto::sha256_hex(&gzip(b"yeni"));
        let (tx, rx) = channel();
        let (b, w) = (base.clone(), wanted.clone());
        std::thread::spawn(move || {
            for s in l.incoming() {
                let mut s = s.unwrap();
                let mut r = BufReader::new(s.try_clone().unwrap());
                let (mut first, mut len, mut auth) = (String::new(), 0, false);
                r.read_line(&mut first).unwrap();
                loop {
                    let mut h = String::new();
                    r.read_line(&mut h).unwrap();
                    let h = h.trim().to_ascii_lowercase();
                    if h.is_empty() {
                        break;
                    }
                    if let Some(n) = h.strip_prefix("content-length:") {
                        len = n.trim().parse().unwrap();
                    }
                    auth |= h == "authorization: bearer belirtec";
                }
                let mut body = vec![0; len];
                r.read_exact(&mut body).unwrap();
                assert!(auth);
                let path = first.rsplit_once(' ').unwrap().0.to_string();
                let reply = if path.ends_with("/versions") {
                    json!({ "name": "sites/okul/versions/v1" })
                } else if path.ends_with(":populateFiles") {
                    json!({ "uploadRequiredHashes": [w], "uploadUrl": format!("{b}/yukle") })
                } else {
                    json!({})
                }
                .to_string();
                tx.send((path, body)).unwrap();
                write!(s, "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{reply}", reply.len()).unwrap();
            }
        });
        let h = Hosting { agent: ureq::agent(), base, token: "belirtec".into() };
        h.deploy("okul", &[("index.html".into(), b"eski".to_vec()), ("a.js".into(), b"yeni".to_vec())], &|_| {}).unwrap();
        let got: Vec<(String, Vec<u8>)> = rx.try_iter().collect();
        let paths: Vec<&str> = got.iter().map(|g| g.0.as_str()).collect();
        assert_eq!(
            paths,
            [
                "POST /sites/okul/versions",
                "POST /sites/okul/versions/v1:populateFiles",
                &format!("POST /yukle/{wanted}"),
                "PATCH /sites/okul/versions/v1?updateMask=status",
                "POST /sites/okul/releases?versionName=sites/okul/versions/v1",
            ]
        );
        let list: Value = serde_json::from_slice(&got[1].1).unwrap();
        assert_eq!(list["files"]["/a.js"], wanted.as_str());
        let gz = &got[2].1;
        assert_eq!(miniz_oxide::inflate::decompress_to_vec(&gz[10..gz.len() - 8]).unwrap(), b"yeni");
    }

    /// Gerçek Google sunucusuyla deneme. `KILITX_TEST_ANAHTAR`: hizmet hesabı dosyası (depoya anahtar konmaz),
    /// `KILITX_TEST_ZIP`: web paketi.
    #[test]
    #[ignore]
    fn live_key() {
        let k = ServiceKey::parse(&fs::read_to_string(std::env::var("KILITX_TEST_ANAHTAR").unwrap()).unwrap()).unwrap();
        println!("JWT {}", k.assertion(1_700_000_000).unwrap());
        println!("{:?}", list_sites(&k));
        let zip = fs::read(std::env::var("KILITX_TEST_ZIP").unwrap()).unwrap();
        println!("{} dosya", site_files(&zip).unwrap().len());
    }
}
