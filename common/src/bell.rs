//! Ders zili: ses dosyası gerektirmeden kodla üretilen melodiler (WAV), yüklenen dosyalar ve bunların çalınması.
//!
//! Windows'ta sistemin `PlaySound` (WAV) ve MCI (MP3) işlevleri, Linux'ta `paplay` / `pw-play` / `aplay`
//! (hangisi varsa) kullanılır; MP3 orada ffmpeg ile açılır.
//!
//! Ziller sırayla çalar ve her zilden önce / sonra [`set_hook`] ile verilen işlev çağrılır (eklentiler: anfiyi
//! zilden önce açıp sonra kapatmak gibi).

use std::f32::consts::TAU;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

use crate::models::Settings;

const RATE: u32 = 22_050;

/// Dört notalı iki çan dizisi (Hz, başlangıç saniyesi).
const NOTES: [(f32, f32); 8] = [
    (659.3, 0.0),
    (523.3, 0.55),
    (587.3, 1.1),
    (392.0, 1.65),
    (392.0, 2.6),
    (587.3, 3.15),
    (659.3, 3.7),
    (523.3, 4.25),
];
/// Son notanın sönmesi için bırakılan süre
const TAIL_SECS: f32 = 2.25;
/// Yüklenen melodi en fazla bu kadar çalar.
const MAX_FILE_PLAY: Duration = Duration::from_secs(180);

/// Hazır melodiler: ayarda saklanan kimlik ve görünen ad. İlki varsayılandır.
pub static MELODILER: [(&str, &str); 6] = [
    ("klasik", crate::tr_noop!("Klasik okul zili")),
    ("ding-dong", crate::tr_noop!("Ding dong")),
    ("gong", crate::tr_noop!("Gong (üç vuruş)")),
    ("yukselen", crate::tr_noop!("Yükselen çan")),
    ("elise", crate::tr_noop!("Für Elise (Beethoven)")),
    ("nese", crate::tr_noop!("Neşeye Övgü (Beethoven)")),
];

/// Eşit aralıklı notalar.
fn even(freqs: &[f32], step: f32) -> Vec<(f32, f32)> {
    freqs.iter().enumerate().map(|(i, f)| (*f, i as f32 * step)).collect()
}

/// Hazır melodinin notaları; bilinmeyen kimlikte klasik zil.
fn melody_notes(id: &str) -> Vec<(f32, f32)> {
    const C4: f32 = 261.6;
    const E4: f32 = 329.6;
    const GS4: f32 = 415.3;
    const A4: f32 = 440.0;
    const B4: f32 = 493.9;
    const C5: f32 = 523.3;
    const D5: f32 = 587.3;
    const DS5: f32 = 622.3;
    const E5: f32 = 659.3;
    const F5: f32 = 698.5;
    const G5: f32 = 784.0;
    const C6: f32 = 1046.5;
    match id {
        "ding-dong" => vec![(E5, 0.0), (C5, 0.7), (E5, 2.2), (C5, 2.9)],
        "gong" => even(&[C4, C4, C4], 1.7),
        "yukselen" => even(&[C5, E5, G5, C6, G5, C6], 0.38),
        "elise" => even(&[E5, DS5, E5, DS5, E5, B4, D5, C5, A4, C4, E4, A4, B4, E4, GS4, B4, C5], 0.24),
        "nese" => even(&[E5, E5, F5, G5, G5, F5, E5, D5, C5, C5, D5, E5, E5, D5, D5], 0.34),
        _ => NOTES.to_vec(),
    }
}

/// Süre sayacı bitti: üç kez yinelenen, zilden kolayca ayrılan tiz üçlü vuruş.
fn alarm_notes() -> Vec<(f32, f32)> {
    (0..3).flat_map(|r| [(880.0, 0.0), (1108.7, 0.18), (1318.5, 0.36)].map(|(f, s)| (f, s + r as f32 * 1.1))).collect()
}

/// Hazır melodiyi 16 bit mono PCM WAV olarak üretir.
pub fn melody_wav(id: &str) -> Vec<u8> {
    let notes = melody_notes(id);
    let last = notes.iter().map(|n| n.1).fold(0.0, f32::max);
    wav(&notes, last + TAIL_SECS)
}

/// Anonstan önceki kısa dikkat sesi.
fn attention_wav() -> Vec<u8> {
    wav(&[(659.3, 0.0), (523.3, 0.6)], 2.2)
}

/// Süre sayacının bitiş sesi.
pub fn alarm_wav() -> Vec<u8> {
    wav(&alarm_notes(), 4.5)
}

fn wav(notes: &[(f32, f32)], length: f32) -> Vec<u8> {
    let n = (RATE as f32 * length) as usize;
    let mut buf = vec![0f32; n];
    // Çan tınısı: temel frekans + çan benzeri üst kısmi tonlar, üstel sönümle.
    let partials: [(f32, f32, f32); 4] = [(1.0, 1.0, 1.6), (2.0, 0.5, 2.4), (2.76, 0.3, 3.5), (5.4, 0.12, 6.0)];
    for &(freq, start) in notes {
        let s0 = (start * RATE as f32) as usize;
        for (i, v) in buf.iter_mut().enumerate().skip(s0) {
            let t = (i - s0) as f32 / RATE as f32;
            if t > 2.5 {
                break;
            }
            // Vuruşun sertliğini yumuşatmak için 5 ms'lik giriş
            let attack = (t / 0.005).min(1.0);
            let mut x = 0.0;
            for (mult, amp, decay) in partials {
                x += amp * (TAU * freq * mult * t).sin() * (-decay * t).exp();
            }
            *v += x * attack;
        }
    }
    let peak = buf.iter().fold(0f32, |m, v| m.max(v.abs())).max(1e-6);
    let gain = 0.7 / peak;

    let data_len = (n * 2) as u32;
    let mut w = Vec::with_capacity(44 + n * 2);
    w.extend_from_slice(b"RIFF");
    w.extend_from_slice(&(36 + data_len).to_le_bytes());
    w.extend_from_slice(b"WAVEfmt ");
    w.extend_from_slice(&16u32.to_le_bytes()); // fmt bölümü uzunluğu
    w.extend_from_slice(&1u16.to_le_bytes()); // PCM
    w.extend_from_slice(&1u16.to_le_bytes()); // mono
    w.extend_from_slice(&RATE.to_le_bytes());
    w.extend_from_slice(&(RATE * 2).to_le_bytes()); // bayt/sn
    w.extend_from_slice(&2u16.to_le_bytes()); // blok hizası
    w.extend_from_slice(&16u16.to_le_bytes()); // bit
    w.extend_from_slice(b"data");
    w.extend_from_slice(&data_len.to_le_bytes());
    for v in buf {
        let s = (v * gain * i16::MAX as f32).clamp(i16::MIN as f32, i16::MAX as f32) as i16;
        w.extend_from_slice(&s.to_le_bytes());
    }
    w
}

/// Zil başlarken (`true`) ve bitince (`false`), zili çalan iş parçacığında çağrılır; dönene kadar beklenir.
/// İkinci değer zilin türüdür (`ogrenci`, `ogretmen`, `bitis`, `el`, `sayac`, `anons`).
pub type Hook = fn(bool, &str);

static HOOK: OnceLock<Hook> = OnceLock::new();
/// Aynı anda tek ses çalar.
static PLAYING: Mutex<()> = Mutex::new(());
/// Çalan ve sırada bekleyen ziller: aynı zil ikinci kez sıraya girmez.
static QUEUE: Mutex<Vec<&'static str>> = Mutex::new(Vec::new());
/// Sırada bekleyen en fazla anons: art arda gelen komutlar hoparlörü uzun süre doldurmasın. Toplu öğrenci
/// çağrısında her sınıf ayrı anonstur.
const MAX_SPEECH: usize = 20;
/// Çalan ve sırada bekleyen anonslar
static SPEECH: AtomicUsize = AtomicUsize::new(0);
/// Her `stop`ta artar; çalan dosya değişince durur.
static STOPS: AtomicU64 = AtomicU64::new(0);

pub fn set_hook(hook: Hook) {
    let _ = HOOK.set(hook);
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

enum Source {
    Wav(Vec<u8>),
    File(PathBuf),
}

/// Ayardaki melodi değerinin sesi. Dosya henüz inmediyse (ya da silindiyse) klasik zil çalar.
fn source(s: &Settings, melody: &str, dir: &Path) -> Source {
    if let Some(m) = s.melody_file(melody) {
        let path = dir.join(&m.dosya);
        if path.is_file() {
            return Source::File(path);
        }
    }
    Source::Wav(melody_wav(melody))
}

/// Zili arka planda çalar (çağıranı bekletmez). `kind`: zilin türü, `dir`: yüklenen melodilerin klasörü.
pub fn play(kind: &'static str, s: &Settings, melody: &str, dir: &Path) {
    let (s, melody, dir) = (s.clone(), melody.to_string(), dir.to_path_buf());
    enqueue(kind, move || source(&s, &melody, &dir));
}

/// Süre sayacının bitiş sesini arka planda çalar.
pub fn play_alarm() {
    enqueue("sayac", || Source::Wav(alarm_wav()));
}

fn enqueue(kind: &'static str, make: impl FnOnce() -> Source + Send + 'static) {
    {
        let mut q = lock(&QUEUE);
        if q.contains(&kind) {
            return;
        }
        q.push(kind);
    }
    std::thread::spawn(move || {
        with_hook(kind, || {
            if let Err(e) = play_source(make(), STOPS.load(Ordering::SeqCst)) {
                eprintln!("Zil çalınamadı: {e}");
            }
        });
        lock(&QUEUE).retain(|k| *k != kind);
    });
}

/// Sırasını bekler, `play`den önce ve sonra kancayı çağırır.
fn with_hook(kind: &str, play: impl FnOnce()) {
    let _playing = lock(&PLAYING);
    let hook = |start| {
        if let Some(h) = HOOK.get() {
            h(start, kind);
        }
    };
    hook(true);
    play();
    hook(false);
}

/// Arka planda dikkat sesi çalar, ardından `make`in ürettiği konuşmayı (WAV) iki kez okur. Konuşma üretilemezse
/// (`None`) yalnızca dikkat sesi duyulur.
pub fn play_speech(make: impl FnOnce() -> Option<Vec<u8>> + Send + 'static) {
    if SPEECH.fetch_add(1, Ordering::SeqCst) >= MAX_SPEECH {
        SPEECH.fetch_sub(1, Ordering::SeqCst);
        eprintln!("Anons atlandı: sırada çok anons var");
        return;
    }
    std::thread::spawn(move || {
        let speech = make();
        with_hook("anons", || {
            let gen = STOPS.load(Ordering::SeqCst);
            let parts = [Some(attention_wav()), speech.clone(), speech];
            for wav in parts.into_iter().flatten() {
                if STOPS.load(Ordering::SeqCst) != gen {
                    break;
                }
                if let Err(e) = play_wav(wav, gen) {
                    eprintln!("Anons çalınamadı: {e}");
                    break;
                }
                std::thread::sleep(Duration::from_millis(400));
            }
        });
        SPEECH.fetch_sub(1, Ordering::SeqCst);
    });
}

/// Paneldeki "dinle": çalanı durdurur, melodiyi bu bilgisayarda çalar. Eklentilere bildirilmez.
pub fn preview(s: &Settings, melody: &str, dir: &Path) {
    let gen = stop();
    let src = source(s, melody, dir);
    std::thread::spawn(move || {
        let _playing = lock(&PLAYING);
        // Beklerken başka bir melodi istendiyse bu atlanır.
        if STOPS.load(Ordering::SeqCst) == gen {
            if let Err(e) = play_source(src, gen) {
                eprintln!("Zil çalınamadı: {e}");
            }
        }
    });
}

/// Çalan sesi durdurur.
fn stop() -> u64 {
    let gen = STOPS.fetch_add(1, Ordering::SeqCst) + 1;
    #[cfg(windows)]
    unsafe {
        windows_sys::Win32::Media::Audio::PlaySoundA(std::ptr::null(), 0 as _, 0);
    }
    gen
}

fn play_source(src: Source, gen: u64) -> Result<(), String> {
    match src {
        Source::Wav(w) => play_wav(w, gen),
        Source::File(p) if p.extension().is_some_and(|e| e == "wav") => play_wav(std::fs::read(&p).map_err(|e| e.to_string())?, gen),
        Source::File(p) => play_mp3(&p, gen),
    }
}

#[cfg(windows)]
fn play_wav(wav: Vec<u8>, _gen: u64) -> Result<(), String> {
    use windows_sys::Win32::Media::Audio::{PlaySoundA, SND_MEMORY, SND_NODEFAULT, SND_SYNC};
    // SND_SYNC: veri, çalma bitene kadar bu işlevde yaşar.
    let ok = unsafe { PlaySoundA(wav.as_ptr(), 0 as _, SND_MEMORY | SND_SYNC | SND_NODEFAULT) };
    if ok == 0 {
        Err(crate::tr!("PlaySound başarısız (ses aygıtı yok olabilir)").into())
    } else {
        Ok(())
    }
}

/// MP3'ü Windows'un kendi çalıcısıyla (MCI) çalar; aygıt açıldığı iş parçacığında kullanılmalıdır.
#[cfg(windows)]
fn play_mp3(path: &Path, gen: u64) -> Result<(), String> {
    use windows_sys::Win32::Media::Multimedia::mciSendStringW;
    fn mci(cmd: &str) -> Result<String, String> {
        let wide: Vec<u16> = cmd.encode_utf16().chain(Some(0)).collect();
        let mut out = [0u16; 128];
        let rc = unsafe { mciSendStringW(wide.as_ptr(), out.as_mut_ptr(), out.len() as u32, 0 as _) };
        if rc != 0 {
            return Err(format!("MCI {rc}"));
        }
        let n = out.iter().position(|c| *c == 0).unwrap_or(out.len());
        Ok(String::from_utf16_lossy(&out[..n]))
    }
    mci(&format!("open \"{}\" type mpegvideo alias kilitxzil", path.display()))?;
    let res = (|| {
        mci("set kilitxzil time format milliseconds")?;
        let length: u64 = mci("status kilitxzil length")?.trim().parse().unwrap_or(0);
        mci("play kilitxzil")?;
        let start = Instant::now();
        let (mut last, mut moved) = (0u64, Instant::now());
        // "status mode" Windows'un dilinde döndüğü için bitiş konumdan anlaşılır.
        while start.elapsed() < MAX_FILE_PLAY && STOPS.load(Ordering::SeqCst) == gen {
            std::thread::sleep(Duration::from_millis(100));
            let pos: u64 = mci("status kilitxzil position")?.trim().parse().unwrap_or(0);
            if pos != last {
                (last, moved) = (pos, Instant::now());
            }
            if pos >= length || moved.elapsed() > Duration::from_secs(2) {
                break;
            }
        }
        Ok(())
    })();
    let _ = mci("close kilitxzil");
    res
}

#[cfg(not(windows))]
fn temp_wav(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("kilitx-{name}-{}.wav", std::process::id()))
}

#[cfg(not(windows))]
fn play_wav(wav: Vec<u8>, gen: u64) -> Result<(), String> {
    let path = temp_wav("zil");
    std::fs::write(&path, wav).map_err(|e| e.to_string())?;
    let result = play_path(&path, gen);
    let _ = std::fs::remove_file(&path);
    result
}

/// Komutu çalıştırır; süre dolarsa ya da ses durdurulursa sonlandırır. `None`: program yok.
#[cfg(not(windows))]
fn run_player(cmd: &mut std::process::Command, gen: u64) -> Option<Result<(), String>> {
    use std::process::Stdio;
    let mut child = cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().ok()?;
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(s)) if s.success() => return Some(Ok(())),
            Ok(Some(s)) => return Some(Err(s.to_string())),
            Ok(None) if start.elapsed() < MAX_FILE_PLAY && STOPS.load(Ordering::SeqCst) == gen => {
                std::thread::sleep(Duration::from_millis(50));
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Some(Ok(()));
            }
        }
    }
}

#[cfg(not(windows))]
fn play_path(path: &Path, gen: u64) -> Result<(), String> {
    let players: [(&str, &[&str]); 3] = [("paplay", &[]), ("pw-play", &[]), ("aplay", &["-q"])];
    let mut result = Err(crate::tr!("Ses çalıcı bulunamadı (paplay, pw-play veya aplay gerekir)").to_string());
    for (cmd, args) in players {
        match run_player(std::process::Command::new(cmd).args(args).arg(path), gen) {
            Some(Ok(())) => return Ok(()),
            Some(Err(kod)) => result = Err(crate::tr!("{komut} hata kodu: {kod}", komut = cmd, kod = kod)),
            None => continue, // program yok, sıradakini dene
        }
    }
    result
}

#[cfg(not(windows))]
fn play_mp3(path: &Path, gen: u64) -> Result<(), String> {
    let tmp = temp_wav("melodi");
    let mut ffmpeg = std::process::Command::new("ffmpeg");
    ffmpeg.args(["-v", "error", "-y", "-i"]).arg(path).args(["-vn", "-t", "180"]).arg(&tmp);
    // ffmpeg yoksa yeni PulseAudio / PipeWire MP3'ü doğrudan da açabilir.
    let result = match run_player(&mut ffmpeg, gen) {
        Some(Ok(())) => play_path(&tmp, gen),
        _ => play_path(path, gen),
    };
    let _ = std::fs::remove_file(&tmp);
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wav_header_and_length() {
        for (id, _) in MELODILER {
            check(melody_wav(id));
        }
        check(alarm_wav());
        check(attention_wav());
    }

    fn check(w: Vec<u8>) {
        assert_eq!(&w[0..4], b"RIFF");
        assert_eq!(&w[8..16], b"WAVEfmt ");
        assert_eq!(&w[36..40], b"data");
        let data_len = u32::from_le_bytes(w[40..44].try_into().unwrap()) as usize;
        assert_eq!(w.len(), 44 + data_len);
        assert_eq!(u32::from_le_bytes(w[4..8].try_into().unwrap()) as usize, w.len() - 8);
        // Ses gerçekten var (sessiz değil) ve kırpılmamış
        let samples: Vec<i16> = w[44..].chunks(2).map(|c| i16::from_le_bytes([c[0], c[1]])).collect();
        let peak = samples.iter().map(|s| s.unsigned_abs()).max().unwrap();
        assert!(peak > 20_000 && peak < i16::MAX as u16);
    }

    #[test]
    fn melodies_are_distinct() {
        let all: Vec<_> = MELODILER.iter().map(|(id, _)| melody_notes(id)).collect();
        for (i, a) in all.iter().enumerate() {
            assert!(all.iter().skip(i + 1).all(|b| a != b), "{}", MELODILER[i].0);
        }
        // Eski ayar (boş) ve bilinmeyen kimlik klasik zili çalar.
        assert_eq!(melody_notes(""), all[0]);
    }

    #[test]
    fn missing_file_falls_back() {
        let m = crate::zil::Melodi { dosya: "7.mp3".into(), ad: "x".into(), boyut: 3 };
        let deger = m.deger();
        let s = Settings { melodies: vec![m], ..Default::default() };
        let dir = std::env::temp_dir().join(format!("kilitx-zil-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert!(matches!(source(&s, &deger, &dir), Source::Wav(_)));
        std::fs::write(dir.join("7.mp3"), b"abc").unwrap();
        assert!(matches!(source(&s, &deger, &dir), Source::File(_)));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
