//! QR kod yerine gönderilebilen şifreli metin: anahtarın (`totp::key_uri`) ya da okul bağlantısının
//! (`totp::connection_uri`) bağlantısı, panelin ürettiği tek kullanımlık parolayla şifrelenir.
//!
//! `KILITX1.` + base64url(tuz 16 bayt | nonce 12 bayt | ChaCha20-Poly1305 şifreli bağlantı). Anahtar: parolanın
//! PBKDF2-HMAC-SHA256 özeti. Parolayı kullanıcı seçmez (60 bit rastgele), bu yüzden metni ele geçiren biri
//! parolayı deneyerek bulamaz. `mobil/lib/sifreli_metin.dart` ile birebir aynıdır.

use std::num::NonZeroU32;

use ring::pbkdf2;

use crate::{b64, bulut, totp};

const PREFIX: &str = "KILITX1.";
const ITERATIONS: NonZeroU32 = NonZeroU32::new(100_000).unwrap();
const AAD: &str = "kilitx-metin-v1";
const SALT: usize = 16;
const NONCE: usize = 12;

/// Şifreli metin ve parolası.
#[derive(Clone)]
pub struct SifreliMetin {
    pub metin: String,
    /// `XXXX-XXXX-XXXX`
    pub parola: String,
}

fn key(password: &str, salt: &[u8]) -> [u8; 32] {
    let mut k = [0u8; 32];
    pbkdf2::derive(pbkdf2::PBKDF2_HMAC_SHA256, ITERATIONS, salt, totp::normalize_secret(password).as_bytes(), &mut k);
    k
}

fn pack(salt: &[u8], nonce: &[u8], data: &[u8]) -> String {
    let text = b64::encode(&[salt, nonce, data].concat());
    format!("{PREFIX}{}", text.trim_end_matches('=').replace('+', "-").replace('/', "_"))
}

/// Bağlantıyı yeni bir parolayla şifreler.
pub fn seal(uri: &str) -> SifreliMetin {
    let raw = totp::normalize_secret(&totp::generate_secret());
    let parola = totp::format_secret(&raw[..12]);
    let salt = &bulut::random_key()[..SALT];
    let (nonce, data) = bulut::seal(&key(&parola, salt), AAD, uri.as_bytes());
    SifreliMetin { metin: pack(salt, &nonce, &data), parola }
}

/// Metni çözer (panel kullanmaz; telefonla aynı biçimi denetleyen testler için).
pub fn open(text: &str, password: &str) -> Option<String> {
    let raw = b64::decode(&text.trim().strip_prefix(PREFIX)?.replace('-', "+").replace('_', "/"))?;
    let (salt, rest) = raw.split_at_checked(SALT)?;
    let (nonce, data) = rest.split_at_checked(NONCE)?;
    String::from_utf8(bulut::open(&key(password, salt), nonce, AAD, data).ok()?).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    const URI: &str = "labkilit://anahtar?ad=Ali&k=ABCD-EFGH-JKLM-NPQR&o=AbCdEfGhIjKlMnOpQrStUv&n=5&y=1&d=okulum.firebaseio.com";

    #[test]
    fn round_trip() {
        let m = seal(URI);
        assert_eq!(m.parola.len(), 14);
        assert!(!m.metin.contains("ABCD") && m.metin.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b)));
        assert_eq!(open(&m.metin, &m.parola.to_lowercase().replace('-', " ")).as_deref(), Some(URI));
        assert_eq!(open(&m.metin, "AAAA-AAAA-AAAA"), None);
        assert_eq!(open(&m.metin[..30], &m.parola), None);
        assert_ne!(seal(URI).metin, m.metin);
    }

    /// mobil/test/sifreli_metin_test.dart aynı metni açar.
    #[test]
    fn vector_matches_mobile() {
        let salt: Vec<u8> = (0..16).collect();
        let nonce: [u8; 12] = std::array::from_fn(|i| i as u8);
        let data = bulut::seal_with_nonce(&key("ABCD-EFGH-JKLM", &salt), &nonce, AAD, URI.as_bytes());
        let text = pack(&salt, &nonce, &data);
        assert_eq!(text, "KILITX1.AAECAwQFBgcICQoLDA0ODwABAgMEBQYHCAkKCw9kpgsm01_kdlwqFWdcj-6hqi-apE8r0KWhD0xIaSud1zSW6JjUyNnbYDUoieYpUJero3AOX_074iotBn2gduLn9SVBlLaYC-FoC5CrArjGTrul84YgamWOqDry_Jrfp_FUORw-ZlMBjiiqvxtbjmRwyHHNu_ZeFA");
        assert_eq!(open(&text, "abcd efgh jklm").as_deref(), Some(URI));
    }
}
