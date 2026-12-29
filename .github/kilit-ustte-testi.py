"""Kilit ekranı, Cinnamon'un pencere yöneticisinde (muffin) her pencerenin üstünde mi?

Rakip pencereler tek renktir (macenta). Kilit ekranı açıkken ekran görüntüsünde bu renk hiç kalmamalı.
Çalıştırma: xvfb-run -s "-screen 0 1280x800x24 +extension GLX" dbus-run-session -- python3 .github/kilit-ustte-testi.py
"""
import subprocess
import sys
import time

from Xlib import X, Xatom, display

RENK = 0xFF00FF
d = display.Display()
ekran = d.screen()
kok = ekran.root
W, H = ekran.width_in_pixels, ekran.height_in_pixels


def atom(ad):
    return d.intern_atom(ad)


def rakip(ad, x, y, w, h, yonetilmeyen=False, durum=()):
    p = kok.create_window(x, y, w, h, 0, ekran.root_depth, X.InputOutput, background_pixel=RENK,
                          override_redirect=yonetilmeyen, event_mask=X.ExposureMask)
    p.set_wm_name(ad)
    p.set_wm_class(ad, ad)
    if durum:
        p.change_property(atom("_NET_WM_STATE"), Xatom.ATOM, 32, [atom(a) for a in durum])
    p.map()
    p.configure(stack_mode=X.Above)
    d.sync()
    return p


def renkli_nokta():
    """Ekranda rakiplerin renginde kaç piksel var (16'da bir örnek)?"""
    veri = kok.get_image(0, 0, W, H, X.ZPixmap, 0xFFFFFFFF).data
    satir = len(veri) // H
    return sum(1 for y in range(0, H, 4) for x in range(0, W, 4) if veri[y * satir + x * 4:y * satir + x * 4 + 3] == b"\xff\x00\xff")


def bekle(kosul, sure):
    son = time.time() + sure
    while time.time() < son:
        if kosul():
            return True
        time.sleep(0.2)
    return False


def kilit_penceresi():
    for w in kok.query_tree().children:
        try:
            if w.get_wm_name() == "KilitX" and w.get_attributes().map_state == X.IsViewable:
                return w
        except Exception:
            pass
    return None


hatalar = []


def denetle(ok, ne):
    print(("tamam: " if ok else "BAŞARISIZ: ") + ne, flush=True)
    if not ok:
        hatalar.append(ne)


wm = subprocess.Popen(["muffin", "--replace", "--sm-disable"])
kilit = None
try:
    if not bekle(lambda: kok.get_full_property(atom("_NET_SUPPORTING_WM_CHECK"), Xatom.WINDOW), 30):
        sys.exit("muffin açılmadı")
    time.sleep(2)
    rakip("onceki-ustte", 50, 50, 300, 200, durum=("_NET_WM_STATE_ABOVE",))
    rakip("onceki-menu", 400, 50, 200, 300, yonetilmeyen=True)
    # Denemenin kendisi geçerli mi: kilit yokken rakipler görünmeli.
    denetle(bekle(lambda: renkli_nokta() > 1000, 10), "kilit yokken rakip pencereler görünüyor")

    kilit = subprocess.Popen(["kilitx-istemci", "lock-ui"], stdin=subprocess.PIPE, stdout=subprocess.DEVNULL)
    denetle(bekle(kilit_penceresi, 30), "kilit penceresi pencere yöneticisinin dışında açıldı")
    time.sleep(2)
    w = kilit_penceresi()
    g = w.get_geometry() if w else None
    denetle(g is not None and (g.x, g.y, g.width, g.height) == (0, 0, W, H), "ekranın tamamını kaplıyor")
    denetle(renkli_nokta() == 0, "önceden açık pencereler arkada")

    for ad, a in {
        "sonradan-ustte": dict(durum=("_NET_WM_STATE_ABOVE",)),
        "sonradan-menu": dict(yonetilmeyen=True),
        "sonradan-tam-ekran": dict(durum=("_NET_WM_STATE_FULLSCREEN", "_NET_WM_STATE_ABOVE")),
    }.items():
        rakip(ad, 200, 200, 500, 400, **a)
        time.sleep(1.5)
        denetle(renkli_nokta() == 0, f"{ad} arkada kaldı")
    odak = d.get_input_focus().focus
    denetle(w is not None and getattr(odak, "id", odak) == w.id, "klavye odağı kilit ekranında")
    denetle(kilit.poll() is None, "kilit ekranı çalışıyor")

    kilit.kill()
    kilit.wait()
    denetle(bekle(lambda: renkli_nokta() > 1000, 10), "kilit açılınca pencereler geri geldi")
finally:
    if kilit and kilit.poll() is None:
        kilit.kill()
    wm.kill()
sys.exit(1 if hatalar else 0)
