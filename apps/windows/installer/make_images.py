"""Buat gambar wizard installer GoShell (Inno Setup) dari logo aplikasi.

Jalankan ulang bila logo/warna berubah:
    python apps/windows/installer/make_images.py
Hasil di apps/windows/installer/images/:
    wizard-side.png   panel kiri halaman Selamat Datang & Selesai (rasio 164:314)
    wizard-small.png  logo kecil di pojok kanan atas halaman lain (persegi)
    wizard-back.png   latar semua halaman (rasio 497:360), sangat redup agar teks tetap jelas
"""
import os
from pathlib import Path

from PIL import Image, ImageDraw, ImageFilter, ImageFont

ROOT = Path(__file__).resolve().parent
LOGO = ROOT.parent / "GoShell" / "Assets" / "logo.png"
OUT = ROOT / "images"
OUT.mkdir(exist_ok=True)

BG = (11, 14, 19)          # GoShell Night #0B0E13
BG2 = (20, 12, 34)         # ungu sangat gelap
VIOLET = (124, 58, 237)
MAGENTA = (217, 70, 239)
ORANGE = (249, 115, 22)
TEAL = (63, 208, 180)      # aksen aplikasi #3FD0B4
TEXT = (236, 240, 245)
MUTED = (148, 160, 178)

FONTS = Path(os.environ.get("WINDIR", r"C:\Windows")) / "Fonts"


def font(names, size):
    for n in names:
        p = FONTS / n
        if p.exists():
            return ImageFont.truetype(str(p), size)
    return ImageFont.load_default()


def vgradient(w, h, top, bottom):
    im = Image.new("RGB", (w, h), top)
    d = ImageDraw.Draw(im)
    for y in range(h):
        t = y / max(1, h - 1)
        d.line([(0, y), (w, y)], fill=tuple(int(top[i] + (bottom[i] - top[i]) * t) for i in range(3)))
    return im


def glow(base, center, radius, color, alpha):
    layer = Image.new("RGBA", base.size, (0, 0, 0, 0))
    d = ImageDraw.Draw(layer)
    x, y = center
    d.ellipse([x - radius, y - radius, x + radius, y + radius], fill=color + (alpha,))
    layer = layer.filter(ImageFilter.GaussianBlur(radius * 0.55))
    return Image.alpha_composite(base.convert("RGBA"), layer)


def logo(size, glow_strength=0):
    lg = Image.open(LOGO).convert("RGBA").resize((size, size), Image.LANCZOS)
    if not glow_strength:
        return lg
    pad = size // 3
    canvas = Image.new("RGBA", (size + pad * 2, size + pad * 2), (0, 0, 0, 0))
    halo = lg.copy()
    a = halo.getchannel("A").point(lambda v: min(255, int(v * glow_strength)))
    halo.putalpha(a)
    canvas.alpha_composite(halo, (pad, pad))
    canvas = canvas.filter(ImageFilter.GaussianBlur(size // 10))
    canvas.alpha_composite(lg, (pad, pad))
    return canvas


def gradient_text(img, xy, text, fnt, colors):
    """Teks dengan gradasi horizontal (ungu → magenta → oranye), seperti logo."""
    x, y = xy
    l, t, r, b = ImageDraw.Draw(img).textbbox((0, 0), text, font=fnt)
    w, h = r - l, b - t
    mask = Image.new("L", (w, h), 0)
    ImageDraw.Draw(mask).text((-l, -t), text, font=fnt, fill=255)
    grad = Image.new("RGBA", (w, h))
    gd = ImageDraw.Draw(grad)
    for i in range(w):
        u = i / max(1, w - 1) * (len(colors) - 1)
        k = min(int(u), len(colors) - 2)
        f = u - k
        c = tuple(int(colors[k][j] + (colors[k + 1][j] - colors[k][j]) * f) for j in range(3))
        gd.line([(i, 0), (i, h)], fill=c + (255,))
    img.paste(grad, (x, y), mask)
    return w, h


def side():
    W, H = 492, 942  # 164:314 × 3
    im = vgradient(W, H, BG2, BG).convert("RGBA")
    im = glow(im, (60, 120), 260, VIOLET, 110)
    im = glow(im, (W - 40, H - 120), 280, ORANGE, 70)
    im = glow(im, (W // 2, 330), 190, MAGENTA, 55)
    d = ImageDraw.Draw(im)
    # Kisi titik halus ala layar terminal
    for yy in range(18, H, 26):
        for xx in range(18, W, 26):
            d.point((xx, yy), fill=(42, 40, 56, 255))

    lg = logo(250, glow_strength=0.9)
    im.alpha_composite(lg, ((W - lg.width) // 2, 150 - (lg.height - 250) // 2))

    title = font(["segoeuib.ttf", "seguisb.ttf"], 70)
    sub = font(["seguisb.ttf", "segoeuib.ttf"], 30)
    body = font(["segoeui.ttf"], 23)
    mono = font(["CascadiaMono.ttf", "CascadiaCode.ttf", "consola.ttf"], 22)

    def center_text(y, text, fnt, fill):
        l, t, r, b = d.textbbox((0, 0), text, font=fnt)
        d.text(((W - (r - l)) // 2 - l, y), text, font=fnt, fill=fill)
        return b - t

    center_text(470, "GoShell", title, TEXT)
    # "SSH Client" bergradasi seperti logo
    l, t, r, b = d.textbbox((0, 0), "SSH CLIENT", font=sub)
    gradient_text(im, ((W - (r - l)) // 2, 568), "SSH CLIENT", sub, [VIOLET, MAGENTA, ORANGE])

    d.line([(W // 2 - 70, 628), (W // 2 + 70, 628)], fill=(70, 62, 92, 255), width=2)
    y = 650
    for line in ["Terminal SSH, SFTP & Database", "Vault terenkripsi end-to-end", "Kolaborasi Team yang aman"]:
        center_text(y, line, body, MUTED)
        y += 36

    # Cuplikan terminal kecil di bawah
    box = (44, 790, W - 44, 880)
    d.rounded_rectangle(box, radius=14, fill=(9, 11, 16, 255), outline=(52, 48, 70, 255), width=2)
    d.ellipse((62, 806, 74, 818), fill=(240, 97, 109, 255))
    d.ellipse((82, 806, 94, 818), fill=(242, 197, 90, 255))
    d.ellipse((102, 806, 114, 818), fill=(139, 212, 80, 255))
    d.text((64, 834), "$", font=mono, fill=TEAL)
    d.text((88, 834), "ssh admin@server", font=mono, fill=TEXT)
    d.rectangle((88 + d.textlength("ssh admin@server ", font=mono), 836, 88 + d.textlength("ssh admin@server ", font=mono) + 12, 858), fill=TEAL)
    im.convert("RGB").save(OUT / "wizard-side.png", optimize=True)


def small():
    for size in (147, 294):
        im = Image.new("RGBA", (size, size), (0, 0, 0, 0))
        lg = logo(int(size * 0.86))
        im.alpha_composite(lg, ((size - lg.width) // 2, (size - lg.height) // 2))
        im.save(OUT / f"wizard-small-{size}.png", optimize=True)


def back():
    W, H = 994, 720  # 497:360 × 2
    im = Image.new("RGBA", (W, H), BG + (255,))
    im = glow(im, (-40, -60), 300, VIOLET, 46)
    im = glow(im, (W + 60, H + 40), 320, ORANGE, 34)
    # Watermark "#" sangat redup di kanan bawah
    lg = logo(330)
    a = lg.getchannel("A").point(lambda v: int(v * 0.07))
    lg.putalpha(a)
    im.alpha_composite(lg, (W - 300, H - 290))
    # Garis aksen tipis di bawah: ungu → magenta → oranye
    strip = Image.new("RGBA", (W, 4))
    sd = ImageDraw.Draw(strip)
    cols = [VIOLET, MAGENTA, ORANGE]
    for i in range(W):
        u = i / (W - 1) * 2
        k = min(int(u), 1)
        f = u - k
        c = tuple(int(cols[k][j] + (cols[k + 1][j] - cols[k][j]) * f) for j in range(3))
        sd.line([(i, 0), (i, 4)], fill=c + (150,))
    im.alpha_composite(strip, (0, H - 4))
    im.convert("RGB").save(OUT / "wizard-back.png", optimize=True)


if __name__ == "__main__":
    side()
    small()
    back()
    print("ok:", ", ".join(sorted(p.name for p in OUT.glob("*.png"))))
