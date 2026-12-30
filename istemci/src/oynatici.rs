//! Müzik / video oynatıcısı (kilit açıkken): `kilitx-istemci oynatici`.
//!
//! Ajan süreci başlatır, ilk satırda [`Acilis`], sonra [`OynaticiKomutu`] satırlarını (JSON) stdin'e
//! yazar; oynatıcı durumunu [`OynatmaDurumu`] satırlarıyla stdout'a bildirir. stdin kapanırsa
//! (ajan kapandıysa) pencere de kapanır.
//!
//! Görüntü ve ses iki ayrı ffmpeg sürecinde çözülür ve ortak bir saate göre gösterilir: görüntü
//! karesi zamanı gelince ekrana çıkar, ses az bir payla aygıta verilir; geride kalan atılır. Böylece
//! yavaş bilgisayarda da ses ile görüntü kaymaz. Duraklatma ve sarma, süreçleri kapatıp istenen
//! konumdan yeniden başlatır.

use std::io::{self, BufRead, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

use eframe::egui::{
    self, pos2, vec2, Align, Align2, Color32, ColorImage, FontId, Layout, Rect, RichText, Sense, TextureHandle, TextureOptions,
    ViewportCommand,
};
use kilitx_common::oynat::{is_audio, OynaticiKomutu, OynatmaAyari, OynatmaDurumu, OynatmaHali};
use kilitx_common::tr;
use serde::{Deserialize, Serialize};

use crate::media_player::{ffmpeg_command, fit, full_uv, video_args, video_size, VIDEO_FPS};
use crate::ses;

/// İlk veri bu sürede gelmezse dosya oynatılamıyor sayılır.
const START_TIMEOUT: Duration = Duration::from_secs(20);
/// Sesin aygıta önceden verilen payı ve atılmadan önce geride kalabileceği süre (saniye).
const AUDIO_LEAD: f64 = 0.2;
const AUDIO_LATE: f64 = 0.3;
/// Bir seferde işlenen ses (20 ms)
const CHUNK: usize = ses::RATE as usize / 50 * ses::FRAME_BYTES;
const STATUS_EVERY: Duration = Duration::from_secs(3);
const WINDOW: [f32; 2] = [960.0, 540.0];
const MUSIC_WINDOW: [f32; 2] = [400.0, 92.0];
/// Fare bu kadar saniye durunca kontrol çubuğu ve imleç gizlenir.
const BAR_SECS: f64 = 2.5;

/// Ajanın ilk satırda gönderdiği açılış bilgisi.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Acilis {
    pub yol: PathBuf,
    pub ad: String,
    pub ayar: OynatmaAyari,
    /// Yalnızca ses: pencere açılmaz (bkz. `crate::muzik`)
    #[serde(default)]
    pub penceresiz: bool,
}

/// Oynatıcı sürecini başlatır ve açılış bilgisini gönderir.
pub fn baslat(open: &Acilis) -> io::Result<(Child, ChildStdin, ChildStdout)> {
    let exe = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("kilitx-istemci"));
    let mut child = Command::new(exe).arg("oynatici").stdin(Stdio::piped()).stdout(Stdio::piped()).spawn()?;
    let (Some(mut stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
        let _ = child.kill();
        return Err(io::Error::other("stdin / stdout"));
    };
    writeln!(stdin, "{}", serde_json::to_string(open).unwrap_or_default())?;
    stdin.flush()?;
    Ok((child, stdin, stdout))
}

// ---------------------------------------------------------------- Dosya bilgisi

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Bilgi {
    /// Saniye; bilinmiyorsa 0
    pub sure: f64,
    pub goruntu: bool,
    pub ses: bool,
}

/// `ffmpeg -i` çıktısından süreyi ve akışları okur (kapak resmi görüntü sayılmaz).
fn parse_info(text: &str) -> Bilgi {
    let mut b = Bilgi::default();
    for l in text.lines().map(str::trim) {
        if let Some(d) = l.strip_prefix("Duration:") {
            let t: Vec<f64> = d.split(',').next().unwrap_or("").trim().split(':').filter_map(|x| x.parse().ok()).collect();
            if let [h, m, s] = t[..] {
                b.sure = h * 3600.0 + m * 60.0 + s;
            }
        } else if l.starts_with("Stream #") {
            b.ses |= l.contains(" Audio:");
            b.goruntu |= l.contains(" Video:") && !l.contains("(attached pic)");
        }
    }
    b
}

fn probe(path: &Path) -> io::Result<Bilgi> {
    let out = ffmpeg_command().args(["-nostdin", "-hide_banner", "-i"]).arg(path).stdin(Stdio::null()).output()?;
    Ok(parse_info(&String::from_utf8_lossy(&out.stderr)))
}

fn audio_args(path: &Path, start: f64) -> Vec<String> {
    let (start, rate, path) = (format!("{start:.3}"), ses::RATE.to_string(), path.to_string_lossy());
    // aresample: ses akışı görüntüden sonra başlıyorsa baş kısmı sessizlikle doldurulur.
    [
        "-nostdin", "-hide_banner", "-loglevel", "error", "-ss", &start, "-i", &path, "-vn", "-sn", "-dn", "-af",
        "aresample=async=1:first_pts=0", "-ac", "2", "-ar", &rate, "-f", "s16le", "pipe:1",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect()
}

// ---------------------------------------------------------------- Oynatılan bölüm

/// Ortak saat: ilk görüntü ve ses hazır olunca başlar.
struct Saat {
    bas: f64,
    start: OnceLock<Instant>,
}

impl Saat {
    fn now(&self) -> Option<f64> {
        self.start.get().map(|t| self.bas + t.elapsed().as_secs_f64())
    }
}

struct Goruntu {
    child: Child,
    rx: Receiver<ColorImage>,
    /// Zamanı gelmemiş sıradaki kare ve numarası
    next: Option<ColorImage>,
    index: u64,
    ended: bool,
    got: bool,
}

impl Goruntu {
    fn fill(&mut self) {
        if self.next.is_none() && !self.ended {
            match self.rx.try_recv() {
                Ok(f) => {
                    self.next = Some(f);
                    self.got = true;
                }
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) => self.ended = true,
            }
        }
    }
}

#[derive(Default)]
struct SesDurumu {
    /// İlk veri çözüldü
    ready: AtomicBool,
    ended: AtomicBool,
    /// Ses aygıtı açılamadı (oynatma sessiz sürer)
    muted: AtomicBool,
}

/// Dosyanın bir konumdan başlayarak oynatılan bölümü. Bırakılınca ffmpeg ve ses kapatılır.
pub(crate) struct Bolum {
    saat: Arc<Saat>,
    stop: Arc<AtomicBool>,
    video: Option<Goruntu>,
    audio: Option<(Child, Arc<SesDurumu>)>,
    opened: Instant,
}

fn spawn_decoder(args: Vec<String>) -> io::Result<(Child, ChildStdout)> {
    let mut child = ffmpeg_command().args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn()?;
    let out = child.stdout.take().ok_or_else(|| io::Error::other("ffmpeg çıktısı alınamadı"))?;
    Ok((child, out))
}

impl Bolum {
    pub(crate) fn start(path: &Path, info: &Bilgi, size: (usize, usize), pos: f64, volume: &Arc<AtomicU8>) -> io::Result<Bolum> {
        Self::start_split(path, path, info, size, pos, volume)
    }

    /// Görüntü ve sesi ayrı kaynaklardan okur (ör. YouTube'un ayrı görüntü ve ses akışları).
    pub(crate) fn start_split(
        path: &Path,
        audio_path: &Path,
        info: &Bilgi,
        (w, h): (usize, usize),
        pos: f64,
        volume: &Arc<AtomicU8>,
    ) -> io::Result<Bolum> {
        let saat = Arc::new(Saat { bas: pos, start: OnceLock::new() });
        let stop = Arc::new(AtomicBool::new(false));
        let mut b = Bolum { saat: saat.clone(), stop: stop.clone(), video: None, audio: None, opened: Instant::now() };
        if info.goruntu {
            let (child, mut out) = spawn_decoder(video_args(path, w, h, Some(pos)))?;
            let (tx, rx) = mpsc::sync_channel(4);
            thread::spawn(move || {
                let mut buf = vec![0u8; w * h * 4];
                while out.read_exact(&mut buf).is_ok() {
                    if tx.send(ColorImage::from_rgba_unmultiplied([w, h], &buf)).is_err() {
                        break;
                    }
                }
            });
            b.video = Some(Goruntu { child, rx, next: None, index: 0, ended: false, got: false });
        }
        if info.ses {
            let (child, out) = spawn_decoder(audio_args(audio_path, pos))?;
            let st = Arc::new(SesDurumu::default());
            b.audio = Some((child, st.clone()));
            let volume = volume.clone();
            thread::spawn(move || audio_loop(out, &saat, &stop, &st, &volume));
        }
        Ok(b)
    }

    /// Zamanı gelen son kareyi döndürür; görüntü ve ses hazır olunca saati başlatır.
    pub(crate) fn poll(&mut self) -> Option<ColorImage> {
        if let Some(v) = &mut self.video {
            v.fill();
        }
        if self.saat.start.get().is_none() {
            let video = self.video.as_ref().is_none_or(|v| v.next.is_some() || v.ended);
            let audio = self.audio.as_ref().is_none_or(|(_, a)| a.ready.load(Ordering::SeqCst) || a.ended.load(Ordering::SeqCst));
            if video && audio && self.has_data() {
                let _ = self.saat.start.set(Instant::now());
            }
        }
        let now = self.saat.now()?;
        let v = self.video.as_mut()?;
        let mut latest = None;
        while v.next.is_some() && self.saat.bas + v.index as f64 / VIDEO_FPS as f64 <= now {
            latest = v.next.take();
            v.index += 1;
            v.fill();
        }
        latest
    }

    fn has_data(&self) -> bool {
        self.video.as_ref().is_some_and(|v| v.got) || self.audio.as_ref().is_some_and(|(_, a)| a.ready.load(Ordering::SeqCst))
    }

    pub(crate) fn ended(&self) -> bool {
        self.video.as_ref().is_none_or(|v| v.ended && v.next.is_none())
            && self.audio.as_ref().is_none_or(|(_, a)| a.ended.load(Ordering::SeqCst))
    }

    pub(crate) fn failed(&self) -> bool {
        self.saat.start.get().is_none() && (self.ended() || self.opened.elapsed() > START_TIMEOUT)
    }

    fn muted(&self) -> bool {
        self.audio.as_ref().is_some_and(|(_, a)| a.muted.load(Ordering::SeqCst))
    }
}

impl Drop for Bolum {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        for c in self.video.iter_mut().map(|v| &mut v.child).chain(self.audio.iter_mut().map(|(c, _)| c)) {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}

/// Ses düzeyini uygular. Kulak logaritmik duyduğu için oranın karesiyle çarpılır.
fn apply_gain(pcm: &mut [u8], volume: u8) {
    let v = volume.min(100) as f32 / 100.0;
    if v >= 1.0 {
        return;
    }
    for s in pcm.chunks_exact_mut(2) {
        let x = i16::from_le_bytes([s[0], s[1]]) as f32 * v * v;
        s.copy_from_slice(&(x as i16).to_le_bytes());
    }
}

fn audio_loop(mut out: impl Read, saat: &Saat, stop: &AtomicBool, st: &SesDurumu, volume: &AtomicU8) {
    let mute = |e: String| {
        eprintln!("[kilitx-istemci] Ses çalınamıyor: {e}");
        st.muted.store(true, Ordering::SeqCst);
    };
    let mut sink = ses::Cikis::ac().map_err(mute).ok();
    let mut buf = vec![0u8; CHUNK];
    let mut t = saat.bas;
    loop {
        let mut n = 0;
        while n < CHUNK {
            match out.read(&mut buf[n..]) {
                Ok(0) | Err(_) => break,
                Ok(k) => n += k,
            }
        }
        n -= n % ses::FRAME_BYTES;
        if n == 0 {
            break;
        }
        st.ready.store(true, Ordering::SeqCst);
        let now = loop {
            if stop.load(Ordering::SeqCst) {
                return;
            }
            match saat.now() {
                Some(now) if t <= now + AUDIO_LEAD => break now,
                _ => thread::sleep(Duration::from_millis(5)),
            }
        };
        if t > now - AUDIO_LATE {
            if let Some(s) = &mut sink {
                apply_gain(&mut buf[..n], volume.load(Ordering::Relaxed));
                if let Err(e) = s.yaz(&buf[..n]) {
                    mute(e);
                    sink = None;
                }
            }
        }
        t += n as f64 / (ses::RATE as usize * ses::FRAME_BYTES) as f64;
    }
    // Aygıttaki son ses de duyulsun.
    while st.ready.load(Ordering::SeqCst) && !stop.load(Ordering::SeqCst) && saat.now().is_none_or(|n| n < t + 0.15) {
        thread::sleep(Duration::from_millis(10));
    }
    st.ended.store(true, Ordering::SeqCst);
}

// ---------------------------------------------------------------- Motor

/// Motor ile pencere arasında paylaşılan durum.
struct Ekran {
    frame: Option<ColorImage>,
    konum: f64,
    paused: bool,
    fullscreen: bool,
}

fn emit(hal: OynatmaHali, konum: f64, sure: f64, mesaj: &str) {
    let d = OynatmaDurumu { hal, konum: konum as u32, sure: sure as u32, mesaj: mesaj.into(), ..Default::default() };
    let mut out = io::stdout();
    let _ = writeln!(out, "{}", serde_json::to_string(&d).unwrap_or_default());
    let _ = out.flush();
}

fn fail(why: &str) -> ! {
    emit(OynatmaHali::Hata, 0.0, 0.0, why);
    std::process::exit(1);
}

/// Çözme, komutlar ve durum bildirimi. Pencere çizilmese de (ör. arkada kaldı) sürer; bitince süreç kapanır.
fn motor(open: &Acilis, info: &Bilgi, size: (usize, usize), rx: &Receiver<OynaticiKomutu>, scr: &Mutex<Ekran>, ctx: &egui::Context) {
    let screen = || scr.lock().unwrap_or_else(|e| e.into_inner());
    let volume = Arc::new(AtomicU8::new(open.ayar.ses));
    let mut pos = 0.0f64;
    let mut cur: Option<Bolum> = None;
    let mut paused = false;
    let mut last: Option<(OynatmaHali, Instant)> = None;
    loop {
        loop {
            match rx.try_recv() {
                Ok(OynaticiKomutu::Baslat) => {}
                Ok(OynaticiKomutu::Duraklat) => {
                    paused = true;
                    cur = None;
                }
                Ok(OynaticiKomutu::Surdur) => paused = false,
                Ok(OynaticiKomutu::Durdur) => {
                    drop(cur.take());
                    emit(OynatmaHali::Durduruldu, pos, info.sure, "");
                    std::process::exit(0);
                }
                Ok(OynaticiKomutu::Ses { duzey }) => volume.store(duzey.min(100), Ordering::Relaxed),
                Ok(OynaticiKomutu::TamEkran { acik }) => {
                    screen().fullscreen = acik;
                    ctx.request_repaint();
                }
                Ok(OynaticiKomutu::Sar { saniye }) => {
                    let end = if info.sure > 1.0 { info.sure - 1.0 } else { f64::MAX };
                    pos = (pos + saniye as f64).clamp(0.0, end);
                    cur = None;
                    last = None;
                }
                Err(TryRecvError::Empty) => break,
                // Ajan kapandı.
                Err(TryRecvError::Disconnected) => {
                    drop(cur.take());
                    std::process::exit(0);
                }
            }
        }
        let mut note = "";
        if !paused {
            if cur.is_none() {
                match Bolum::start(&open.yol, info, size, pos, &volume) {
                    Ok(b) => cur = Some(b),
                    Err(e) => fail(&e.to_string()),
                }
            }
            if let Some(b) = &mut cur {
                let frame = b.poll();
                if let Some(n) = b.saat.now() {
                    pos = if info.sure > 0.0 { n.min(info.sure) } else { n };
                }
                if b.muted() {
                    note = tr!("Ses aygıtı açılamadı; ses çalınmıyor");
                }
                if frame.is_some() {
                    screen().frame = frame;
                    ctx.request_repaint();
                }
                if b.failed() {
                    drop(cur.take());
                    fail(tr!("Dosya oynatılamadı (bozuk ya da desteklenmeyen biçim)"));
                } else if b.ended() {
                    cur = None;
                    pos = 0.0;
                    if !open.ayar.tekrar {
                        emit(OynatmaHali::Bitti, info.sure, info.sure, "");
                        std::process::exit(0);
                    }
                }
            }
        }
        {
            let mut s = screen();
            s.konum = pos;
            s.paused = paused;
        }
        let started = cur.as_ref().is_some_and(|b| b.saat.now().is_some());
        let hal = if paused { OynatmaHali::Duraklatildi } else { OynatmaHali::Oynuyor };
        if (paused || started) && last.is_none_or(|(h, t)| h != hal || (!paused && t.elapsed() >= STATUS_EVERY)) {
            emit(hal, pos, info.sure, note);
            last = Some((hal, Instant::now()));
        }
        thread::sleep(Duration::from_millis(if paused { 50 } else { 5 }));
    }
}

// ---------------------------------------------------------------- Pencere

struct OynaticiApp {
    open: Acilis,
    info: Bilgi,
    scr: Arc<Mutex<Ekran>>,
    /// Motor başlayınca ona geçer
    rx: Option<Receiver<OynaticiKomutu>>,
    tex: Option<TextureHandle>,
    /// Pencereye uygulanan tam ekran durumu
    fullscreen: bool,
    last_force: Instant,
    last_move: f64,
    placed: bool,
}

pub fn run() {
    let mut line = String::new();
    let _ = io::stdin().read_line(&mut line);
    let Ok(open) = serde_json::from_str::<Acilis>(&line) else { fail("geçersiz açılış bilgisi") };
    let mut info = match probe(&open.yol) {
        Ok(b) => b,
        Err(e) if e.kind() == io::ErrorKind::NotFound => fail(tr!("ffmpeg bulunamadı")),
        Err(e) => fail(&e.to_string()),
    };
    if is_audio(&open.ad) {
        info.goruntu = false;
    }
    if !info.goruntu && !info.ses {
        fail(tr!("Dosya oynatılamadı (bozuk ya da desteklenmeyen biçim)"));
    }

    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        for line in io::stdin().lock().lines() {
            let Ok(line) = line else { break };
            if let Ok(k) = serde_json::from_str::<OynaticiKomutu>(&line) {
                let _ = tx.send(k);
            }
        }
        // tx bırakılır: motor süreci kapatır.
    });

    if open.penceresiz {
        if !info.ses {
            fail(tr!("Dosya oynatılamadı (bozuk ya da desteklenmeyen biçim)"));
        }
        info.goruntu = false;
        let scr = Mutex::new(Ekran { frame: None, konum: 0.0, paused: false, fullscreen: false });
        // Süreci motor kapatır.
        return motor(&open, &info, (0, 0), &rx, &scr, &egui::Context::default());
    }

    let video = info.goruntu;
    let fullscreen = video && open.ayar.tam_ekran;
    let vb = egui::ViewportBuilder::default()
        .with_title(format!("KilitX - {}", open.ad))
        .with_icon(crate::app_icon())
        .with_always_on_top()
        .with_minimize_button(false)
        .with_close_button(open.ayar.kapatilabilir);
    let vb = if fullscreen {
        vb.with_fullscreen(true).with_decorations(false).with_taskbar(false)
    } else if video {
        vb.with_inner_size(WINDOW).with_taskbar(false)
    } else {
        crate::off_taskbar(vb).with_inner_size(MUSIC_WINDOW).with_resizable(false).with_decorations(false)
    };
    let options = eframe::NativeOptions { viewport: vb, centered: video && !fullscreen, ..Default::default() };
    let scr = Arc::new(Mutex::new(Ekran { frame: None, konum: 0.0, paused: false, fullscreen }));
    let res = kilitx_common::pencere::run(
        "KilitX Oynatıcı",
        options,
        Box::new(move |cc| {
            cc.egui_ctx.set_visuals(egui::Visuals::dark());
            // Yazılar seçilebilir olursa pencereyi sürüklemeyi engeller.
            cc.egui_ctx.style_mut(|s| s.interaction.selectable_labels = false);
            Ok(Box::new(OynaticiApp {
                open,
                info,
                scr,
                rx: Some(rx),
                tex: None,
                fullscreen,
                last_force: Instant::now(),
                last_move: -10.0,
                placed: false,
            }))
        }),
    );
    if let Err(e) = res {
        fail(&e.to_string());
    }
}

fn fmt_time(secs: f64) -> String {
    let s = secs.max(0.0) as u32;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{:02}:{:02}", s / 60, s % 60)
    }
}

impl OynaticiApp {
    fn close_by_user(&self) -> ! {
        let pos = self.scr.lock().unwrap_or_else(|e| e.into_inner()).konum;
        emit(OynatmaHali::Kapatildi, pos, self.info.sure, "");
        std::process::exit(0);
    }

    fn time_text(&self, pos: f64) -> String {
        if self.info.sure > 0.0 {
            format!("{} / {}", fmt_time(pos), fmt_time(self.info.sure))
        } else {
            fmt_time(pos)
        }
    }

    /// Oynatılan bölümün oranı (0–1)
    fn ratio(&self, pos: f64) -> f32 {
        if self.info.sure > 0.0 {
            (pos / self.info.sure).clamp(0.0, 1.0) as f32
        } else {
            0.0
        }
    }

    /// Motor, monitör boyutu öğrenilince başlar (görüntü o orana göre çözülür).
    fn start_motor(&mut self, ctx: &egui::Context) {
        let mon = ctx.input(|i| i.viewport().monitor_size).filter(|m| m.x > 1.0);
        if self.info.goruntu && mon.is_none() && self.last_force.elapsed() < Duration::from_secs(1) {
            ctx.request_repaint_after(Duration::from_millis(30));
            return;
        }
        let Some(rx) = self.rx.take() else { return };
        let size = video_size(mon.unwrap_or(vec2(1280.0, 720.0)) * ctx.pixels_per_point());
        let (open, info, scr, ctx) = (self.open.clone(), self.info.clone(), self.scr.clone(), ctx.clone());
        thread::spawn(move || motor(&open, &info, size, &rx, &scr, &ctx));
    }

    fn apply_fullscreen(&mut self, ctx: &egui::Context, want: bool) {
        let mon = ctx.input(|i| i.viewport().monitor_size);
        if want != self.fullscreen {
            self.fullscreen = want;
            self.last_force = Instant::now();
            ctx.send_viewport_cmd(ViewportCommand::Fullscreen(want));
            ctx.send_viewport_cmd(ViewportCommand::Decorations(!want));
            if !want {
                let size = vec2(WINDOW[0], WINDOW[1]);
                ctx.send_viewport_cmd(ViewportCommand::InnerSize(size));
                if let Some(m) = mon {
                    ctx.send_viewport_cmd(ViewportCommand::OuterPosition(((m - size) / 2.0).to_pos2()));
                }
            }
        } else if self.fullscreen && self.last_force.elapsed() > Duration::from_secs(2) {
            // Pencere yöneticisi tam ekranı uygulamadıysa pencere monitör boyutuna zorlanır (kilit ekranındaki gibi).
            self.last_force = Instant::now();
            let cur = ctx.screen_rect().size();
            if let Some(m) = mon.filter(|m| cur.x + 1.0 < m.x || cur.y + 1.0 < m.y) {
                ctx.send_viewport_cmd(ViewportCommand::Fullscreen(true));
                ctx.send_viewport_cmd(ViewportCommand::OuterPosition(pos2(0.0, 0.0)));
                ctx.send_viewport_cmd(ViewportCommand::InnerSize(m));
            }
        }
    }

    fn video_ui(&mut self, ctx: &egui::Context, pos: f64, paused: bool) {
        let now = ctx.input(|i| i.time);
        if ctx.input(|i| i.pointer.delta() != egui::Vec2::ZERO || i.pointer.any_down()) {
            self.last_move = now;
        }
        let bar = paused || now - self.last_move < BAR_SECS;
        if !bar && self.fullscreen {
            ctx.set_cursor_icon(egui::CursorIcon::None);
        }
        egui::CentralPanel::default().frame(egui::Frame::default().fill(Color32::BLACK)).show(ctx, |ui| {
            let rect = ui.max_rect();
            match &self.tex {
                Some(t) => {
                    ui.painter().image(t.id(), fit(rect, t.size()), full_uv(), Color32::WHITE);
                }
                None => {
                    ui.painter().text(rect.center(), Align2::CENTER_CENTER, &self.open.ad, FontId::proportional(24.0), Color32::from_gray(170));
                }
            }
            if !bar {
                return;
            }
            let r = Rect::from_min_max(pos2(rect.left(), rect.bottom() - 44.0), rect.max);
            ui.painter().rect_filled(r, 0.0, Color32::from_black_alpha(190));
            let done = Rect::from_min_size(r.min, vec2(r.width() * self.ratio(pos), 3.0));
            ui.painter().rect_filled(done, 0.0, Color32::from_rgb(70, 150, 240));
            ui.allocate_new_ui(egui::UiBuilder::new().max_rect(r.shrink2(vec2(14.0, 6.0))), |ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if self.open.ayar.kapatilabilir && ui.button(tr!("✖ Kapat")).clicked() {
                        self.close_by_user();
                    }
                    ui.label(RichText::new(self.time_text(pos)).color(Color32::WHITE));
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        let icon = if paused { "⏸" } else { "▶" };
                        ui.add(egui::Label::new(RichText::new(format!("{icon}  {}", self.open.ad)).color(Color32::WHITE)).truncate());
                    });
                });
            });
        });
    }

    fn music_ui(&mut self, ctx: &egui::Context, pos: f64, paused: bool) {
        // Sağ alt köşeye, görev çubuğunun üstüne yerleşir (ekran boyutu ilk karelerde öğrenilir).
        if !self.placed {
            if let Some(m) = ctx.input(|i| i.viewport().monitor_size) {
                ctx.send_viewport_cmd(ViewportCommand::OuterPosition(pos2(m.x - MUSIC_WINDOW[0] - 16.0, m.y - MUSIC_WINDOW[1] - 72.0)));
                self.placed = true;
            }
        }
        egui::CentralPanel::default()
            .frame(egui::Frame::default().fill(Color32::from_rgb(18, 52, 96)).inner_margin(egui::Margin::symmetric(14, 10)))
            .show(ctx, |ui| {
                if ui.interact(ui.max_rect(), ui.id().with("drag"), Sense::click_and_drag()).drag_started() {
                    ctx.send_viewport_cmd(ViewportCommand::StartDrag);
                }
                ui.horizontal(|ui| {
                    ui.label(RichText::new(if paused { "⏸" } else { "🎵" }).size(24.0).color(Color32::WHITE));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if self.open.ayar.kapatilabilir && ui.button("✖").on_hover_text(tr!("Kapat")).clicked() {
                            self.close_by_user();
                        }
                        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                            ui.add(egui::Label::new(RichText::new(&self.open.ad).size(15.0).strong().color(Color32::WHITE)).truncate());
                        });
                    });
                });
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    let w = (ui.available_width() - 120.0).max(60.0);
                    ui.add(egui::ProgressBar::new(self.ratio(pos)).desired_height(6.0).desired_width(w));
                    ui.label(RichText::new(self.time_text(pos)).size(12.0).color(Color32::from_gray(225)));
                });
            });
    }
}

impl eframe::App for OynaticiApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        ctx.request_repaint_after(Duration::from_millis(250));
        if self.rx.is_some() {
            self.start_motor(ctx);
        }
        let (frame, pos, paused, fullscreen) = {
            let mut s = self.scr.lock().unwrap_or_else(|e| e.into_inner());
            (s.frame.take(), s.konum, s.paused, s.fullscreen)
        };
        if let Some(img) = frame {
            match &mut self.tex {
                Some(t) => t.set(img, TextureOptions::LINEAR),
                None => self.tex = Some(ctx.load_texture("video", img, TextureOptions::LINEAR)),
            }
        }
        if self.info.goruntu {
            self.apply_fullscreen(ctx, fullscreen);
            self.video_ui(ctx, pos, paused);
        } else {
            self.music_ui(ctx, pos, paused);
        }
        let esc = self.info.goruntu && ctx.input(|i| i.key_pressed(egui::Key::Escape));
        let close = ctx.input(|i| i.viewport().close_requested());
        if self.open.ayar.kapatilabilir && (esc || close) {
            self.close_by_user();
        } else if close {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ffmpeg_info() {
        let mp4 = "Input #0, mov,mp4, from 'a.mp4':\n  Duration: 01:02:03.50, start: 0.000000, bitrate: 1 kb/s\n  \
                   Stream #0:0[0x1](und): Video: h264 (High), yuv420p, 1280x720\n  Stream #0:1[0x2](und): Audio: aac (LC), 48000 Hz\n";
        assert_eq!(parse_info(mp4), Bilgi { sure: 3723.5, goruntu: true, ses: true });
        let mp3 = "  Duration: 00:03:20.00, start: 0.0\n  Stream #0:0: Audio: mp3, 44100 Hz\n  Stream #0:1: Video: mjpeg, 500x500 (attached pic)\n";
        assert_eq!(parse_info(mp3), Bilgi { sure: 200.0, goruntu: false, ses: true });
        assert_eq!(parse_info("  Duration: N/A, bitrate: N/A\n").sure, 0.0);
        assert_eq!(parse_info("a.mp4: Invalid data found"), Bilgi::default());
    }

    #[test]
    fn gain_and_time() {
        let mut b = 1000i16.to_le_bytes().to_vec();
        let val = |b: &[u8]| i16::from_le_bytes([b[0], b[1]]);
        apply_gain(&mut b, 50);
        assert_eq!(val(&b), 250);
        apply_gain(&mut b, 100);
        assert_eq!(val(&b), 250);
        apply_gain(&mut b, 0);
        assert_eq!(val(&b), 0);
        assert_eq!(fmt_time(65.9), "01:05");
        assert_eq!(fmt_time(3723.0), "1:02:03");
    }

    /// ffmpeg varsa sesli bir video üretir: kareler gerçek hızda gelir, ortadan başlatılabilir, biter.
    #[test]
    fn plays_in_real_time() {
        let ok = ffmpeg_command().arg("-version").stdout(Stdio::null()).stderr(Stdio::null()).status();
        if !ok.is_ok_and(|s| s.success()) {
            assert!(std::env::var_os("KILITX_REQUIRE_FFMPEG").is_none(), "ffmpeg bulunamadı");
            eprintln!("ffmpeg yok, oynatıcı testi atlandı");
            return;
        }
        let dir = std::env::temp_dir().join(format!("kilitx-oynatici-ses-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let clip = dir.join("klip.mkv");
        let made = ffmpeg_command()
            .args(["-nostdin", "-loglevel", "error", "-y", "-f", "lavfi", "-i", "testsrc=duration=3:size=320x240:rate=10"])
            .args(["-f", "lavfi", "-i", "sine=frequency=440:duration=3", "-c:v", "mpeg4", "-c:a", "pcm_s16le"])
            .arg(&clip)
            .status()
            .unwrap();
        assert!(made.success());
        let info = probe(&clip).unwrap();
        assert!(info.goruntu && info.ses && (info.sure - 3.0).abs() < 0.3, "{info:?}");
        let play = |pos: f64| {
            let mut b = Bolum::start(&clip, &info, (160, 120), pos, &Arc::new(AtomicU8::new(0))).unwrap();
            let t = Instant::now();
            let mut frames = 0;
            while !b.ended() && t.elapsed() < Duration::from_secs(20) {
                frames += b.poll().is_some() as u32;
                assert!(!b.failed());
                thread::sleep(Duration::from_millis(5));
            }
            assert!(b.ended());
            (frames, b.saat.start.get().unwrap().elapsed().as_secs_f64())
        };
        let (frames, secs) = play(0.0);
        assert!(frames > 30 && (2.7..4.5).contains(&secs), "{frames} kare, {secs} sn");
        let (_, secs) = play(2.0);
        assert!((0.7..2.5).contains(&secs), "{secs} sn");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
