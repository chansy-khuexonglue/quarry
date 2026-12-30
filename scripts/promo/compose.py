import sys
from PIL import Image, ImageDraw, ImageFilter, ImageFont
RAW, OUT, ICON = sys.argv[1], sys.argv[2], sys.argv[3]
W, H = 2880, 1800
SF = "/System/Library/Fonts/SFNS.ttf"

def font(size, weight="Bold"):
    f = ImageFont.truetype(SF, size)
    try: f.set_variation_by_name(weight)
    except Exception: pass
    return f

def gradient(top, bottom, glow):
    bg = Image.new("RGB", (W, H), top)
    d = ImageDraw.Draw(bg)
    for y in range(H):
        t = y / H
        d.line([(0, y), (W, y)], fill=tuple(int(top[i] + (bottom[i] - top[i]) * t) for i in range(3)))
    # soft accent glow behind the window
    g = Image.new("L", (W, H), 0)
    ImageDraw.Draw(g).ellipse((W*0.15, H*0.35, W*0.85, H*1.25), fill=110)
    g = g.filter(ImageFilter.GaussianBlur(220))
    bg.paste(Image.new("RGB", (W, H), glow), (0, 0), g)
    return bg

BOTTOM = 110  # margin under the window

def fit(shot, width, y):
    """Width that keeps the framed window above the bottom margin."""
    avail = H - y - BOTTOM - 52
    return int(min(width, avail * shot.width / shot.height))

def window(shot, width, dark):
    """Screenshot in a macOS window frame with traffic lights."""
    shot = shot.resize((width, int(shot.height * width / shot.width)), Image.LANCZOS)
    bar = 52
    w, h = shot.width, shot.height + bar
    win = Image.new("RGBA", (w, h), (0, 0, 0, 0))
    frame = Image.new("RGBA", (w, h), (24, 24, 24, 255) if dark else (238, 238, 238, 255))
    frame.paste(shot, (0, bar))
    d = ImageDraw.Draw(frame)
    for i, c in enumerate([(255, 95, 87), (254, 188, 46), (40, 200, 64)]):
        cx = 30 + i * 36
        d.ellipse((cx - 11, bar // 2 - 11, cx + 11, bar // 2 + 11), fill=c)
    tf = font(22, "Semibold")
    title = "Quarry"
    tw = d.textlength(title, font=tf)
    d.text(((w - tw) / 2, bar / 2 - 13), title, font=tf, fill=(170, 170, 170) if dark else (90, 90, 90))
    mask = Image.new("L", (w, h), 0)
    ImageDraw.Draw(mask).rounded_rectangle((0, 0, w - 1, h - 1), radius=22, fill=255)
    win.paste(frame, (0, 0), mask)
    border = ImageDraw.Draw(win)
    border.rounded_rectangle((0, 0, w - 1, h - 1), radius=22, outline=(255, 255, 255, 40) if dark else (0, 0, 0, 40), width=2)
    return win

def place(bg, win, x, y):
    shadow = Image.new("RGBA", (bg.width, bg.height), (0, 0, 0, 0))
    ImageDraw.Draw(shadow).rounded_rectangle((x, y + 30, x + win.width, y + win.height + 30), radius=30, fill=(0, 0, 0, 150))
    shadow = shadow.filter(ImageFilter.GaussianBlur(45))
    out = bg.convert("RGBA")
    out.alpha_composite(shadow)
    out.alpha_composite(win, (x, y))
    return out

def headline(img, title, sub, dark, top=120, logo=False):
    d = ImageDraw.Draw(img)
    tf, sf = font(104, "Bold"), font(44, "Regular")
    fg = (255, 255, 255) if dark else (20, 28, 24)
    mg = (180, 196, 186) if dark else (75, 90, 82)
    x0 = W / 2
    if logo:
        icon = Image.open(ICON).convert("RGBA").resize((150, 150), Image.LANCZOS)
        img.alpha_composite(icon, (int(x0 - 75), top - 40))
        top += 140
    tw = d.textlength(title, font=tf)
    d.text((x0 - tw / 2, top), title, font=tf, fill=fg)
    sw = d.textlength(sub, font=sf)
    d.text((x0 - sw / 2, top + 140), sub, font=sf, fill=mg)
    return top + 140 + 80

DARK_BG = ((9, 20, 14), (5, 8, 7), (24, 110, 60))
LIGHT_BG = ((236, 248, 240), (214, 236, 222), (150, 230, 180))

def promo(name, shot, title, sub, dark=True, logo=False, width=2300):
    top, bottom, glow = DARK_BG if dark else LIGHT_BG
    bg = gradient(top, bottom, glow).convert("RGBA")
    y = headline(bg, title, sub, dark, logo=logo)
    img = Image.open(f"{RAW}/{shot}.png").convert("RGB")
    win = window(img, fit(img, width, y + 10), dark)
    out = place(bg, win, (W - win.width) // 2, y + 10)
    out.convert("RGB").save(f"{OUT}/{name}.png", optimize=True)

promo("01-hero", "query-dark", "Quarry", "A fast, native database manager for MySQL, PostgreSQL and SQLite", logo=True, width=2160)
promo("02-ai-assistant", "ai-dark", "Ask Claude about your data", "Write, explain and fix SQL in a chat beside your editor")
promo("03-table-editor", "table-light", "Browse and edit tables", "Filter, sort, page and edit rows in place, then export to CSV", dark=False)
promo("04-collections", "collections-dark", "Keep your queries organised", "Save queries in collections and folders, Postman-style")
promo("05-structure", "structure-dark", "See every table's structure", "Columns, types, keys and DDL, with a visual table designer")

# Dark + light split
top, bottom, glow = DARK_BG
bg = gradient(top, bottom, glow).convert("RGBA")
y = headline(bg, "Dark or light, your choice", "A clean, VS Code–style layout in both themes", True)
qd = Image.open(f"{RAW}/query-dark.png").convert("RGB")
dark = window(qd, fit(qd, 2300, y + 10), True)
light = window(Image.open(f"{RAW}/query-light.png").convert("RGB"), dark.width, False)
split = dark.copy()
m = Image.new("L", dark.size, 0)
ImageDraw.Draw(m).polygon([(dark.width * 0.58, 0), (dark.width, 0), (dark.width, dark.height), (dark.width * 0.42, dark.height)], fill=255)
split.paste(light, (0, 0), m)
out = place(bg, split, (W - split.width) // 2, y + 10)
out.convert("RGB").save(f"{OUT}/06-themes.png", optimize=True)
print("ok")
