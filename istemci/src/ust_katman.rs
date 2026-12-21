//! Kilit ekranını bütün pencerelerin üstünde tutar.
//!
//! "Her zaman üstte" bayrağı yalnızca pencere açılırken verilirse, sonradan kendini en üste koyan
//! başka bir program (Görev Yöneticisi, ekran klavyesi, akıllı tahta araçları, bazı oyunlar…) kilit
//! ekranının üstüne çıkar. Bu yüzden kilit ekranı kendini düzenli aralıklarla yeniden en üste koyar.
//! - Windows: SetWindowPos(HWND_TOPMOST), en üstteki pencereler katmanının da en üstüne taşır.
//! - Linux X11: _NET_WM_STATE_ABOVE/FULLSCREEN yeniden istenir ve pencere yığının en üstüne alınır.
//! - Wayland: programlar pencere sırasını değiştiremez; yapılacak bir şey yok.

use raw_window_handle::{HasWindowHandle, RawWindowHandle};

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
    use super::RawWindowHandle;
    use windows_sys::Win32::UI::WindowsAndMessaging::{SetWindowPos, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOOWNERZORDER};

    pub fn en_uste_al(h: RawWindowHandle) {
        let RawWindowHandle::Win32(w) = h else { return };
        let hwnd = w.hwnd.get() as windows_sys::Win32::Foundation::HWND;
        // Zaten en üstte olsa da çağrılır: aynı katmandaki diğer pencerelerin önüne geçirir.
        unsafe {
            SetWindowPos(hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER);
        }
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
mod imp {
    use super::RawWindowHandle;
    use std::sync::{Mutex, OnceLock};
    use x11rb::connection::Connection;
    use x11rb::protocol::xproto::{
        ClientMessageEvent, ConfigureWindowAux, ConnectionExt, EventMask, StackMode, Window,
    };
    use x11rb::rust_connection::RustConnection;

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
        let win: Window = match h {
            RawWindowHandle::Xlib(w) => w.window as Window,
            RawWindowHandle::Xcb(w) => w.window.get(),
            _ => return, // Wayland
        };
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
}
