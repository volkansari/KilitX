#!/usr/bin/env python3
"""KilitX simgelerini kaynak logodan üretir.

Kaynak: assets/ikon/kilitx-kaynak.png (gri arka plan üzerinde yuvarlak köşeli logo).
Kullanım:  python assets/ikon/olustur.py      (gerekli: pip install pillow)

Üretilenler:
  assets/ikon/lab-kilit-{16..1024}.png, lab-kilit.ico   masaüstü, Windows, Linux paketleri
  docs/img/lab-kilit-{64,256,512}.png                    web sitesi
  mobil/assets/ikon/lab-kilit-256.png                    mobil Hakkında sayfası
  mobil/assets/ikon/kare-1024.png                        iOS / web / eski Android (kenar kenara)
  mobil/assets/ikon/on-1024.png                          Android uyarlanabilir simge ön katmanı
(Dosya adları kurulum paketleri ve otomatik güncellemeyle uyum için eski adlarıyla kalır.)
"""

from collections import deque
from pathlib import Path

from PIL import Image, ImageDraw, ImageFilter

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent.parent
SOURCE = HERE / "kilitx-kaynak.png"
# Android uyarlanabilir simgenin arka plan rengi (pubspec.yaml: adaptive_icon_background)
NAVY = (6, 22, 74)


def is_background(p) -> bool:
    r, g, b = p[:3]
    return max(r, g, b) - min(r, g, b) < 30 and min(r, g, b) > 85


def cut_out(img: Image.Image) -> Image.Image:
    """Kenarlardan erişilen gri arka planı şeffaf yapar, logoyu kare tuvale ortalar."""
    rgb = img.convert("RGB")
    w, h = rgb.size
    px = rgb.load()
    bg = bytearray(w * h)
    q = deque()
    for x in range(w):
        q.extend(((x, 0), (x, h - 1)))
    for y in range(h):
        q.extend(((0, y), (w - 1, y)))
    while q:
        x, y = q.popleft()
        i = y * w + x
        if bg[i] or not is_background(px[x, y]):
            continue
        bg[i] = 1
        if x > 0:
            q.append((x - 1, y))
        if x < w - 1:
            q.append((x + 1, y))
        if y > 0:
            q.append((x, y - 1))
        if y < h - 1:
            q.append((x, y + 1))
    alpha = Image.frombytes("L", (w, h), bytes(0 if b else 255 for b in bg))
    # Kenarı yumuşat (kenar yumuşatma), içerideki tek tük gri pikselleri kapat
    alpha = alpha.filter(ImageFilter.MaxFilter(3)).filter(ImageFilter.MinFilter(5)).filter(ImageFilter.GaussianBlur(1.2))
    out = rgb.convert("RGBA")
    out.putalpha(alpha)
    box = alpha.point(lambda v: 255 if v > 128 else 0).getbbox()
    out = out.crop(box)
    side = max(out.size)
    canvas = Image.new("RGBA", (side, side), (0, 0, 0, 0))
    canvas.paste(out, ((side - out.width) // 2, (side - out.height) // 2))
    return canvas


def full_bleed(img: Image.Image) -> Image.Image:
    """Çerçevenin içindeki alanı kenar kenara kare yapar (köşeleri işletim sistemi keser)."""
    rgb = img.convert("RGB")
    w, h = rgb.size
    # Çerçevenin içi: yatay ve dikey ortadan, koyu laciverde ilk geçiş
    def inner(line):
        dark = [i for i, p in enumerate(line) if max(p) < 140 and p[2] > p[0] + 30]
        return dark[0], dark[-1]
    l, r = inner([rgb.getpixel((x, h // 2)) for x in range(w)])
    t, b = inner([rgb.getpixel((w // 2, y)) for y in range(h)])
    inset = 26  # çerçeve parıltısını dışarıda bırak
    l, r, t, b = l + inset, r - inset, t + inset, b - inset
    side = min(r - l, b - t)
    cx, cy = (l + r) // 2, (t + b) // 2
    crop = rgb.crop((cx - side // 2, cy - side // 2, cx + side // 2, cy + side // 2)).resize((1024, 1024), Image.LANCZOS)
    # Köşelerde kalan çerçeve kıvrımlarını lacivertle ört
    mask = Image.new("L", (1024, 1024), 0)
    ImageDraw.Draw(mask).rounded_rectangle((0, 0, 1023, 1023), radius=150, fill=255)
    mask = mask.filter(ImageFilter.GaussianBlur(6))
    base = Image.new("RGB", (1024, 1024), NAVY)
    base.paste(crop, (0, 0), mask)
    return base


def main() -> None:
    src = Image.open(SOURCE)
    icon = cut_out(src).resize((1024, 1024), Image.LANCZOS)

    ikon = ROOT / "assets/ikon"
    for s in (16, 24, 32, 48, 64, 128, 256, 512, 1024):
        icon.resize((s, s), Image.LANCZOS).save(ikon / f"lab-kilit-{s}.png", optimize=True)
    icon.save(ikon / "lab-kilit.ico", sizes=[(s, s) for s in (16, 24, 32, 48, 64, 128, 256)])

    for s in (64, 256, 512):
        icon.resize((s, s), Image.LANCZOS).save(ROOT / f"docs/img/lab-kilit-{s}.png", optimize=True)

    mob = ROOT / "mobil/assets/ikon"
    icon.resize((256, 256), Image.LANCZOS).save(mob / "lab-kilit-256.png", optimize=True)
    square = full_bleed(src)
    square.save(mob / "kare-1024.png", optimize=True)
    # Uyarlanabilir simge: görünen alan ortadaki ~%66; logo bu alana sığacak şekilde küçültülür.
    fg = Image.new("RGBA", (1024, 1024), (0, 0, 0, 0))
    part = square.resize((600, 600), Image.LANCZOS).convert("RGBA")
    m = Image.new("L", (600, 600), 0)
    ImageDraw.Draw(m).rounded_rectangle((0, 0, 599, 599), radius=90, fill=255)
    part.putalpha(m.filter(ImageFilter.GaussianBlur(2)))
    fg.paste(part, (212, 212), part)
    fg.save(mob / "on-1024.png", optimize=True)
    print("Simgeler üretildi.")


if __name__ == "__main__":
    main()
