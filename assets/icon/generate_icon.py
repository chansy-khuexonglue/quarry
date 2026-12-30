#!/usr/bin/env python3
"""Generates the Quarry app icon (assets/icon/quarry-1024.png).

Design: a macOS-style superellipse tile with a green gradient, a stack of
three hewn-"stone" database discs and an amber gem on top: the data you dig
out of the quarry.

Requires Pillow:  python3 -m pip install pillow
Usage:            python3 assets/icon/generate_icon.py [output.png]
"""

import math
import sys
from pathlib import Path

from PIL import Image, ImageChops, ImageDraw, ImageFilter

SS = 4                      # supersampling factor
SIZE = 1024 * SS            # working canvas
TILE = 824 * SS             # Apple icon grid: 824px tile on a 1024px canvas
MARGIN = (SIZE - TILE) // 2


def lerp(a, b, t):
    return tuple(round(x + (y - x) * t) for x, y in zip(a, b))


def hex_rgb(h):
    h = h.lstrip("#")
    return tuple(int(h[i:i + 2], 16) for i in (0, 2, 4))


def superellipse(cx, cy, rx, ry, n=5.0, steps=720):
    pts = []
    for i in range(steps):
        a = 2 * math.pi * i / steps
        c, s = math.cos(a), math.sin(a)
        x = abs(c) ** (2 / n) * rx * (1 if c >= 0 else -1)
        y = abs(s) ** (2 / n) * ry * (1 if s >= 0 else -1)
        pts.append((cx + x, cy + y))
    return pts


def vertical_gradient(w, h, top, bottom):
    grad = Image.linear_gradient("L").resize((w, h))
    return Image.composite(Image.new("RGBA", (w, h), bottom + (255,)), Image.new("RGBA", (w, h), top + (255,)), grad)


def horizontal_shade(w, h, edge, center):
    """Cylindrical shading: darker at the edges, lighter in the middle."""
    row = Image.new("L", (w, 1))
    row.putdata([round(255 * (1 - abs((x / (w - 1)) * 2 - 1) ** 1.6)) for x in range(w)])
    mask = row.resize((w, h))
    return Image.composite(Image.new("RGBA", (w, h), center + (255,)), Image.new("RGBA", (w, h), edge + (255,)), mask)


def paste_masked(canvas, layer, mask, xy=(0, 0)):
    full = Image.new("RGBA", canvas.size, (0, 0, 0, 0))
    full.paste(layer, xy, mask)
    return Image.alpha_composite(canvas, full)


def draw_disc(canvas, cx, top_y, w, thickness, palette):
    """A database disc: elliptical top face over a shaded cylindrical side."""
    eh = w * 0.30
    left, right = cx - w / 2, cx + w / 2

    # Side band (rectangle + bottom half-ellipse), cylindrically shaded.
    side_mask = Image.new("L", canvas.size, 0)
    d = ImageDraw.Draw(side_mask)
    d.rectangle([left, top_y + eh / 2, right, top_y + eh / 2 + thickness], fill=255)
    d.ellipse([left, top_y + thickness, right, top_y + thickness + eh], fill=255)
    shade = horizontal_shade(int(w), canvas.size[1], palette["side_edge"], palette["side_mid"])
    canvas = paste_masked(canvas, shade, side_mask.crop((int(left), 0, int(left) + int(w), canvas.size[1])), (int(left), 0))

    # Strata line across the side for a hewn-stone feel.
    line = Image.new("RGBA", canvas.size, (0, 0, 0, 0))
    ImageDraw.Draw(line).arc(
        [left, top_y + thickness * 0.55, right, top_y + thickness * 0.55 + eh],
        start=10, end=170, fill=palette["strata"] + (110,), width=int(SS * 3),
    )
    canvas = Image.alpha_composite(canvas, line)

    # Top face with a soft gradient and a bright rim.
    face_mask = Image.new("L", canvas.size, 0)
    ImageDraw.Draw(face_mask).ellipse([left, top_y, right, top_y + eh], fill=255)
    face = vertical_gradient(canvas.size[0], int(eh) + 2, palette["top_light"], palette["top_dark"])
    canvas = paste_masked(
        canvas, face, face_mask.crop((0, int(top_y), canvas.size[0], int(top_y) + int(eh) + 2)), (0, int(top_y))
    )
    rim = Image.new("RGBA", canvas.size, (0, 0, 0, 0))
    ImageDraw.Draw(rim).ellipse([left, top_y, right, top_y + eh], outline=(255, 255, 255, 150), width=int(SS * 3))
    return Image.alpha_composite(canvas, rim)


def draw_gem(canvas, cx, cy, size):
    """A faceted amber gem (crown + pavilion)."""
    w, crown_h, pav_h = size, size * 0.28, size * 0.55
    table_w = w * 0.52
    top = cy - crown_h
    girdle = cy
    tip = (cx, cy + pav_h)
    pts = {
        "tl": (cx - table_w / 2, top), "tr": (cx + table_w / 2, top),
        "gl": (cx - w / 2, girdle), "gr": (cx + w / 2, girdle),
        "gml": (cx - w / 6, girdle), "gmr": (cx + w / 6, girdle),
        "tm": (cx, top),
    }
    facets = [
        ([pts["tl"], pts["tm"], pts["gml"], pts["gl"]], "#fde68a"),
        ([pts["tm"], pts["tr"], pts["gr"], pts["gmr"]], "#fcd34d"),
        ([pts["tm"], pts["gmr"], pts["gml"]], "#fef3c7"),
        ([pts["gl"], pts["gml"], tip], "#f59e0b"),
        ([pts["gml"], pts["gmr"], tip], "#fbbf24"),
        ([pts["gmr"], pts["gr"], tip], "#d97706"),
    ]
    # Glow behind the gem.
    glow = Image.new("RGBA", canvas.size, (0, 0, 0, 0))
    r = size * 0.95
    ImageDraw.Draw(glow).ellipse([cx - r, cy - r * 0.8, cx + r, cy + r * 0.9], fill=(251, 191, 36, 90))
    canvas = Image.alpha_composite(canvas, glow.filter(ImageFilter.GaussianBlur(size * 0.35)))

    layer = Image.new("RGBA", canvas.size, (0, 0, 0, 0))
    d = ImageDraw.Draw(layer)
    for poly, color in facets:
        d.polygon(poly, fill=hex_rgb(color) + (255,))
    outline = [pts["tl"], pts["tr"], pts["gr"], tip, pts["gl"]]
    d.line(outline + [outline[0]], fill=(146, 64, 14, 200), width=int(SS * 4), joint="curve")
    d.line([pts["gl"], pts["gr"]], fill=(146, 64, 14, 120), width=int(SS * 3))
    # Sparkle
    sx, sy, sr = cx - w * 0.16, top + crown_h * 0.35, size * 0.09
    d.polygon([(sx, sy - sr), (sx + sr * 0.25, sy), (sx, sy + sr), (sx - sr * 0.25, sy)], fill=(255, 255, 255, 230))
    d.polygon([(sx - sr, sy), (sx, sy - sr * 0.25), (sx + sr, sy), (sx, sy + sr * 0.25)], fill=(255, 255, 255, 230))
    return Image.alpha_composite(canvas, layer)


def main(out_path):
    canvas = Image.new("RGBA", (SIZE, SIZE), (0, 0, 0, 0))
    cx, cy = SIZE / 2, SIZE / 2
    tile_poly = superellipse(cx, cy, TILE / 2, TILE / 2)

    # Drop shadow
    shadow = Image.new("RGBA", canvas.size, (0, 0, 0, 0))
    ImageDraw.Draw(shadow).polygon([(x, y + 14 * SS) for x, y in tile_poly], fill=(0, 0, 0, 110))
    canvas = Image.alpha_composite(canvas, shadow.filter(ImageFilter.GaussianBlur(18 * SS)))

    # Tile background: green gradient + top-left sheen
    tile_mask = Image.new("L", canvas.size, 0)
    ImageDraw.Draw(tile_mask).polygon(tile_poly, fill=255)
    bg = vertical_gradient(SIZE, SIZE, hex_rgb("#22c55e"), hex_rgb("#0b3b20"))
    sheen = Image.new("RGBA", canvas.size, (0, 0, 0, 0))
    ImageDraw.Draw(sheen).ellipse([cx - TILE * 0.55, MARGIN - TILE * 0.35, cx + TILE * 0.55, MARGIN + TILE * 0.30],
                                  fill=(255, 255, 255, 34))
    bg = Image.alpha_composite(bg, sheen.filter(ImageFilter.GaussianBlur(90 * SS)))
    canvas = paste_masked(canvas, bg, tile_mask)

    # Inner hairline for definition
    edge = Image.new("RGBA", canvas.size, (0, 0, 0, 0))
    ImageDraw.Draw(edge).line(tile_poly + [tile_poly[0]], fill=(255, 255, 255, 40), width=3 * SS)
    canvas = Image.alpha_composite(canvas, edge)

    # Database stack: three equal "stone" discs, like hewn quarry blocks.
    stone = {
        "top_light": hex_rgb("#ffffff"), "top_dark": hex_rgb("#d1f5de"),
        "side_edge": hex_rgb("#5aa877"), "side_mid": hex_rgb("#c2ecd1"),
        "strata": hex_rgb("#3d8a5c"),
    }
    disc_w = TILE * 0.56
    thickness = TILE * 0.105
    step = thickness + TILE * 0.035          # vertical distance between discs
    eh = disc_w * 0.30
    stack_h = 2 * step + thickness + eh
    gem_size = TILE * 0.27
    # Centre stack + gem vertically (gem rises ~0.45*size above the top face).
    total_h = stack_h + gem_size * 0.45
    top_y0 = cy - total_h / 2 + gem_size * 0.45 + TILE * 0.03

    disc_shadow = Image.new("RGBA", canvas.size, (0, 0, 0, 0))
    bottom = top_y0 + 2 * step + thickness
    ImageDraw.Draw(disc_shadow).ellipse(
        [cx - disc_w * 0.55, bottom + eh * 0.35, cx + disc_w * 0.55, bottom + eh * 1.25], fill=(4, 30, 14, 130)
    )
    canvas = Image.alpha_composite(canvas, disc_shadow.filter(ImageFilter.GaussianBlur(16 * SS)))
    for i in (2, 1, 0):  # bottom first so upper discs overlap
        canvas = draw_disc(canvas, cx, top_y0 + i * step, disc_w, thickness, stone)

    # The gem rests on the top face.
    canvas = draw_gem(canvas, cx, top_y0 + eh * 0.5 - gem_size * 0.42, gem_size)

    canvas = canvas.resize((1024, 1024), Image.LANCZOS)
    Path(out_path).parent.mkdir(parents=True, exist_ok=True)
    canvas.save(out_path)
    print(f"wrote {out_path}")
    # Windows icon with the standard sizes.
    ico_path = Path(out_path).with_name("quarry.ico")
    canvas.save(ico_path, sizes=[(16, 16), (24, 24), (32, 32), (48, 48), (64, 64), (128, 128), (256, 256)])
    print(f"wrote {ico_path}")


if __name__ == "__main__":
    main(sys.argv[1] if len(sys.argv) > 1 else str(Path(__file__).with_name("quarry-1024.png")))
