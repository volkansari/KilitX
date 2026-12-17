#!/usr/bin/env python3
"""Bildirim alanı simgesini Cinnamon'un kendi bileşeniyle (xapp-sn-watcher) dener.

Kurulu kilitx-istemci'yi çalıştırır ve şunları denetler: simge bildirim alanı sonradan açılsa da ve
yeniden başlasa da görünür; menü libdbusmenu ile okunur; "Dosyalar" KilitX klasörünü açar;
kilidi açacak bir yol yokken "Kilitle" etkin değildir.

Çalıştırma (root, sanal ekran ve ayrı D-Bus oturumuyla):
  XDG_CURRENT_DESKTOP=X-Cinnamon xvfb-run -a dbus-run-session -- python3 .github/tepsi-testi.py
"""
import os
import subprocess
import sys
import tempfile
import time

import gi

gi.require_version("XApp", "1.0")
gi.require_version("Dbusmenu", "0.4")
from gi.repository import Dbusmenu, Gio, GLib, XApp  # noqa: E402

WATCHER_BIN = "/usr/libexec/xapps/sn-watcher/xapp-sn-watcher"
WATCHER = "org.kde.StatusNotifierWatcher"


def fail(msg):
    sys.exit(f"error: tepsi testi: {msg}")


def wait(what, cond, seconds=30):
    """Ana döngüyü çalıştırarak koşulu bekler."""
    ctx, end = GLib.MainContext.default(), time.time() + seconds
    while time.time() < end:
        while ctx.iteration(False):
            pass
        value = cond()
        if value:
            print("tamam:", what, flush=True)
            return value
        time.sleep(0.1)
    fail(f"{what} (süre doldu)")


def main():
    tmp = tempfile.mkdtemp()
    opened = os.path.join(tmp, "acilan")
    # Klasörü açan program yerine, kendisine verilen yolu yazan betik.
    with open(os.path.join(tmp, "xdg-open"), "w") as f:
        f.write(f'#!/bin/sh\necho "$1" > {opened}\n')
    os.chmod(os.path.join(tmp, "xdg-open"), 0o755)
    home = os.path.join(tmp, "ev")
    # 1.19 ve öncesinin klasörü: içindekilerle birlikte KilitX adına taşınmalı.
    os.makedirs(os.path.join(home, "LabKilit", "Gelen"))
    open(os.path.join(home, "LabKilit", "Gelen", "eski.txt"), "w").close()
    env = {**os.environ, "HOME": home, "PATH": tmp + ":" + os.environ["PATH"], "KILITX_DIL": "tr"}

    # İstemci, bildirim alanından önce başlar (oturum açılışındaki gibi).
    client = subprocess.Popen(["/usr/bin/kilitx-istemci", "--sunucu", "127.0.0.1"], env=env)
    time.sleep(3)
    if client.poll() is not None:
        fail(f"istemci kapandı ({client.returncode})")

    # Cinnamon'un bildirim alanı uygulamacığının yerine geçen izleyici.
    icons = []
    monitor = XApp.StatusIconMonitor.new()
    monitor.connect("icon-added", lambda _m, p: icons.append(p))
    monitor.connect("icon-removed", lambda _m, p: [icons.remove(i) for i in list(icons) if i.get_name() == p.get_name()])
    ours = lambda: next((i for i in icons if (i.props.tooltip_text or "").startswith("KilitX ") and i.props.visible), None)  # noqa: E731

    watcher = subprocess.Popen([WATCHER_BIN])
    icon = wait("simge göründü", ours)
    wait("simge adı", lambda: icon.props.icon_name == "kilitx")
    print("ipucu:", repr(icon.props.tooltip_text))

    watcher.terminate()
    watcher.wait()
    wait("simge kalktı", lambda: not ours())
    watcher = subprocess.Popen([WATCHER_BIN])
    wait("bildirim alanı yeniden başlayınca simge döndü", ours)

    bus = Gio.bus_get_sync(Gio.BusType.SESSION)
    items = bus.call_sync(
        WATCHER, "/StatusNotifierWatcher", "org.freedesktop.DBus.Properties", "Get",
        GLib.Variant("(ss)", (WATCHER, "RegisteredStatusNotifierItems")), None, 0, 5000, None,
    ).unpack()[0]
    if len(items) != 1:
        fail(f"tek simge beklenirken: {items}")
    name, path = items[0].split("/", 1)
    menu_path = bus.call_sync(
        name, "/" + path, "org.freedesktop.DBus.Properties", "Get",
        GLib.Variant("(ss)", ("org.kde.StatusNotifierItem", "Menu")), None, 0, 5000, None,
    ).unpack()[0]

    menu = Dbusmenu.Client.new(name, menu_path)
    children = wait("menü okundu", lambda: menu.get_root() and menu.get_root().get_children())
    labels = {c.property_get("label"): c for c in children if c.property_get("label")}
    wait("menü özellikleri", lambda: all(c.property_get("label") or c.property_get("type") for c in children))
    labels = {c.property_get("label"): c for c in children if c.property_get("label")}
    print("menü:", list(labels))
    if list(labels) != ["Kilitle", "Dosyalar", "Süre Sayacı", "KilitX durumu"]:
        fail(f"beklenmeyen menü: {list(labels)}")
    if labels["Kilitle"].property_get_bool("enabled"):
        fail("kilidi açacak bir yol yokken Kilitle etkin")
    if not labels["Dosyalar"].property_get_bool("enabled"):
        fail("Dosyalar etkin değil")

    labels["Dosyalar"].handle_event("clicked", GLib.Variant("i", 0), 0)
    wait("Dosyalar klasörü açtı", lambda: os.path.exists(opened) and os.path.getsize(opened))
    with open(opened) as f:
        folder = f.read().strip()
    if folder != os.path.join(home, "KilitX") or not os.path.isdir(os.path.join(folder, "Drive")):
        fail(f"yanlış klasör: {folder}")
    if not os.path.isfile(os.path.join(folder, "Gelen", "eski.txt")):
        fail("eski klasörün dosyaları taşınmadı")

    # Pencere görev çubuğunda görünmemeli: Cinnamon (muffin) "Utility" türünü çubukta göstermez.
    window = subprocess.Popen(["/usr/bin/kilitx-istemci", "pencere"], env=env)
    prop = lambda: subprocess.run(  # noqa: E731
        ["xprop", "-name", "KilitX", "_NET_WM_WINDOW_TYPE"], capture_output=True, text=True, check=False
    ).stdout
    wait("pencere görev çubuğundan gizli türde", lambda: "_NET_WM_WINDOW_TYPE_UTILITY" in prop())
    window.terminate()
    window.wait()

    client.terminate()
    client.wait()
    wait("istemci kapanınca simge kalktı", lambda: not ours())
    watcher.terminate()
    print("Tepsi testi: tamam")


main()
