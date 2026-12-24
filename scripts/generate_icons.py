#!/usr/bin/env python3
"""Generate original flat icons for HandShaker Rust (no third-party icon assets).

Requires: Pillow (pip install Pillow)
Usage: python scripts/generate_icons.py
"""
from __future__ import annotations

import argparse
import math
from pathlib import Path

from PIL import Image, ImageDraw, ImageFilter

ROOT = Path(__file__).resolve().parent.parent
OUT_DIR = ROOT / "assets" / "icons"


def lerp(a: float, b: float, t: float) -> float:
    return a + (b - a) * t


def lerp_color(c1: tuple[int, int, int], c2: tuple[int, int, int], t: float) -> tuple[int, int, int]:
    return tuple(int(round(lerp(a, b, t))) for a, b in zip(c1, c2))


def gradient_square(size: int, top: tuple[int, int, int], bottom: tuple[int, int, int]) -> Image.Image:
    im = Image.new("RGBA", (size, size))
    d = ImageDraw.Draw(im)
    for y in range(size):
        d.line([(0, y), (size, y)], fill=(*lerp_color(top, bottom, y / max(1, size - 1)), 255))
    return im


def badge(canvas_size: int, top: tuple[int, int, int], bottom: tuple[int, int, int]) -> tuple[Image.Image, ImageDraw.ImageDraw, float, tuple[int, int, int]]:
    """Return (image, draw, unit_scale, mid_color) for a 0..100 normalized drawing space."""
    S = canvas_size * 4
    im = Image.new("RGBA", (S, S), (0, 0, 0, 0))

    # Soft ambient shadow under the badge.
    shadow = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    sd = ImageDraw.Draw(shadow)
    sd.ellipse([6 * S / 100, 8.5 * S / 100, 94 * S / 100, 96.5 * S / 100], fill=(20, 30, 50, 36))
    shadow = shadow.filter(ImageFilter.GaussianBlur(S * 0.018))
    im.alpha_composite(shadow)

    # Circular gradient badge.
    mask = Image.new("L", (S, S), 0)
    md = ImageDraw.Draw(mask)
    md.ellipse([6 * S / 100, 5 * S / 100, 94 * S / 100, 93 * S / 100], fill=255)
    grad = gradient_square(S, top, bottom)
    im.paste(grad, (0, 0), mask)
    return im, ImageDraw.Draw(im), S / 100.0, lerp_color(top, bottom, 0.5)


def box(b: tuple[float, float, float, float], s: float) -> tuple[float, float, float, float]:
    return (b[0] * s, b[1] * s, b[2] * s, b[3] * s)


def rrect(d: ImageDraw.ImageDraw, b, radius: float, s: float, fill=None, outline=None, width: float = 1.0) -> None:
    d.rounded_rectangle(box(b, s), radius=radius * s, fill=fill, outline=outline, width=max(1, int(width * s)))


def ellipse(d: ImageDraw.ImageDraw, b, s: float, fill=None, outline=None, width: float = 1.0) -> None:
    d.ellipse(box(b, s), fill=fill, outline=outline, width=max(1, int(width * s)))


def poly(d: ImageDraw.ImageDraw, pts, s: float, fill) -> None:
    d.polygon([(x * s, y * s) for x, y in pts], fill=fill)


def glyph_photo(im, d, s, mid):
    white = (255, 255, 255, 255)
    soft = (255, 255, 255, 205)
    ellipse(d, (59, 24, 75, 40), s, fill=white)
    poly(d, [(18, 72), (39, 38), (63, 72)], s, soft)
    poly(d, [(37, 72), (57, 45), (83, 72)], s, white)


def glyph_music(im, d, s, mid):
    white = (255, 255, 255, 255)
    poly(d, [(35, 25), (70, 19), (70, 30), (35, 36)], s, white)
    rrect(d, (33, 26, 39, 66), 2.5, s, fill=white)
    rrect(d, (64, 20, 70, 60), 2.5, s, fill=white)
    ellipse(d, (21, 58, 41, 73), s, fill=white)
    ellipse(d, (52, 52, 72, 67), s, fill=white)


def glyph_video(im, d, s, mid):
    white = (255, 255, 255, 255)
    rrect(d, (17, 26, 83, 74), 11, s, fill=white)
    poly(d, [(43, 38), (64, 50), (43, 62)], s, (*mid, 255))


def glyph_file(im, d, s, mid):
    white = (255, 255, 255, 255)
    soft = (255, 255, 255, 215)
    poly(d, [(18, 29), (42, 29), (49, 37), (82, 37), (82, 73), (18, 73)], s, soft)
    rrect(d, (15, 40, 85, 75), 7, s, fill=white)


def glyph_download(im, d, s, mid):
    white = (255, 255, 255, 255)
    rrect(d, (45, 19, 55, 50), 4, s, fill=white)
    poly(d, [(29, 45), (71, 45), (50, 67)], s, white)
    rrect(d, (22, 73, 78, 80), 3.5, s, fill=white)


def glyph_clipboard(im, d, s, mid):
    white = (255, 255, 255, 255)
    cut = (*mid, 255)
    rrect(d, (24, 23, 76, 82), 8, s, fill=white)
    rrect(d, (37, 16, 63, 29), 5, s, fill=white)
    rrect(d, (43, 20, 57, 24), 2, s, fill=cut)
    rrect(d, (33, 39, 67, 44), 2.5, s, fill=cut)
    rrect(d, (33, 50, 67, 55), 2.5, s, fill=cut)
    rrect(d, (33, 61, 56, 66), 2.5, s, fill=cut)


def glyph_mirror(im, d, s, mid):
    white = (255, 255, 255, 255)
    rrect(d, (18, 20, 50, 80), 6, s, outline=white, width=5.5)
    rrect(d, (29, 71, 39, 74), 1.5, s, fill=white)
    for r in (12, 21, 30):
        cx, cy = 54.0, 50.0
        bbox = box((cx - r, cy - r, cx + r, cy + r), s)
        d.arc(bbox, start=-52, end=52, fill=white, width=int(5 * s))


def glyph_apps(im, d, s, mid):
    white = (255, 255, 255, 255)
    rrect(d, (21, 21, 46, 46), 6, s, fill=white)
    rrect(d, (54, 21, 79, 46), 6, s, fill=white)
    rrect(d, (21, 54, 46, 79), 6, s, fill=white)
    ellipse(d, (53.5, 53.5, 79.5, 79.5), s, fill=white)


def glyph_local(im, d, s, mid):
    white = (255, 255, 255, 255)
    cut = (*mid, 255)
    rrect(d, (17, 22, 83, 67), 7, s, fill=white)
    rrect(d, (23, 28, 77, 60), 4, s, fill=cut)
    poly(d, [(46, 67), (54, 67), (57, 75), (43, 75)], s, white)
    rrect(d, (33, 74, 67, 80), 3, s, fill=white)


def glyph_camera(im, d, s, mid):
    white = (255, 255, 255, 255)
    cut = (*mid, 255)
    poly(d, [(38, 26), (62, 26), (66, 33), (38, 33)], s, white)
    rrect(d, (18, 32, 82, 74), 9, s, fill=white)
    ellipse(d, (36, 36, 64, 64), s, fill=cut)
    ellipse(d, (42, 42, 58, 58), s, fill=white)


def glyph_pill(im, d, s, mid):
    white = (255, 255, 255, 255)
    tmp = Image.new("RGBA", im.size, (0, 0, 0, 0))
    td = ImageDraw.Draw(tmp)
    rrect(td, (22, 38, 78, 62), 12, s, fill=white)
    rrect(td, (49, 40, 51, 60), 1, s, fill=(*mid, 255))
    tmp = tmp.rotate(-38, resample=Image.Resampling.BICUBIC, center=(50 * s, 50 * s))
    im.alpha_composite(tmp)


PALETTE = {
    "photo": ((248, 193, 54), (235, 159, 30), glyph_photo),
    "music": ((240, 108, 98), (218, 75, 68), glyph_music),
    "video": ((70, 164, 232), (43, 128, 204), glyph_video),
    "file": ((92, 188, 132), (58, 152, 102), glyph_file),
    "download": ((122, 134, 232), (86, 99, 206), glyph_download),
    "clipboard": ((244, 152, 70), (224, 114, 42), glyph_clipboard),
    "mirror": ((38, 178, 172), (24, 138, 148), glyph_mirror),
    "apps": ((86, 142, 228), (58, 106, 198), glyph_apps),
    "local": ((108, 138, 168), (76, 104, 136), glyph_local),
    "pill": ((236, 180, 62), (210, 144, 34), glyph_pill),
}


def save_badge(name: str, kind: str, size: int) -> Image.Image:
    top, bottom, fn = PALETTE[kind]
    im, d, s, mid = badge(size, top, bottom)
    fn(im, d, s, mid)
    out = im.resize((size, size), Image.Resampling.LANCZOS)
    out.save(OUT_DIR / name)
    return out


def draw_folder_glyph(d: ImageDraw.ImageDraw, W: int, H: int) -> None:
    u = W / 96.0
    v = H / 96.0
    # Folder back + tab
    d.rounded_rectangle([8 * u, 22 * v, 88 * u, 80 * v], radius=9 * u, fill=(224, 162, 38, 255))
    d.rounded_rectangle([11 * u, 15 * v, 46 * u, 32 * v], radius=6 * u, fill=(224, 162, 38, 255))
    # Paper sheet peeking out
    d.rounded_rectangle([14 * u, 27 * v, 82 * u, 74 * v], radius=4 * u, fill=(255, 248, 226, 255))
    # Front flap with subtle vertical shading via overlay
    d.rounded_rectangle([6 * u, 36 * v, 90 * u, 86 * v], radius=9 * u, fill=(249, 199, 77, 255))
    d.rounded_rectangle([6 * u, 36 * v, 90 * u, 42 * v], radius=6 * u, fill=(255, 216, 108, 255))


def save_folder(name: str, badge_kind: str | None = None) -> None:
    W, H, SS = 96, 96, 4
    im = Image.new("RGBA", (W * SS, H * SS), (0, 0, 0, 0))
    d = ImageDraw.Draw(im)
    draw_folder_glyph(d, W * SS, H * SS)
    out = im.resize((W, H), Image.Resampling.LANCZOS)
    if badge_kind:
        if badge_kind == "camera":
            top, bottom, fn = (108, 124, 152), (74, 88, 116), glyph_camera
        else:
            top, bottom, fn = PALETTE[badge_kind]
        small_size = 44
        b_im, bd, bs, bmid = badge(small_size, top, bottom)
        fn(b_im, bd, bs, bmid)
        b_out = b_im.resize((small_size, small_size), Image.Resampling.LANCZOS)
        # White halo ring around corner badge so it stands out from folder
        halo = Image.new("RGBA", out.size, (0, 0, 0, 0))
        hd = ImageDraw.Draw(halo)
        cx, cy, r = 71, 69, 21
        hd.ellipse([cx - r, cy - r, cx + r, cy + r], fill=(255, 255, 255, 255))
        out.alpha_composite(halo)
        out.alpha_composite(b_out, (cx - small_size // 2, cy - small_size // 2))
    out.save(OUT_DIR / name)


def save_logo() -> None:
    size = 256
    S = size * 4
    im = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    # Diagonal teal-to-blue gradient squircle
    grad = Image.new("RGBA", (S, S))
    gd = ImageDraw.Draw(grad)
    c1, c2 = (28, 158, 150), (58, 116, 214)
    for y in range(S):
        gd.line([(0, y), (S, y)], fill=(*lerp_color(c1, c2, y / (S - 1)), 255))
    mask = Image.new("L", (S, S), 0)
    md = ImageDraw.Draw(mask)
    md.rounded_rectangle([16, 16, S - 16, S - 16], radius=int(S * 0.23), fill=255)
    im.paste(grad, (0, 0), mask)
    d = ImageDraw.Draw(im)
    sc = S / 100.0
    glyph_mirror(im, d, sc, (40, 138, 178))
    # Shift mirror glyph slightly to optically center
    logo = im.resize((size, size), Image.Resampling.LANCZOS)
    logo.save(OUT_DIR / "logo.png")
    logo.save(
        ROOT / "assets" / "app.ico",
        format="ICO",
        sizes=[(16, 16), (24, 24), (32, 32), (48, 48), (64, 64), (128, 128), (256, 256)],
    )


def save_phone() -> None:
    W, H, SS = 56, 60, 4
    im = Image.new("RGBA", (W * SS, H * SS), (0, 0, 0, 0))
    d = ImageDraw.Draw(im)
    d.rounded_rectangle([12 * SS, 3 * SS, 44 * SS, 57 * SS], radius=8 * SS, fill=(58, 68, 84, 255))
    d.rounded_rectangle([16 * SS, 9 * SS, 40 * SS, 48 * SS], radius=3 * SS, fill=(226, 236, 246, 255))
    d.rounded_rectangle([23 * SS, 6 * SS, 33 * SS, 7.4 * SS], radius=1 * SS, fill=(190, 200, 212, 255))
    d.ellipse([25 * SS, 50.5 * SS, 31 * SS, 54.5 * SS], fill=(170, 182, 198, 255))
    im.resize((W, H), Image.Resampling.LANCZOS).save(OUT_DIR / "phone_generic.png")


def save_wifi() -> None:
    W, H, SS = 32, 28, 4
    im = Image.new("RGBA", (W * SS, H * SS), (0, 0, 0, 0))
    d = ImageDraw.Draw(im)
    col = (43, 138, 140, 255)
    cx, cy = 16 * SS, 24 * SS
    for r, w in ((13, 3.4), (8.2, 3.4)):
        d.arc([cx - r * SS, cy - r * SS, cx + r * SS, cy + r * SS], start=220, end=320, fill=col, width=int(w * SS))
    d.ellipse([cx - 2.8 * SS, cy - 3.4 * SS, cx + 2.8 * SS, cy + 2.2 * SS], fill=col)
    im.resize((W, H), Image.Resampling.LANCZOS).save(OUT_DIR / "wifi.png")


def save_battery(name: str, ratio: float, color: tuple[int, int, int]) -> None:
    W, H, SS = 54, 32, 4
    im = Image.new("RGBA", (W * SS, H * SS), (0, 0, 0, 0))
    d = ImageDraw.Draw(im)
    border = (105, 115, 128, 255)
    d.rounded_rectangle([3 * SS, 5 * SS, 45 * SS, 27 * SS], radius=5 * SS, outline=border, width=int(2.5 * SS), fill=(255, 255, 255, 235))
    d.rounded_rectangle([45 * SS, 11 * SS, 50 * SS, 21 * SS], radius=2 * SS, fill=border)
    fw = max(4.0, 36.0 * ratio)
    d.rounded_rectangle([6.5 * SS, 8.5 * SS, (6.5 + fw) * SS, 23.5 * SS], radius=2.5 * SS, fill=(*color, 255))
    im.resize((W, H), Image.Resampling.LANCZOS).save(OUT_DIR / name)


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--preview", type=Path, default=None, help="Optional path to write a contact-sheet preview")
    args = parser.parse_args()
    OUT_DIR.mkdir(parents=True, exist_ok=True)

    saved: list[tuple[str, Image.Image]] = []
    for kind in PALETTE:
        for prefix, sz in (("nav", 96), ("big", 192)):
            name = f"{prefix}_{kind}.png"
            saved.append((name, save_badge(name, kind, sz)))

    save_badge("icon_video.png", "video", 96)
    saved.append(("icon_video.png", Image.open(OUT_DIR / "icon_video.png")))

    save_folder("folder.png")
    save_folder("folder_camera.png", "camera")
    save_folder("folder_photo.png", "photo")
    save_folder("folder_download.png", "download")
    save_folder("folder_music.png", "music")

    save_logo()
    save_phone()
    save_wifi()
    save_battery("battery_full.png", 0.92, (88, 184, 96))
    save_battery("battery_mid.png", 0.55, (238, 176, 50))
    save_battery("battery_low.png", 0.24, (222, 82, 72))

    if args.preview:
        tiles = []
        for p in sorted(OUT_DIR.glob("*.png")):
            im = Image.open(p).convert("RGBA")
            im.thumbnail((96, 96), Image.Resampling.LANCZOS)
            tiles.append((p.stem, im))
        cols = 8
        rows = math.ceil(len(tiles) / cols)
        sheet = Image.new("RGBA", (cols * 160, rows * 132), (246, 246, 242, 255))
        sd = ImageDraw.Draw(sheet)
        for i, (label, im) in enumerate(tiles):
            x, y = (i % cols) * 160, (i // cols) * 132
            sheet.alpha_composite(im, (x + (160 - im.width) // 2, y + 10))
            sd.text((x + 80, y + 114), label, fill=(50, 50, 50, 255), anchor="mm")
        sheet.convert("RGB").save(args.preview)
        print(f"preview saved: {args.preview}")

    print(f"generated icons in {OUT_DIR}")


if __name__ == "__main__":
    main()
