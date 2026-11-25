"""Turn the square artwork (icon-source.png) into a macOS-style icon (AppIcon.png, AppIcon-512.png)
and the Windows pictures: AppIcon.ico that build.rs embeds in the executable and AppIcon-windows.png
that the running window uses.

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
    write_ico()
    write_icon_composer()


def windows_picture() -> Image.Image:
    """Windows icons are glyphs that fill their square (Chrome's ball, GitHub's cat), so the
    taskbar gets the bare diamond cut out of its black surroundings and scaled to nearly the
    whole canvas, with no tile. The macOS picture keeps the Dock's tile and margin, inside
    which the stone was less than half the size of the neighbouring taskbar icons."""
    diamond = cut_out_diamond()
    scale = SIZE * 0.96 / max(diamond.size)
    diamond = diamond.resize((round(diamond.width * scale), round(diamond.height * scale)), Image.LANCZOS)
    out = Image.new("RGBA", (SIZE, SIZE), (0, 0, 0, 0))
    out.paste(diamond, ((SIZE - diamond.width) // 2, (SIZE - diamond.height) // 2), diamond)
    return out


def write_ico() -> None:
    """AppIcon.ico: the Windows picture at the sizes Windows uses for the taskbar, Start menu and
    Explorer. Pinned shortcuts and Explorer read it from the executable, where build.rs puts it;
    the running window gets AppIcon-windows.png from eframe, so both look the same."""
    art = windows_picture()
    art.resize((512, 512), Image.LANCZOS).save(HERE / "AppIcon-windows.png", optimize=True)
    sizes = [(s, s) for s in (256, 128, 64, 48, 32, 24, 16)]
    art.save(HERE / "AppIcon.ico", format="ICO", sizes=sizes)
    print("wrote", HERE / "AppIcon.ico", "and AppIcon-windows.png")


_DIAMOND: Image.Image | None = None


def cut_out_diamond() -> Image.Image:
    """The diamond from icon-source.png with its black background removed and the dark glow
    around the stone faded to transparent, cropped to its bounds."""
    global _DIAMOND
    if _DIAMOND is not None:
        return _DIAMOND
    src = Image.open(HERE / "icon-source.png").convert("RGB")
    # background = the black area connected to the corners
    marked = src.copy()
    for corner in [(0, 0), (src.width - 1, 0), (0, src.height - 1), (src.width - 1, src.height - 1)]:
        ImageDraw.floodfill(marked, corner, (255, 0, 255), thresh=40)
    mask = Image.new("L", src.size, 0)
    mpx, spx = marked.load(), mask.load()
    for y in range(src.height):
        for x in range(src.width):
            if mpx[x, y] != (255, 0, 255):
                spx[x, y] = 255
    mask = mask.filter(ImageFilter.GaussianBlur(1.2))
    # the dark glow around the stone fades out instead of leaving a dark ring
    diamond = Image.new("RGBA", src.size)
    dpx, mpx2 = diamond.load(), mask.load()
    spx2 = src.load()
    for y in range(src.height):
        for x in range(src.width):
            r, g, b = spx2[x, y]
            a = mpx2[x, y] / 255 * min(1.0, max(r, g, b) / 70)
            if a <= 0.01:
                dpx[x, y] = (0, 0, 0, 0)
            else:
                dpx[x, y] = (min(255, round(r / a)), min(255, round(g / a)), min(255, round(b / a)), round(a * 255))
    diamond = diamond.crop(diamond.getchannel("A").getbbox())
    _DIAMOND = diamond
    return diamond


def write_icon_composer() -> None:
    """AppIcon.icon: an Icon Composer document (macOS 26 Liquid Glass). The diamond, cut out
    of its black background, is one glass layer over a dark fill; the system adds the glass
    rim, lighting, tinting and dark/clear looks like for every other app. Compiled by
    `xcrun actool` in release-macos.sh."""
    import json

    diamond = cut_out_diamond()
    # the diamond fills about 72% of the 1024 canvas, centred
    scale = 740 / max(diamond.size)
    diamond = diamond.resize((round(diamond.width * scale), round(diamond.height * scale)), Image.LANCZOS)
    layer = Image.new("RGBA", (SIZE, SIZE), (0, 0, 0, 0))
    layer.paste(diamond, ((SIZE - diamond.width) // 2, (SIZE - diamond.height) // 2), diamond)
    doc = HERE / "AppIcon.icon"
    (doc / "Assets").mkdir(parents=True, exist_ok=True)
    layer.save(doc / "Assets" / "Diamond.png", optimize=True)
    spec = {
        "fill": {"solid": "srgb:0.06,0.06,0.08,1.00000"},
        "groups": [
            {
                "layers": [{"image-name": "Diamond.png", "name": "Diamond", "glass": True}],
                "shadow": {"kind": "neutral", "opacity": 0.5},
                "translucency": {"enabled": True, "value": 0.3},
            }
        ],
        "supported-platforms": {"squares": "shared"},
    }
    (doc / "icon.json").write_text(json.dumps(spec, indent=2) + "\n")
    print("wrote", doc)


if __name__ == "__main__":
    main()
