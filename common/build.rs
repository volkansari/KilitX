//! `locales/*.json` çeviri kataloglarını programa gömer (bkz. `src/i18n.rs`).
//! Adı `_` ile başlayan dosyalar (kaynak katalog, sözlük) gömülmez.

use std::path::Path;

fn main() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("locales");
    println!("cargo:rerun-if-changed={}", dir.display());
    let mut entries: Vec<(String, String)> = Vec::new();
    if let Ok(rd) = std::fs::read_dir(&dir) {
        for e in rd.flatten() {
            let path = e.path();
            println!("cargo:rerun-if-changed={}", path.display());
            let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else { continue };
            if path.extension().and_then(|x| x.to_str()) != Some("json") || stem.starts_with('_') {
                continue;
            }
            let abs = path.canonicalize().unwrap_or(path.clone());
            entries.push((stem.to_string(), abs.to_string_lossy().into_owned()));
        }
    }
    entries.sort();
    let mut code = String::from("/// Derlemede gömülen kataloglar: (dil kodu, JSON).\npub static EMBEDDED_LOCALES: &[(&str, &str)] = &[\n");
    for (lang, path) in &entries {
        code.push_str(&format!("    ({lang:?}, include_str!({path:?})),\n"));
    }
    code.push_str("];\n");
    let out = Path::new(&std::env::var("OUT_DIR").unwrap()).join("locales.rs");
    std::fs::write(out, code).unwrap();
}
