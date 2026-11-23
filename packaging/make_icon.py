"""Turn the square artwork (icon-source.png) into a macOS-style icon (AppIcon.png, AppIcon-512.png).

macOS icons are a rounded square ("squircle") of 824x824 inside a 1024x1024 canvas
with a transparent margin and a soft shadow. Needs Pillow: python3 -m pip install pillow
Usage: python3 packaging/make_icon.py
"""
from pathlib import Path

from PIL import Image, ImageDraw, ImageFilter

HERE = Path(__file__).parent
SIZE, BODY = 1024, 824
SS = 4  # supersampling for smooth edges


def squircle(size: int, n: float = 5.0) -> Image.Image:
    """Superellipse mask |x|^n + |y|^n <= 1, close to Apple's icon shape."""
    big = size * SS
    mask = Image.new("L", (big, big), 0)
    pts = []
    import math

    for i in range(720):
        t = 2 * math.pi * i / 720
        c, s = math.cos(t), math.sin(t)
        x = abs(c) ** (2 / n) * (1 if c >= 0 else -1)
        y = abs(s) ** (2 / n) * (1 if s >= 0 else -1)
        pts.append(((x + 1) * big / 2, (y + 1) * big / 2))
    ImageDraw.Draw(mask).polygon(pts, fill=255)
    return mask.resize((size, size), Image.LANCZOS)


def main() -> None:
    art = Image.open(HERE / "icon-source.png").convert("RGBA").resize((BODY, BODY), Image.LANCZOS)
    mask = squircle(BODY)
    off = (SIZE - BODY) // 2

    canvas = Image.new("RGBA", (SIZE, SIZE), (0, 0, 0, 0))
    # soft drop shadow under the tile
    shadow = Image.new("RGBA", (SIZE, SIZE), (0, 0, 0, 0))
    shadow.paste((0, 0, 0, 110), (off, off + 12), mask)
    canvas = Image.alpha_composite(canvas, shadow.filter(ImageFilter.GaussianBlur(14)))

    tile = Image.new("RGBA", (SIZE, SIZE), (0, 0, 0, 0))
    tile.paste(art, (off, off), mask)
    canvas = Image.alpha_composite(canvas, tile)
    canvas.save(HERE / "AppIcon.png")
    # smaller copy built into the program: eframe sets it as the Dock / window icon at runtime
    canvas.resize((512, 512), Image.LANCZOS).save(HERE / "AppIcon-512.png", optimize=True)
    print("wrote", HERE / "AppIcon.png", "and AppIcon-512.png")


if __name__ == "__main__":
    main()
