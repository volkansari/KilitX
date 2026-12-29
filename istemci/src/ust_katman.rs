//! Kilit ekranını bütün pencerelerin üstünde tutar.
//!
//! "Her zaman üstte" bayrağı yalnızca pencere açılırken verilirse, sonradan kendini en üste koyan
//! başka bir program (Görev Yöneticisi, ekran klavyesi, akıllı tahta araçları, bazı oyunlar…) kilit
//! ekranının üstüne çıkar. Kilit ekranını [`koru`] ile açılan ayrı bir iş parçacığı sürekli en üstte tutar;
//! böylece ekranın yeniden çizilmesi beklenmez.
//! - Windows: SetWindowPos(HWND_TOPMOST), en üstteki pencereler katmanının da en üstüne taşır. Buna rağmen
//!   önde kalan pencere (Görev Yöneticisi "her zaman üstte" gibi) simge durumuna küçültülür.
//! - Linux X11: kilit penceresi pencere yöneticisinin dışında açılır (override-redirect; i3lock, xscreensaver
//!   gibi). Yönetilen bir pencere menülerin, bildirimlerin, yüzen araç çubuklarının ve panelin üstüne çıkamaz.
//! - Wayland: programlar pencere sırasını değiştiremez; yapılacak bir şey yok.
//!
//! Kilit açıkken gösterilen tam ekran mesaj yönetilen bir penceredir, kendini [`en_uste_al`] ile öne alır.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use raw_window_handle::{HasWindowHandle, RawWindowHandle};

/// Kilit penceresini en üstte tutan iş parçacığı; bırakılınca durur.
pub struct Koruma(Arc<AtomicBool>);

impl Drop for Koruma {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

/// Kilit penceresini en üstte tutmaya başlar. Pencere daha gösterilmeden, eframe kurucusunda çağrılmalıdır.
pub fn koru(cc: &eframe::CreationContext<'_>) -> Option<Koruma> {
    let h = cc.window_handle().ok()?.as_raw();
    let stop = Arc::new(AtomicBool::new(false));
    imp::koru(h, stop.clone());
    Some(Koruma(stop))
}

/// Pencereyi en üste koyar (odağı çalmadan; odak lock_ui'de ayrıca istenir).
/// Video oynarken kareler sık çizilir; pencere yöneticisini boşuna meşgul etmemek için en fazla 250 ms'de bir.
pub fn en_uste_al(frame: &eframe::Frame) {
    use std::sync::Mutex;
    use std::time::{Duration, Instant};
    static SON: Mutex<Option<Instant>> = Mutex::new(None);
    {
        let mut son = SON.lock().unwrap();
        if son.is_some_and(|t| t.elapsed() < Duration::from_millis(250)) {
            return;
        }
        *son = Some(Instant::now());
    }
    let Ok(h) = frame.window_handle() else { return };
    imp::en_uste_al(h.as_raw());
}

#[cfg(windows)]
mod imp {
    use std::collections::HashMap;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;
    use std::time::Duration;

    use super::RawWindowHandle;
    use windows_sys::Win32::Foundation::{HWND, RECT};
    use windows_sys::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetWindow, GetWindowLongW, GetWindowRect, GetWindowThreadProcessId, IsIconic, IsWindow, IsWindowVisible, SetWindowPos, ShowWindowAsync,
        GWL_STYLE, GW_HWNDPREV, HWND_TOPMOST, SWP_ASYNCWINDOWPOS, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOOWNERZORDER, SWP_NOSIZE, SW_MINIMIZE,
        WS_MINIMIZEBOX,
    };

    const EVERY: Duration = Duration::from_millis(50);
    /// Bu kadar kez önde görülen pencere geri gitmiyor demektir (yaklaşık yarım saniye).
    const STUBBORN: u32 = 10;

    pub fn koru(h: RawWindowHandle, stop: Arc<AtomicBool>) {
        let RawWindowHandle::Win32(w) = h else { return };
        let hwnd = w.hwnd.get();
        std::thread::spawn(move || {
            let mut seen: HashMap<isize, u32> = HashMap::new();
            while !stop.load(Ordering::Relaxed) && unsafe { IsWindow(hwnd as HWND) } != 0 {
                let above = windows_above(hwnd as HWND);
                if !above.is_empty() {
                    unsafe {
                        // ASYNC: kilit ekranı o an çizimle meşgulse bekleme.
                        SetWindowPos(
                            hwnd as HWND,
                            HWND_TOPMOST,
                            0,
                            0,
                            0,
                            0,
                            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_ASYNCWINDOWPOS,
                        );
                    }
                }
                for w in above {
                    let n = seen.entry(w as isize).or_default();
                    *n += 1;
                    if *n >= STUBBORN && unsafe { GetWindowLongW(w, GWL_STYLE) } as u32 & WS_MINIMIZEBOX != 0 {
                        *n = 0;
                        unsafe { ShowWindowAsync(w, SW_MINIMIZE) };
                    }
                }
                std::thread::sleep(EVERY);
            }
        });
    }

    /// Kilit penceresinin önünde gerçekten görünen, başka programlara ait pencereler.
    fn windows_above(hwnd: HWND) -> Vec<HWND> {
        let me = std::process::id();
        let mut out = Vec::new();
        let mut w = hwnd;
        // Sıra gezilirken değişebilir; sonsuz döngüye karşı sınırlı.
        for _ in 0..500 {
            w = unsafe { GetWindow(w, GW_HWNDPREV) };
            if w.is_null() {
                break;
            }
            unsafe {
                if IsWindowVisible(w) == 0 || IsIconic(w) != 0 {
                    continue;
                }
                let mut pid = 0;
                GetWindowThreadProcessId(w, &mut pid);
                let mut r: RECT = std::mem::zeroed();
                let mut cloaked = 0u32;
                DwmGetWindowAttribute(w, DWMWA_CLOAKED as u32, (&mut cloaked as *mut u32).cast(), 4);
                if pid != me && cloaked == 0 && GetWindowRect(w, &mut r) != 0 && r.right > r.left && r.bottom > r.top {
                    out.push(w);
                }
            }
        }
        out
    }

    pub fn en_uste_al(h: RawWindowHandle) {
        let RawWindowHandle::Win32(w) = h else { return };
        let hwnd = w.hwnd.get() as HWND;
        // Zaten en üstte olsa da çağrılır: aynı katmandaki diğer pencerelerin önüne geçirir.
        unsafe {
            SetWindowPos(hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER);
        }
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
mod imp {
    use std::error::Error;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex, OnceLock};
    use std::time::Duration;

    use super::RawWindowHandle;
    use x11rb::connection::Connection;
    use x11rb::protocol::randr::ConnectionExt as _;
    use x11rb::protocol::xproto::{
        AtomEnum, ChangeWindowAttributesAux, ClientMessageEvent, ConfigureWindowAux, ConnectionExt, EventMask, InputFocus, MapState, StackMode,
        Window,
    };
    use x11rb::rust_connection::RustConnection;

    const EVERY: Duration = Duration::from_millis(100);

    fn window_id(h: RawWindowHandle) -> Option<Window> {
        match h {
            RawWindowHandle::Xlib(w) => Some(w.window as Window),
            RawWindowHandle::Xcb(w) => Some(w.window.get()),
            _ => None, // Wayland
        }
    }

    pub fn koru(h: RawWindowHandle, stop: Arc<AtomicBool>) {
        let Some(win) = window_id(h) else { return };
        // Pencere gösterilmeden bitmeli; bu yüzden burada, iş parçacığından önce.
        let guard = Bekci::new(win).map_err(|e| eprintln!("[kilitx-istemci] Kilit ekranı pencere yöneticisinden ayrılamadı: {e}")).ok();
        std::thread::spawn(move || {
            let mut n = 0u32;
            while !stop.load(Ordering::Relaxed) {
                match &guard {
                    // X bağlantısı koptuysa pencere de kalmamıştır.
                    Some(g) if g.tick(n % 20 == 0).is_err() => return,
                    Some(_) => {}
                    None => en_uste_al(h_of(win)),
                }
                n = n.wrapping_add(1);
                std::thread::sleep(EVERY);
            }
        });
    }

    fn h_of(win: Window) -> RawWindowHandle {
        RawWindowHandle::Xlib(raw_window_handle::XlibWindowHandle::new(win.into()))
    }

    /// Pencere yöneticisinin dışındaki kilit penceresi: konumunu, sırasını ve klavye odağını kendisi yönetir.
    struct Bekci {
        conn: RustConnection,
        root: Window,
        win: Window,
    }

    impl Bekci {
        fn new(win: Window) -> Result<Self, Box<dyn Error>> {
            let (conn, screen) = x11rb::connect(None)?;
            let root = conn.setup().roots.get(screen).ok_or("X11 ekranı bulunamadı")?.root;
            conn.change_window_attributes(win, &ChangeWindowAttributesAux::new().override_redirect(1))?.check()?;
            let g = Bekci { conn, root, win };
            g.fit()?;
            Ok(g)
        }

        /// Pencereyi birincil monitöre yayar (tam ekranı artık pencere yöneticisi yapmaz).
        fn fit(&self) -> Result<(), Box<dyn Error>> {
            let monitors = self.conn.randr_get_monitors(self.root, true)?.reply().map(|r| r.monitors).unwrap_or_default();
            let m = monitors.iter().find(|m| m.primary).or(monitors.first());
            let want = match m {
                Some(m) if m.width > 0 && m.height > 0 => (m.x, m.y, m.width, m.height),
                _ => {
                    let r = self.conn.get_geometry(self.root)?.reply()?;
                    (0, 0, r.width, r.height)
                }
            };
            let g = self.conn.get_geometry(self.win)?.reply()?;
            if (g.x, g.y, g.width, g.height) != want {
                let aux = ConfigureWindowAux::new().x(i32::from(want.0)).y(i32::from(want.1)).width(u32::from(want.2)).height(u32::from(want.3));
                self.conn.configure_window(self.win, &aux)?;
                self.conn.flush()?;
            }
            Ok(())
        }

        fn tick(&self, fit: bool) -> Result<(), Box<dyn Error>> {
            // Yanıtı beklenmeyen isteklerin hataları birikmesin.
            while self.conn.poll_for_event()?.is_some() {}
            if self.conn.get_window_attributes(self.win)?.reply()?.map_state != MapState::VIEWABLE {
                return Ok(());
            }
            if fit {
                self.fit()?;
            }
            if self.screensaver_above()? {
                return Ok(());
            }
            self.conn.configure_window(self.win, &ConfigureWindowAux::new().stack_mode(StackMode::ABOVE))?;
            // Yönetilmeyen pencereye odağı pencere yöneticisi vermez; kod klavyeden de yazılabilsin.
            if self.conn.get_input_focus()?.reply()?.focus != self.win {
                self.conn.set_input_focus(InputFocus::PARENT, self.win, x11rb::CURRENT_TIME)?;
            }
            self.conn.flush()?;
            Ok(())
        }

        /// Sistemin kendi ekran kilidi önde mi? O da kendini öne alır; ikisi yarışırsa ekran titrer. Ekran
        /// zaten kilitli olduğundan ona dokunulmaz.
        fn screensaver_above(&self) -> Result<bool, Box<dyn Error>> {
            let children = self.conn.query_tree(self.root)?.reply()?.children;
            for &w in children.iter().rev().take_while(|&&w| w != self.win) {
                // Pencere bu arada kapanmış olabilir.
                let Ok(a) = self.conn.get_window_attributes(w)?.reply() else { continue };
                if a.map_state != MapState::VIEWABLE {
                    continue;
                }
                let Ok(class) = self.conn.get_property(false, w, AtomEnum::WM_CLASS, AtomEnum::STRING, 0, 64)?.reply() else { continue };
                if is_screensaver(&class.value) {
                    return Ok(true);
                }
            }
            Ok(false)
        }
    }

    /// WM_CLASS bir ekran kilidinin mi? (cinnamon-screensaver, mate-screensaver, xscreensaver…)
    fn is_screensaver(class: &[u8]) -> bool {
        String::from_utf8_lossy(class).to_lowercase().contains("screensaver")
    }

    #[cfg(test)]
    mod tests {
        #[test]
        fn screensaver_class() {
            assert!(super::is_screensaver(b"cinnamon-screensaver\0Cinnamon-screensaver\0"));
            assert!(!super::is_screensaver(b"firefox\0Firefox\0") && !super::is_screensaver(b""));
        }
    }

    struct X {
        conn: RustConnection,
        root: Window,
        state: u32,
        above: u32,
        fullscreen: u32,
        restack: u32,
    }

    fn x() -> Option<&'static Mutex<X>> {
        static X: OnceLock<Option<Mutex<X>>> = OnceLock::new();
        X.get_or_init(|| {
            let (conn, screen) = x11rb::connect(None).ok()?;
            let root = conn.setup().roots.get(screen)?.root;
            let atom = |n: &str| Some(conn.intern_atom(false, n.as_bytes()).ok()?.reply().ok()?.atom);
            let (state, above, fullscreen, restack) =
                (atom("_NET_WM_STATE")?, atom("_NET_WM_STATE_ABOVE")?, atom("_NET_WM_STATE_FULLSCREEN")?, atom("_NET_RESTACK_WINDOW")?);
            Some(Mutex::new(X { conn, root, state, above, fullscreen, restack }))
        })
        .as_ref()
    }

    pub fn en_uste_al(h: RawWindowHandle) {
        let Some(win) = window_id(h) else { return };
        let Some(x) = x() else { return };
        let x = x.lock().unwrap();
        let mask = EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY;
        // _NET_WM_STATE ekle(1): ÜSTTE + TAM EKRAN (kaynak 2: kullanıcı aracı değil, sayfalayıcı/araç)
        let ev = ClientMessageEvent::new(32, win, x.state, [1, x.above, x.fullscreen, 2, 0]);
        let _ = x.conn.send_event(false, x.root, mask, ev);
        // Pencere yöneticisinden pencereyi yığının en üstüne almasını iste (EWMH), ayrıca doğrudan da dene.
        let ev = ClientMessageEvent::new(32, win, x.restack, [2, 0, u32::from(StackMode::ABOVE), 0, 0]);
        let _ = x.conn.send_event(false, x.root, mask, ev);
        let _ = x.conn.configure_window(win, &ConfigureWindowAux::new().stack_mode(StackMode::ABOVE));
        let _ = x.conn.flush();
    }
}

#[cfg(not(any(windows, all(unix, not(target_os = "macos")))))]
mod imp {
    pub fn en_uste_al(_: super::RawWindowHandle) {}
    pub fn koru(_: super::RawWindowHandle, _: std::sync::Arc<std::sync::atomic::AtomicBool>) {}
}
