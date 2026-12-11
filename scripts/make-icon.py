"""Render the app icon (ML unit) as clean, anti-aliased artwork at every size.

The source artwork (static/mlunitblack.png) is 256 px pixel art with 1 px
aliased outlines that fills only a 255x132 band of the square, so it is jagged
when large and a grey smudge when small. This script redraws it as vector
shapes using the same geometry (coordinates in the original's 256-px space),
renders each size at 8x and downsamples, and uses a simplified drawing for
sizes below 64 px (no mounting ears, clips, label or connector details,
so the body fills the icon instead of turning into blobs).

    python scripts/make-icon.py

writes static/app-icon.png (1024), static/app-icon.ico and static/favicon.png,
runs `npx tauri icon` for the full platform set, then replaces the small
sizes and icon.ico in src-tauri/icons with this script's per-size renders
(tauri would just shrink the 1024 render) and drops the android/ios folders.
"""

import shutil
import subprocess
from pathlib import Path

from PIL import Image, ImageDraw

ROOT = Path(__file__).resolve().parent.parent
STATIC = ROOT / "static"

SS = 8  # supersampling factor
OUTLINE = (24, 24, 24, 255)
LIGHT = (150, 150, 150, 255)  # body (original 120: too dark on a dark taskbar)
MID = (112, 112, 112, 255)  # clips / ears
DARK = (78, 78, 78, 255)  # lid, connector, window
HILITE = (178, 178, 178, 255)  # lid edge strip
CLEAR = (0, 0, 0, 0)


def render(size: int, simple: bool) -> Image.Image:
    # Content bounds in source units.
    x0, x1 = (27, 228) if simple else (1, 255)
    y0, y1 = 60, 194
    margin = 0.0 if size <= 24 else 0.03 * 256
    avail = 256 - 2 * margin
    k = min(avail / (x1 - x0), avail / (y1 - y0))  # source unit -> 256-space
    big = size * SS
    f = big / 256 * k  # source unit -> supersampled px
    ox = (big - (x1 - x0) * f) / 2 - x0 * f
    oy = (big - (y1 - y0) * f) / 2 - y0 * f

    # Outline width: ~1 target px at small sizes, scales up gently.
    w = int(round(max(1.0, size / 80) * SS))

    def P(x, y):
        return (ox + x * f, oy + y * f)

    def rect(xa, ya, xb, yb, fill, r=0, corners=None):
        a, b = P(xa, ya), P(xb, yb)
        d.rounded_rectangle(
            [a, b], radius=r * f, fill=fill, outline=OUTLINE, width=w, corners=corners
        )

    def poly(pts, fill):
        d.polygon([P(*p) for p in pts], fill=fill, outline=OUTLINE, width=w)

    img = Image.new("RGBA", (big, big), CLEAR)
    d = ImageDraw.Draw(img)

    if not simple:
        # Mounting ears with holes (behind the body).
        for mirror in (False, True):
            mx = (lambda x: 255 - x) if mirror else (lambda x: x)
            xa, xb = sorted((mx(1), mx(40)))
            rect(xa, 133, xb, 158, MID, r=12.5)
            xa, xb = sorted((mx(19), mx(36)))
            rect(xa, 140, xb, 155, DARK)
            cx, cy, rr = mx(11), 146, 4.8
            d.ellipse(
                [P(cx - rr, cy - rr), P(cx + rr, cy + rr)],
                fill=CLEAR,
                outline=OUTLINE,
                width=w,
            )
        # Lid clips.
        poly([(19, 104), (19, 86), (25, 84), (27, 81), (34, 81), (34, 104)], MID)
        poly([(221, 104), (221, 84), (226, 84), (228, 79), (231, 84), (237, 84), (237, 104)], MID)

    # Body (rounded bottom corners).
    rect(32, 96, 223, 193, LIGHT, r=5, corners=(False, False, True, True))
    # Lid: dark band + light edge strip (one band when small).
    if simple:
        rect(28, 82, 227, 97, DARK)
    else:
        rect(28, 82, 227, 98, HILITE)
        rect(28, 82, 227, 94, DARK)
    # Connector on top.
    rect(69, 61, 127, 83, DARK, r=1.5)
    if not simple:
        r = 4
        d.chord([P(97 - r, 63 - r), P(97 + r, 63 + r)], 0, 180, fill=DARK, outline=OUTLINE, width=max(1, w // 2))
        rect(116.5, 61, 120, 68.5, OUTLINE)
        # Small label square.
        rect(148, 101, 170, 123, DARK)
    # Display window.
    rect(69, 125, 184, 182, DARK)

    return img.resize((size, size), Image.LANCZOS)


def icon(size: int) -> Image.Image:
    return render(size, simple=size < 64)


def main() -> None:
    sizes = [16, 20, 24, 32, 40, 48, 64, 96, 128, 256]
    frames = {s: icon(s) for s in sizes}
    big = render(1024, simple=False)
    big.save(STATIC / "app-icon.png")  # source for `npx tauri icon`
    frames[32].save(STATIC / "favicon.png")
    frames[256].save(
        STATIC / "app-icon.ico",
        sizes=[(s, s) for s in sizes],
        append_images=[frames[s] for s in sizes if s != 256],
    )
    print("wrote static/app-icon.png (1024), static/app-icon.ico, static/favicon.png")

    icons = ROOT / "src-tauri" / "icons"
    subprocess.run("npx tauri icon static/app-icon.png", cwd=ROOT, shell=True, check=True)
    for d in ("android", "ios"):
        shutil.rmtree(icons / d, ignore_errors=True)
    shutil.copy(STATIC / "app-icon.ico", icons / "icon.ico")
    for name, s in [
        ("32x32.png", 32),
        ("64x64.png", 64),
        ("128x128.png", 128),
        ("128x128@2x.png", 256),
        ("Square30x30Logo.png", 30),
        ("Square44x44Logo.png", 44),
        ("StoreLogo.png", 50),
        ("Square71x71Logo.png", 71),
        ("Square89x89Logo.png", 89),
    ]:
        icon(s).save(icons / name)
    print("installed into src-tauri/icons")


if __name__ == "__main__":
    main()
