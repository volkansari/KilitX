//! Linux bildirim alanı simgesi: D-Bus üzerinden StatusNotifierItem ve com.canonical.dbusmenu.
//! Cinnamon (xapp-sn-watcher), KDE ve XFCE doğrudan gösterir; GNOME'da AppIndicator eklentisi gerekir.
//!
//! Masaüstünün bildirim alanı oturum açılırken istemciden sonra başlayabilir ya da yeniden
//! başlayabilir; bu yüzden düzenli olarak bakılır ve sahibi değiştikçe simge yeniden kaydedilir.

use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Arc;
use std::time::Duration;

use zbus::blocking::{connection, Connection};
use zbus::object_server::SignalEmitter;
use zbus::zvariant::{ObjectPath, OwnedValue, Value};

use super::{action, menu_items, Action, Tray};

const ITEM_PATH: &str = "/StatusNotifierItem";
const MENU_PATH: &str = "/MenuBar";
const WATCHER: &str = "org.kde.StatusNotifierWatcher";
const ICON_NAME: &str = "lab-kilit";
/// Durum metni ve bildirim alanının varlığı bu aralıkla yenilenir.
const REFRESH: Duration = Duration::from_secs(5);

/// (genişlik, yükseklik, ARGB32 pikseller; ağ bayt sırası)
type Pixmap = (i32, i32, Vec<u8>);
type Props = HashMap<String, Value<'static>>;
/// Menü düğümü: (kimlik, özellikler, alt düğümler)
type Node = (i32, Props, Vec<Value<'static>>);

struct Item {
    tray: Arc<Tray>,
    icon_name: &'static str,
    pixmaps: Vec<Pixmap>,
}

#[zbus::interface(name = "org.kde.StatusNotifierItem")]
impl Item {
    #[zbus(property)]
    fn category(&self) -> &str {
        "ApplicationStatus"
    }
    #[zbus(property)]
    fn id(&self) -> &str {
        "kilitx"
    }
    #[zbus(property)]
    fn title(&self) -> &str {
        "KilitX"
    }
    #[zbus(property)]
    fn status(&self) -> &str {
        "Active"
    }
    #[zbus(property)]
    fn window_id(&self) -> i32 {
        0
    }
    #[zbus(property)]
    fn icon_name(&self) -> &str {
        self.icon_name
    }
    #[zbus(property)]
    fn icon_pixmap(&self) -> Vec<Pixmap> {
        self.pixmaps.clone()
    }
    #[zbus(property)]
    fn icon_theme_path(&self) -> &str {
        ""
    }
    #[zbus(property)]
    fn tool_tip(&self) -> (String, Vec<Pixmap>, String, String) {
        let text = (self.tray.tooltip)();
        let (title, body) = text.split_once('\n').unwrap_or((&text, ""));
        (String::new(), Vec::new(), title.into(), body.into())
    }
    /// KDE'de sol tıklama da menüyü açar (Cinnamon bunu yok sayıp `Activate` çağırır).
    #[zbus(property)]
    fn item_is_menu(&self) -> bool {
        true
    }
    #[zbus(property)]
    fn menu(&self) -> ObjectPath<'static> {
        ObjectPath::from_static_str_unchecked(MENU_PATH)
    }

    fn activate(&self, _x: i32, _y: i32) {
        (self.tray.run)(Action::Window);
    }
    fn secondary_activate(&self, _x: i32, _y: i32) {}
    fn context_menu(&self, _x: i32, _y: i32) {}
    fn scroll(&self, _delta: i32, _orientation: &str) {}

    #[zbus(signal)]
    async fn new_tool_tip(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;
}

struct Menu {
    tray: Arc<Tray>,
    /// Menüyü gösteren programa son bildirilen "Kilitle etkin" durumu
    can_lock: AtomicBool,
    revision: AtomicU32,
}

impl Menu {
    /// "Kilitle"nin etkinliği son bildirilenden farklıysa günceller ve `true` döner.
    fn refresh(&self) -> bool {
        let now = (self.tray.can_lock)();
        let changed = self.can_lock.swap(now, Ordering::SeqCst) != now;
        if changed {
            self.revision.fetch_add(1, Ordering::SeqCst);
        }
        changed
    }

    fn children(&self) -> Vec<(i32, Props)> {
        let items = menu_items(self.can_lock.load(Ordering::SeqCst));
        items
            .into_iter()
            .enumerate()
            .map(|(i, item)| match item {
                // Ayraç kimliği işlerin kimlikleriyle çakışmaz.
                None => (100 + i as i32, Props::from([("type".into(), Value::from("separator"))])),
                Some((a, text, enabled)) => {
                    // Menüyü masaüstü çizer; emoji yazı tipi olmayan kurulumda kutu görünmesin.
                    let label = text.trim_start_matches(|c: char| !c.is_alphanumeric() || c == 'ℹ').to_string();
                    (a as i32, Props::from([("label".into(), Value::from(label)), ("enabled".into(), Value::from(enabled))]))
                }
            })
            .collect()
    }

    fn props(&self, id: i32) -> Option<Props> {
        if id == 0 {
            return Some(Props::from([("children-display".into(), Value::from("submenu"))]));
        }
        self.children().into_iter().find(|(i, _)| *i == id).map(|(_, p)| p)
    }

    fn clicked(&self, id: i32, event: &str) {
        if event == "clicked" {
            if let Some(a) = action(id) {
                (self.tray.run)(a);
            }
        }
    }
}

#[zbus::interface(name = "com.canonical.dbusmenu")]
impl Menu {
    #[zbus(property)]
    fn version(&self) -> u32 {
        3
    }
    #[zbus(property)]
    fn text_direction(&self) -> &str {
        "ltr"
    }
    #[zbus(property)]
    fn status(&self) -> &str {
        "normal"
    }
    #[zbus(property)]
    fn icon_theme_path(&self) -> Vec<String> {
        Vec::new()
    }

    fn get_layout(&self, parent_id: i32, recursion_depth: i32, _property_names: Vec<String>) -> zbus::fdo::Result<(u32, Node)> {
        self.refresh();
        let props = self.props(parent_id).ok_or_else(|| zbus::fdo::Error::InvalidArgs("id".into()))?;
        let children = if parent_id == 0 && recursion_depth != 0 {
            self.children().into_iter().map(|(id, p)| Value::from((id, p, Vec::<Value<'static>>::new()))).collect()
        } else {
            Vec::new()
        };
        Ok((self.revision.load(Ordering::SeqCst), (parent_id, props, children)))
    }

    fn get_group_properties(&self, ids: Vec<i32>, _property_names: Vec<String>) -> Vec<(i32, Props)> {
        if ids.is_empty() {
            return self.children();
        }
        ids.into_iter().filter_map(|id| Some((id, self.props(id)?))).collect()
    }

    fn get_property(&self, id: i32, name: &str) -> zbus::fdo::Result<Value<'static>> {
        self.props(id).and_then(|mut p| p.remove(name)).ok_or_else(|| zbus::fdo::Error::InvalidArgs(name.into()))
    }

    fn event(&self, id: i32, event_id: &str, _data: Value<'_>, _timestamp: u32) {
        self.clicked(id, event_id);
    }

    fn event_group(&self, events: Vec<(i32, String, OwnedValue, u32)>) -> Vec<i32> {
        for (id, event, ..) in &events {
            self.clicked(*id, event);
        }
        Vec::new()
    }

    /// `true`: menü gösterilmeden yeniden okunmalı.
    fn about_to_show(&self, _id: i32) -> bool {
        self.refresh()
    }

    fn about_to_show_group(&self, ids: Vec<i32>) -> (Vec<i32>, Vec<i32>) {
        (if self.refresh() { ids } else { Vec::new() }, Vec::new())
    }

    #[zbus(signal)]
    async fn layout_updated(emitter: &SignalEmitter<'_>, revision: u32, parent: i32) -> zbus::Result<()>;
}

/// Simgenin pikselleri (simge teması kurulu değilse kullanılır).
fn pixmaps() -> Vec<Pixmap> {
    let Some(img) = kilitx_common::ikon::rgba().and_then(|(px, w, h)| image::RgbaImage::from_raw(w, h, px)) else {
        return Vec::new();
    };
    [24u32, 48]
        .into_iter()
        .map(|n| {
            let small = image::imageops::resize(&img, n, n, image::imageops::FilterType::Triangle);
            let argb = small.pixels().flat_map(|p| [p[3], p[0], p[1], p[2]]).collect();
            (n as i32, n as i32, argb)
        })
        .collect()
}

/// Simge ve menü nesnelerini bağlantıya ekler.
fn export<'a>(builder: connection::Builder<'a>, tray: &Arc<Tray>) -> zbus::Result<connection::Builder<'a>> {
    // Tema simgesi yalnızca paketle kurulduysa: KDE, bulunamayan adın yerine pikselleri kullanmaz.
    let installed = Path::new("/usr/share/icons/hicolor/48x48/apps/lab-kilit.png").exists();
    let item = Item { tray: tray.clone(), icon_name: if installed { ICON_NAME } else { "" }, pixmaps: pixmaps() };
    let can_lock = AtomicBool::new((tray.can_lock)());
    let menu = Menu { tray: tray.clone(), can_lock, revision: AtomicU32::new(1) };
    builder.serve_at(ITEM_PATH, item)?.serve_at(MENU_PATH, menu)
}

/// Bağlantı kopana kadar simgeyi kayıtlı ve güncel tutar.
fn serve(tray: &Arc<Tray>) -> zbus::Result<()> {
    let conn: Connection = export(connection::Builder::session()?, tray)?.build()?;
    let item = conn.object_server().interface::<_, Item>(ITEM_PATH)?;
    let menu = conn.object_server().interface::<_, Menu>(MENU_PATH)?;
    let mut registered_at: Option<String> = None;
    let mut tooltip = String::new();
    loop {
        let dbus = Some("org.freedesktop.DBus");
        let owner = match conn.call_method(dbus, "/org/freedesktop/DBus", dbus, "GetNameOwner", &(WATCHER,)) {
            Ok(m) => Some(m.body().deserialize::<String>()?),
            // Bildirim alanı (henüz) yok
            Err(zbus::Error::MethodError(..)) => None,
            Err(e) => return Err(e),
        };
        if owner != registered_at {
            registered_at = owner.filter(|_| {
                conn.call_method(Some(WATCHER), "/StatusNotifierWatcher", Some(WATCHER), "RegisterStatusNotifierItem", &(ITEM_PATH,))
                    .inspect_err(|e| eprintln!("[lab-istemci] Bildirim alanı simgesi kaydedilemedi: {e}"))
                    .is_ok()
            });
        }
        let now = (tray.tooltip)();
        if now != tooltip {
            tooltip = now;
            zbus::block_on(Item::new_tool_tip(item.signal_emitter()))?;
        }
        let changed = {
            let m = menu.get();
            m.refresh().then(|| m.revision.load(Ordering::SeqCst))
        };
        if let Some(rev) = changed {
            zbus::block_on(Menu::layout_updated(menu.signal_emitter(), rev, 0))?;
        }
        std::thread::sleep(REFRESH);
    }
}

/// Simgeyi ayrı bir iş parçacığında yayınlar; oturum veri yolu yoksa ya da koparsa yeniden dener.
pub fn start(tray: Tray) {
    let tray = Arc::new(tray);
    std::thread::spawn(move || {
        let mut reported = false;
        loop {
            if let Err(e) = serve(&tray) {
                if !reported {
                    eprintln!("[lab-istemci] Bildirim alanı simgesi gösterilemiyor (D-Bus): {e}");
                    reported = true;
                }
            }
            std::thread::sleep(REFRESH * 2);
        }
    });
}
