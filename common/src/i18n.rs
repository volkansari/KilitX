//! Çok dilli arayüz altyapısı (gettext tarzı).
//!
//! - Kaynak dil Türkçedir: koddaki Türkçe metin aynı zamanda çeviri anahtarıdır.
//!   `tr!("Kilitle")` çeviri yoksa metni olduğu gibi döndürür; yani çevrilmemiş bir dil
//!   uygulamayı asla bozmaz.
//! - Çeviriler depo kökündeki `locales/<dil>.json` dosyalarındadır ve derleme sırasında
//!   programa gömülür (`build.rs`). Yeni dil eklemek için yalnızca yeni bir JSON dosyası
//!   eklemek yeterlidir.
//! - Değişkenler adlandırılmış yer tutucularla yazılır: `tr!("{n} bilgisayar kilitlendi", n = sayi)`.
//!   Çevirmen (insan, makine çevirisi ya da yapay zekâ) cümlenin sırasını dilin yapısına göre
//!   değiştirebilir; yer tutucu adları aynı kalmalıdır.
//! - Kaynak katalog (`locales/_kaynak.json`) ve yapay zekâ çeviri aracı: `araclar/ceviri.py`.

use std::collections::HashMap;
use std::fmt::Display;
use std::sync::{OnceLock, RwLock};

/// Kaynak (yazılım içindeki) dil.
pub const SOURCE_LANG: &str = "tr";

include!(concat!(env!("OUT_DIR"), "/locales.rs"));

/// Bir dilin kataloğu: kaynak metin -> çeviri.
struct Catalog {
    code: &'static str,
    name: &'static str,
    map: HashMap<&'static str, &'static str>,
}

fn catalogs() -> &'static [Catalog] {
    static CATALOGS: OnceLock<Vec<Catalog>> = OnceLock::new();
    CATALOGS.get_or_init(|| {
        let mut out = vec![Catalog { code: SOURCE_LANG, name: "Türkçe", map: HashMap::new() }];
        for (code, text) in EMBEDDED_LOCALES {
            if *code == SOURCE_LANG {
                continue;
            }
            match parse_catalog(code, text) {
                Some(c) => out.push(c),
                None => eprintln!("[i18n] locales/{code}.json okunamadı, yok sayıldı"),
            }
        }
        out
    })
}

fn parse_catalog(code: &'static str, text: &str) -> Option<Catalog> {
    let value: serde_json::Value = serde_json::from_str(text).ok()?;
    let obj = value.as_object()?;
    let leak = |s: &str| -> &'static str { Box::leak(s.to_owned().into_boxed_str()) };
    let name = obj
        .get("_meta")
        .and_then(|m| m.get("name"))
        .and_then(|n| n.as_str())
        .map(leak)
        .unwrap_or(code);
    let mut map = HashMap::new();
    for (k, v) in obj {
        if k.starts_with('_') {
            continue;
        }
        if let Some(v) = v.as_str().filter(|v| !v.is_empty()) {
            map.insert(leak(k), leak(v));
        }
    }
    Some(Catalog { code, name, map })
}

fn current_index() -> &'static RwLock<usize> {
    static CURRENT: OnceLock<RwLock<usize>> = OnceLock::new();
    // Varsayılan kaynak dildir (testler dilden bağımsız çalışsın); programlar açılışta
    // `set_language` ile seçer (boş seçim = işletim sisteminin dili).
    CURRENT.get_or_init(|| RwLock::new(0))
}

fn find(code: &str) -> Option<usize> {
    let code = normalize(code);
    let list = catalogs();
    list.iter().position(|c| c.code == code).or_else(|| {
        // "pt-BR" yoksa "pt"
        let base = code.split('-').next().unwrap_or("");
        list.iter().position(|c| c.code == base)
    })
}

/// "en_US.UTF-8" / "en-us" -> "en-US"
fn normalize(code: &str) -> String {
    let code = code.trim().split(['.', '@']).next().unwrap_or("").replace('_', "-");
    let mut parts = code.split('-');
    let lang = parts.next().unwrap_or("").to_lowercase();
    match parts.next() {
        Some(region) if !region.is_empty() => format!("{lang}-{}", region.to_uppercase()),
        _ => lang,
    }
}

/// Kullanılabilir diller: (kod, ad). İlki her zaman kaynak dil (Türkçe).
pub fn languages() -> Vec<(&'static str, &'static str)> {
    catalogs().iter().map(|c| (c.code, c.name)).collect()
}

/// Etkin dilin kodu.
pub fn language() -> &'static str {
    let i = *current_index().read().unwrap_or_else(|e| e.into_inner());
    catalogs()[i].code
}

/// Etkin dili değiştirir. Boş kod ya da "auto": işletim sisteminin dili.
/// Bilinmeyen bir dil verilirse kaynak dile (Türkçe) döner.
pub fn set_language(code: &str) {
    let code = if code.trim().is_empty() || code == "auto" { detect_language() } else { code.to_string() };
    let i = find(&code).unwrap_or(0);
    *current_index().write().unwrap_or_else(|e| e.into_inner()) = i;
}

/// Dil seçimi sırası: `KILITX_DIL` ortam değişkeni, işletim sisteminin dili, Türkçe.
pub fn detect_language() -> String {
    if let Ok(v) = std::env::var("KILITX_DIL") {
        if !v.trim().is_empty() {
            return normalize(&v);
        }
    }
    os_language().map(|l| normalize(&l)).unwrap_or_else(|| SOURCE_LANG.to_string())
}

#[cfg(windows)]
fn os_language() -> Option<String> {
    use windows_sys::Win32::Globalization::GetUserDefaultLocaleName;
    let mut buf = [0u16; 85];
    let n = unsafe { GetUserDefaultLocaleName(buf.as_mut_ptr(), buf.len() as i32) };
    (n > 1).then(|| String::from_utf16_lossy(&buf[..(n - 1) as usize]))
}

#[cfg(not(windows))]
fn os_language() -> Option<String> {
    ["LC_ALL", "LC_MESSAGES", "LANGUAGE", "LANG"]
        .iter()
        .filter_map(|k| std::env::var(k).ok())
        .map(|v| v.split(':').next().unwrap_or("").to_string())
        .find(|v| !v.is_empty() && v != "C" && v != "POSIX")
}

/// Kaynak metnin etkin dildeki karşılığı; çeviri yoksa kaynak metnin kendisi.
pub fn t(source: &'static str) -> &'static str {
    let i = *current_index().read().unwrap_or_else(|e| e.into_inner());
    catalogs()[i].map.get(source).copied().unwrap_or(source)
}

/// `{ad}` biçimindeki yer tutucuları doldurur. `{{` ve `}}` tek ayraç yazar.
pub fn fill(template: &str, args: &[(&str, &dyn Display)]) -> String {
    let mut out = String::with_capacity(template.len() + 16);
    let mut rest = template;
    while let Some(pos) = rest.find(['{', '}']) {
        out.push_str(&rest[..pos]);
        let tail = &rest[pos..];
        if tail.starts_with("{{") || tail.starts_with("}}") {
            out.push_str(&tail[..1]);
            rest = &tail[2..];
            continue;
        }
        if let Some(end) = tail.strip_prefix('{').and_then(|t| t.find('}')) {
            let name = &tail[1..=end];
            if let Some((_, v)) = args.iter().find(|(k, _)| *k == name) {
                out.push_str(&v.to_string());
                rest = &tail[end + 2..];
                continue;
            }
        }
        out.push_str(&tail[..1]);
        rest = &tail[1..];
    }
    out.push_str(rest);
    out
}

/// Çevrilebilir metin.
///
/// - `tr!("Kilitle")` -> `&'static str`
/// - `tr!("{n} bilgisayar kilitlendi", n = sayi)` -> `String`
///
/// Metin bir dize sabiti (literal) olmalıdır; `araclar/ceviri.py cikar` bu çağrıları
/// koddan toplayarak kaynak kataloğu oluşturur.
#[macro_export]
macro_rules! tr {
    ($s:literal $(,)?) => {
        $crate::i18n::t($s)
    };
    ($s:literal, $($k:ident = $v:expr),+ $(,)?) => {
        $crate::i18n::fill($crate::i18n::t($s), &[$((stringify!($k), &$v as &dyn ::std::fmt::Display)),+])
    };
}

/// Çevrilecek metni yalnızca işaretler (ör. `const` dizilerde); çeviri, kullanıldığı yerde
/// `i18n::t(..)` ile yapılır.
#[macro_export]
macro_rules! tr_noop {
    ($s:literal) => {
        $s
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fill_named_placeholders() {
        assert_eq!(fill("{n} bilgisayar ({ad})", &[("n", &3), ("ad", &"Lab 1")]), "3 bilgisayar (Lab 1)");
        assert_eq!(fill("{{sabit}} {x}", &[("x", &1)]), "{sabit} 1");
        assert_eq!(fill("{bilinmeyen} kalır", &[]), "{bilinmeyen} kalır");
        assert_eq!(fill("yarım {", &[]), "yarım {");
    }

    #[test]
    fn normalize_codes() {
        assert_eq!(normalize("en_US.UTF-8"), "en-US");
        assert_eq!(normalize("tr"), "tr");
        assert_eq!(normalize("pt-br"), "pt-BR");
    }

    #[test]
    fn source_language_falls_back_to_source_text() {
        assert_eq!(catalogs()[0].code, SOURCE_LANG);
        let src = "Bu metnin çevirisi yok, olduğu gibi kalmalı";
        assert_eq!(catalogs()[0].map.get(src), None);
    }

    #[test]
    fn catalog_lookup_and_placeholders() {
        let c = parse_catalog("en", r#"{"_meta":{"name":"English"},"Dil":"Language","{n} bilgisayar kilitlendi":"{n} computers locked","Boş":""}"#)
            .unwrap();
        assert_eq!(c.name, "English");
        assert_eq!(c.map.get("Dil"), Some(&"Language"));
        assert_eq!(c.map.get("Boş"), None, "boş çeviri kaynağa düşmeli");
        let t = c.map["{n} bilgisayar kilitlendi"];
        assert_eq!(fill(t, &[("n", &5)]), "5 computers locked");
    }

    #[test]
    fn embedded_catalogs_parse() {
        for (code, text) in EMBEDDED_LOCALES {
            assert!(parse_catalog(code, text).is_some(), "locales/{code}.json geçersiz");
        }
    }
}
