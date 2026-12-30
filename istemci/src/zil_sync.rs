//! Yüklenen zil melodilerinin yönetimden çekilmesi. Dosyalar `zil_cache_dir()` altında saklanır; panel kapalıyken
//! de ziller seçilen melodiyle çalar. Listeden çıkarılanlar silinir.

use std::fs;
use std::path::Path;

use kilitx_common::transfer::fetch_file;
use kilitx_common::zil::{Melodi, ZIL_FETCH_FOLDER};

/// Dönen: (inen dosya sayısı, hatalar)
pub fn sync(dir: &Path, server: &str, port: u16, secret: &str, list: &[Melodi]) -> (usize, Vec<String>) {
    let (mut inen, mut hatalar) = (0, Vec::new());
    let list: Vec<&Melodi> = list.iter().filter(|m| m.gecerli()).collect();
    for m in &list {
        let path = dir.join(&m.dosya);
        if fs::metadata(&path).is_ok_and(|md| md.is_file() && md.len() == m.boyut) {
            continue;
        }
        match fetch_file(server, port, secret, ZIL_FETCH_FOLDER, &m.dosya, &path) {
            Ok(n) if n == m.boyut => inen += 1,
            Ok(n) => {
                let _ = fs::remove_file(&path);
                hatalar.push(kilitx_common::tr!("{baslik}: boyut uyuşmuyor ({gelen} / {beklenen})", baslik = m.ad, gelen = n, beklenen = m.boyut));
            }
            Err(e) => hatalar.push(format!("{}: {e}", m.ad)),
        }
    }
    for e in fs::read_dir(dir).into_iter().flatten().flatten() {
        if !list.iter().any(|m| e.file_name().to_string_lossy() == m.dosya.as_str()) {
            let _ = fs::remove_file(e.path());
        }
    }
    (inen, hatalar)
}

#[cfg(test)]
mod tests {
    use super::*;
    use kilitx_common::transfer::{serve_fetch, FetchFn, SecretFn};
    use std::sync::Arc;

    #[test]
    fn downloads_missing_and_removes_stale() {
        let base = std::env::temp_dir().join(format!("kilitx-zil-sync-{}", std::process::id()));
        let (src, dst) = (base.join("kaynak"), base.join("hedef"));
        fs::create_dir_all(&src).unwrap();
        fs::create_dir_all(&dst).unwrap();
        fs::write(src.join("5.mp3"), b"melodi").unwrap();
        fs::write(dst.join("4.wav"), b"eski").unwrap();
        let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let secret: SecretFn = Arc::new(|| Some("gizli".into()));
        let s = src.clone();
        let fetch: FetchFn = Arc::new(move |f: &str, n: &str| (f == ZIL_FETCH_FOLDER).then(|| s.join(n)));
        serve_fetch(port, secret, fetch).unwrap();
        let list = [Melodi { dosya: "5.mp3".into(), ad: "Marş".into(), boyut: 6 }, Melodi { dosya: "../6.mp3".into(), ad: "x".into(), boyut: 1 }];
        let (n, hata) = sync(&dst, "127.0.0.1", port, "gizli", &list);
        assert_eq!((n, hata.len()), (1, 0), "{hata:?}");
        assert_eq!(fs::read(dst.join("5.mp3")).unwrap(), b"melodi");
        assert!(!dst.join("4.wav").exists());
        assert_eq!(sync(&dst, "127.0.0.1", port, "gizli", &list).0, 0);
        let _ = fs::remove_dir_all(&base);
    }
}
