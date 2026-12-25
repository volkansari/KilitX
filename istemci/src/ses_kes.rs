//! Kilitliyken dışarıya ses veren programlar: önce medya denetimiyle (Windows'ta sistem medya
//! denetimleri, Linux'ta MPRIS) duraklatılır; birkaç saniye sonra hâlâ ses veriyorsa program (süreç
//! ağacıyla) kapatılır. Kapatılması sistemi bozacak süreçler (Gezgin, ses sunucusu...) ve
//! kapatılamayanlar (ör. yönetici yetkisiyle çalışanlar) kapatılmaz; kilit süresince sesleri kısılır,
//! kilit açılınca geri açılır.
//!
//! KilitX'in kendi sesleri (kilit ekranındaki video, zil) dokunulmaz: bu sürecin ve alt süreçlerinin
//! sesleri sayılmaz.

use std::collections::HashMap;
use std::thread;
use std::time::{Duration, Instant};

use kilitx_common::tr;
use sysinfo::{Pid, ProcessesToUpdate, System};

/// Duraklatma isteğinden sonra programa tanınan süre; sonra hâlâ ses veriyorsa kapatılır.
const SURE: Duration = Duration::from_secs(5);
/// Müzikteki kısa sessizlikler sayacı sıfırlamasın.
const SESSIZLIK_PAYI: Duration = Duration::from_secs(3);

/// Kapatılmayan, yalnızca susturulan süreçler (küçük harf, `.exe` olmadan).
const SISTEM: &[&str] = &[
    // Windows
    "system",
    "explorer",
    "svchost",
    "audiodg",
    "csrss",
    "winlogon",
    "dwm",
    "lsass",
    "services",
    "sihost",
    "shellexperiencehost",
    "startmenuexperiencehost",
    "searchhost",
    "runtimebroker",
    // Linux
    "systemd",
    "pulseaudio",
    "pipewire",
    "pipewire-pulse",
    "wireplumber",
    "xorg",
    "gnome-shell",
    "cinnamon",
    "muffin",
    "plasmashell",
    "kwin_x11",
    "kwin_wayland",
    "xfwm4",
    "xfce4-panel",
    "mate-panel",
    "marco",
    "lightdm",
    "gdm",
    "gdm3",
];

fn norm(name: &str) -> String {
    let n = name.trim().to_lowercase();
    n.strip_suffix(".exe").map(str::to_string).unwrap_or(n)
}

/// Kilit izleyicisini başlatır. `kilitli`: kilitli ve ayar açık mı; `log`: olay günlüğü.
pub fn baslat(kilitli: impl Fn() -> bool + Send + 'static, log: impl Fn(String) + Send + 'static) {
    thread::spawn(move || {
        platform::hazirla();
        let mut izleyici = Izleyici::default();
        loop {
            thread::sleep(Duration::from_secs(1));
            izleyici.adim(kilitli(), &log);
        }
    });
}

#[derive(Default)]
struct Izleyici {
    sys: System,
    etkin: bool,
    son_duraklatma: Option<Instant>,
    /// Ses veren süreç -> (ilk, son görülme)
    gorulen: HashMap<u32, (Instant, Instant)>,
    /// Kilit süresince sesi kısılan (kapatılmayan ya da kapatılamayan) süreçler
    susturulan: Vec<u32>,
    /// Kapatılmaya çalışılan süreçler ve ne zaman
    kapatilan: HashMap<u32, Instant>,
}

impl Izleyici {
    fn adim(&mut self, kilitli: bool, log: &dyn Fn(String)) {
        if !kilitli {
            if self.etkin {
                self.etkin = false;
                self.gorulen.clear();
                self.kapatilan.clear();
                if !self.susturulan.is_empty() {
                    platform::sustur(&self.susturulan, false);
                    self.susturulan.clear();
                }
            }
            return;
        }
        if !self.etkin {
            self.etkin = true;
            self.duraklat(log);
        }

        let mut sesli = platform::sesli();
        sesli.retain(|pid| !self.susturulan.contains(pid));
        if !sesli.is_empty() {
            self.sys.refresh_processes(ProcessesToUpdate::All, true);
            let me = std::process::id();
            sesli.retain(|&pid| !bizim(&self.sys, pid, me));
        }

        let now = Instant::now();
        let mut yeni = false;
        for &pid in &sesli {
            self.gorulen
                .entry(pid)
                .and_modify(|e| e.1 = now)
                .or_insert_with(|| {
                    yeni = true;
                    (now, now)
                });
        }
        self.gorulen.retain(|_, e| now.duration_since(e.1) < SESSIZLIK_PAYI);
        // Kilitliyken yeni başlayan ses: önce duraklatma denenir.
        if yeni && self.son_duraklatma.is_none_or(|t| t.elapsed() > Duration::from_secs(2)) {
            self.duraklat(log);
        }

        // Kapatılmaya çalışılıp hâlâ ses veren (ör. yönetici yetkisiyle çalışan) süreçler beklemeden susturulur.
        let direnen: Vec<u32> = sesli
            .iter()
            .copied()
            .filter(|pid| self.kapatilan.get(pid).is_some_and(|t| now.duration_since(*t) >= Duration::from_secs(1)))
            .collect();
        let suresi_dolan: Vec<u32> = self
            .gorulen
            .iter()
            .filter(|(pid, (ilk, _))| now.duration_since(*ilk) >= SURE && sesli.contains(pid) && !direnen.contains(pid))
            .map(|(&pid, _)| pid)
            .collect();
        if suresi_dolan.is_empty() && direnen.is_empty() {
            return;
        }
        let mut kapatilan = Vec::new();
        let mut susturulacak = direnen;
        for pid in suresi_dolan {
            self.gorulen.remove(&pid);
            let Some(p) = self.sys.process(Pid::from_u32(pid)) else { continue };
            let ad = p.name().to_string_lossy().to_string();
            if SISTEM.contains(&norm(&ad).as_str()) {
                susturulacak.push(pid);
            } else if agaci_kapat(&self.sys, pid) {
                self.kapatilan.insert(pid, now);
                kapatilan.push(ad);
            } else {
                // Kapatılamadı: sesi sıfırlanır.
                susturulacak.push(pid);
            }
        }
        if !susturulacak.is_empty() {
            let mut adlar = Vec::new();
            for &pid in &susturulacak {
                self.gorulen.remove(&pid);
                self.kapatilan.remove(&pid);
                if !self.susturulan.contains(&pid) {
                    self.susturulan.push(pid);
                }
                if let Some(p) = self.sys.process(Pid::from_u32(pid)) {
                    adlar.push(p.name().to_string_lossy().to_string());
                }
            }
            platform::sustur(&susturulacak, true);
            adlar.sort();
            adlar.dedup();
            log(tr!("Kilitliyken ses veren program kapatılamadığı için sesi kısıldı: {programlar}", programlar = adlar.join(", ")).into());
        }
        if !kapatilan.is_empty() {
            kapatilan.sort();
            kapatilan.dedup();
            log(tr!("Kilitliyken ses veren program durmadığı için kapatıldı: {programlar}", programlar = kapatilan.join(", ")).into());
        }
    }

    fn duraklat(&mut self, log: &dyn Fn(String)) {
        self.son_duraklatma = Some(Instant::now());
        let adlar = platform::duraklat();
        if !adlar.is_empty() {
            log(tr!("Kilitlendiği için ses durduruldu: {programlar}", programlar = adlar.join(", ")).into());
        }
    }
}

fn ebeveyn(sys: &System, pid: u32) -> Option<u32> {
    sys.process(Pid::from_u32(pid))?.parent().map(|p| p.as_u32())
}

/// KilitX'in kendi süreci, alt süreçleri (kilit ekranı, oynatıcı, zil) ya da başka bir KilitX süreci mi?
fn bizim(sys: &System, pid: u32, me: u32) -> bool {
    let mut cur = pid;
    for _ in 0..64 {
        if cur == me {
            return true;
        }
        if let Some(p) = sys.process(Pid::from_u32(cur)) {
            if kilitx_common::uygulama::korunan(&p.name().to_string_lossy()) {
                return true;
            }
        }
        match ebeveyn(sys, cur) {
            Some(up) if up != cur => cur = up,
            _ => return false,
        }
    }
    false
}

/// Programın tamamını kapatır: aynı adlı en üstteki süreç ve onun bütün alt süreçleri (tarayıcılarda
/// sesi ayrı bir yardımcı süreç çalar; yalnızca onu kapatmak yetmez, yeniden başlatılır).
fn agaci_kapat(sys: &System, pid: u32) -> bool {
    let ad = |p: u32| sys.process(Pid::from_u32(p)).map(|p| p.name().to_os_string());
    let Some(isim) = ad(pid) else { return false };
    let mut kok = pid;
    for _ in 0..64 {
        match ebeveyn(sys, kok) {
            Some(up) if up != kok && ad(up).as_ref() == Some(&isim) => kok = up,
            _ => break,
        }
    }
    let altinda = |mut cur: u32| {
        for _ in 0..64 {
            if cur == kok {
                return true;
            }
            match ebeveyn(sys, cur) {
                Some(up) if up != cur => cur = up,
                _ => return false,
            }
        }
        false
    };
    let mut ok = false;
    for (p, proc_) in sys.processes() {
        if altinda(p.as_u32()) && proc_.kill() {
            ok = true;
        }
    }
    ok
}

#[cfg(windows)]
mod platform {
    use windows::core::{Interface, HRESULT};
    use windows::Win32::Foundation::BOOL;
    use windows::Media::Control::{GlobalSystemMediaTransportControlsSessionManager, GlobalSystemMediaTransportControlsSessionPlaybackStatus};
    use windows::Win32::Media::Audio::Endpoints::{IAudioEndpointVolume, IAudioMeterInformation};
    use windows::Win32::Media::Audio::*;
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED};

    /// Bu düzeyin altındaki tepe değer sessizlik sayılır.
    const ESIK: f32 = 0.001;

    pub fn hazirla() {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
    }

    /// Etkin çıkış aygıtlarındaki uygulama ses oturumları (sistem sesleri hariç). Sesi kapalı
    /// aygıtlar `atla_kapali` ile atlanır.
    fn oturumlar(atla_kapali: bool, mut f: impl FnMut(u32, &IAudioSessionControl2)) {
        unsafe {
            let Ok(en) = CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL) else { return };
            let Ok(devs) = en.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE) else { return };
            for i in 0..devs.GetCount().unwrap_or(0) {
                let Ok(dev) = devs.Item(i) else { continue };
                if atla_kapali {
                    let kapali = dev
                        .Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None)
                        .and_then(|v| v.GetMute())
                        .is_ok_and(|m| m.as_bool());
                    if kapali {
                        continue;
                    }
                }
                let Ok(mgr) = dev.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None) else { continue };
                let Ok(list) = mgr.GetSessionEnumerator() else { continue };
                for j in 0..list.GetCount().unwrap_or(0) {
                    let Ok(s) = list.GetSession(j) else { continue };
                    let Ok(s2) = s.cast::<IAudioSessionControl2>() else { continue };
                    if s2.IsSystemSoundsSession() == HRESULT(0) {
                        continue;
                    }
                    match s2.GetProcessId() {
                        Ok(pid) if pid > 4 => f(pid, &s2),
                        _ => {}
                    }
                }
            }
        }
    }

    /// Şu an duyulur ses veren süreçler.
    pub fn sesli() -> Vec<u32> {
        let mut v = Vec::new();
        oturumlar(true, |pid, s| unsafe {
            if s.GetState().ok() != Some(AudioSessionStateActive) {
                return;
            }
            if let Ok(vol) = s.cast::<ISimpleAudioVolume>() {
                if vol.GetMute().is_ok_and(|m| m.as_bool()) || vol.GetMasterVolume().is_ok_and(|x| x <= 0.0) {
                    return;
                }
            }
            let tepe = s.cast::<IAudioMeterInformation>().and_then(|m| m.GetPeakValue()).unwrap_or(0.0);
            if tepe > ESIK {
                v.push(pid);
            }
        });
        v.sort_unstable();
        v.dedup();
        v
    }

    pub fn sustur(pids: &[u32], kapat: bool) {
        oturumlar(false, |pid, s| unsafe {
            if pids.contains(&pid) {
                if let Ok(vol) = s.cast::<ISimpleAudioVolume>() {
                    let _ = vol.SetMute(BOOL::from(kapat), std::ptr::null());
                }
            }
        });
    }

    /// Çalan medya oturumlarını (tarayıcı, Spotify, Medya Oynatıcı...) duraklatır; duraklatılanların adları.
    pub fn duraklat() -> Vec<String> {
        let mut adlar = Vec::new();
        let Ok(m) = GlobalSystemMediaTransportControlsSessionManager::RequestAsync().and_then(|op| op.get()) else {
            return adlar;
        };
        let Ok(list) = m.GetSessions() else { return adlar };
        for i in 0..list.Size().unwrap_or(0) {
            let Ok(s) = list.GetAt(i) else { continue };
            let caliyor = s
                .GetPlaybackInfo()
                .and_then(|p| p.PlaybackStatus())
                .is_ok_and(|st| st == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing);
            if caliyor && s.TryPauseAsync().and_then(|op| op.get()).unwrap_or(false) {
                adlar.push(s.SourceAppUserModelId().map(|h| super::uygulama_adi(&h.to_string())).unwrap_or_default());
            }
        }
        adlar
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
mod platform {
    use std::process::{Command, Stdio};

    pub fn hazirla() {}

    /// Ses sunucusundaki çalan (duraklatılmamış, susturulmamış) akışlar: (akış no, süreç).
    /// PulseAudio ve PipeWire (pipewire-pulse) aynı çıktıyı verir.
    fn akislar() -> Vec<(u32, u32)> {
        let Ok(out) = Command::new("pactl")
            .args(["list", "sink-inputs"])
            .env("LC_ALL", "C")
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
        else {
            return Vec::new();
        };
        super::pactl_akislar(&String::from_utf8_lossy(&out.stdout))
    }

    pub fn sesli() -> Vec<u32> {
        let mut v: Vec<u32> = akislar().into_iter().map(|(_, pid)| pid).collect();
        v.sort_unstable();
        v.dedup();
        v
    }

    pub fn sustur(pids: &[u32], kapat: bool) {
        let Ok(out) = Command::new("pactl").args(["list", "sink-inputs"]).env("LC_ALL", "C").stderr(Stdio::null()).output() else {
            return;
        };
        for (no, pid) in super::pactl_tum_akislar(&String::from_utf8_lossy(&out.stdout)) {
            if pids.contains(&pid) {
                let _ = Command::new("pactl")
                    .args(["set-sink-input-mute", &no.to_string(), if kapat { "1" } else { "0" }])
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status();
            }
        }
    }

    /// Çalan MPRIS oynatıcılarını (tarayıcı, VLC, Rhythmbox...) duraklatır; duraklatılanların adları.
    pub fn duraklat() -> Vec<String> {
        let mut adlar = Vec::new();
        let Ok(conn) = zbus::blocking::Connection::session() else { return adlar };
        let Ok(dbus) = zbus::blocking::fdo::DBusProxy::new(&conn) else { return adlar };
        let Ok(names) = dbus.list_names() else { return adlar };
        for name in names {
            let Some(oynatici) = name.as_str().strip_prefix("org.mpris.MediaPlayer2.") else { continue };
            let Ok(p) = zbus::blocking::Proxy::new(&conn, name.as_str(), "/org/mpris/MediaPlayer2", "org.mpris.MediaPlayer2.Player")
            else {
                continue;
            };
            let caliyor = p.get_property::<String>("PlaybackStatus").is_ok_and(|s| s == "Playing");
            if caliyor && p.call_method("Pause", &()).is_ok() {
                adlar.push(super::uygulama_adi(oynatici));
            }
        }
        adlar
    }
}

#[cfg(not(any(windows, all(unix, not(target_os = "macos")))))]
mod platform {
    pub fn hazirla() {}
    pub fn sesli() -> Vec<u32> {
        Vec::new()
    }
    pub fn sustur(_: &[u32], _: bool) {}
    pub fn duraklat() -> Vec<String> {
        Vec::new()
    }
}

/// Medya oturumu kimliğinden okunur ad: "Microsoft.ZuneMusic_8wekyb3d8bbwe!Microsoft.ZuneMusic" ->
/// "Microsoft.ZuneMusic", "chrome.exe" -> "chrome", "chromium.instance1234" -> "chromium".
#[cfg_attr(not(any(windows, all(unix, not(target_os = "macos")))), allow(dead_code))]
fn uygulama_adi(id: &str) -> String {
    let s = id.rsplit(['\\', '/']).next().unwrap_or(id);
    let s = s.split('!').next().unwrap_or(s);
    let s = s.split('_').next().unwrap_or(s);
    let s = s.split(".instance").next().unwrap_or(s);
    s.strip_suffix(".exe").or_else(|| s.strip_suffix(".EXE")).unwrap_or(s).to_string()
}

/// `pactl list sink-inputs` çıktısındaki akışlar: (akış no, süreç no, çalıyor mu).
#[cfg_attr(not(all(unix, not(target_os = "macos"))), allow(dead_code))]
fn pactl_parcala(out: &str) -> Vec<(u32, u32, bool)> {
    let mut v = Vec::new();
    let mut cur: Option<(u32, Option<u32>, bool, bool)> = None; // no, pid, duraklatılmış, susturulmuş
    let bitir = |c: Option<(u32, Option<u32>, bool, bool)>, v: &mut Vec<_>| {
        if let Some((no, Some(pid), corked, muted)) = c {
            v.push((no, pid, !corked && !muted));
        }
    };
    for line in out.lines() {
        let t = line.trim();
        if let Some(no) = t.strip_prefix("Sink Input #") {
            bitir(cur.take(), &mut v);
            cur = no.trim().parse().ok().map(|no| (no, None, false, false));
        } else if let Some(c) = &mut cur {
            if let Some(x) = t.strip_prefix("Corked:") {
                c.2 = x.trim() == "yes";
            } else if let Some(x) = t.strip_prefix("Mute:") {
                c.3 = x.trim() == "yes";
            } else if let Some(x) = t.strip_prefix("application.process.id = ") {
                c.1 = x.trim().trim_matches('"').parse().ok();
            }
        }
    }
    bitir(cur, &mut v);
    v
}

#[cfg_attr(not(all(unix, not(target_os = "macos"))), allow(dead_code))]
fn pactl_akislar(out: &str) -> Vec<(u32, u32)> {
    pactl_parcala(out).into_iter().filter(|a| a.2).map(|(no, pid, _)| (no, pid)).collect()
}

#[cfg_attr(not(all(unix, not(target_os = "macos"))), allow(dead_code))]
fn pactl_tum_akislar(out: &str) -> Vec<(u32, u32)> {
    pactl_parcala(out).into_iter().map(|(no, pid, _)| (no, pid)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pactl_output() {
        let out = "Sink Input #42\n\tDriver: protocol-native.c\n\tCorked: no\n\tMute: no\n\tProperties:\n\
                   \t\tapplication.name = \"Firefox\"\n\t\tapplication.process.id = \"1234\"\n\n\
                   Sink Input #43\n\tCorked: yes\n\tMute: no\n\tProperties:\n\t\tapplication.process.id = \"77\"\n\n\
                   Sink Input #44\n\tCorked: no\n\tMute: yes\n\tProperties:\n\t\tapplication.process.id = \"88\"\n\n\
                   Sink Input #45\n\tCorked: no\n\tMute: no\n\tProperties:\n\t\tapplication.name = \"x\"\n";
        assert_eq!(pactl_akislar(out), vec![(42, 1234)]);
        assert_eq!(pactl_tum_akislar(out), vec![(42, 1234), (43, 77), (44, 88)]);
    }

    #[test]
    fn app_names() {
        assert_eq!(uygulama_adi("Microsoft.ZuneMusic_8wekyb3d8bbwe!Microsoft.ZuneMusic"), "Microsoft.ZuneMusic");
        assert_eq!(uygulama_adi("chrome.exe"), "chrome");
        assert_eq!(uygulama_adi(r"C:\Program Files\VLC\vlc.exe"), "vlc");
        assert_eq!(uygulama_adi("chromium.instance1234"), "chromium");
        assert_eq!(uygulama_adi("vlc"), "vlc");
    }

    #[test]
    fn system_processes_are_not_killed() {
        assert!(SISTEM.contains(&norm("Explorer.EXE").as_str()));
        assert!(SISTEM.contains(&norm("pipewire").as_str()));
        assert!(!SISTEM.contains(&norm("chrome.exe").as_str()));
    }
}
