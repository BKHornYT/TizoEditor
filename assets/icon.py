"""Draws the TizoEditor icon: run from the project folder."""
from PIL import Image, ImageDraw

def draw(size):
    s = 1024
    grad = Image.new("RGB", (s, s))
    d = ImageDraw.Draw(grad)
    a, b = (11, 87, 208), (11, 87, 208)
    for i in range(2 * s):
        t = i / (2 * s)
        d.line([(i, 0), (i - s, s)], fill=tuple(round(a[c] + (b[c] - a[c]) * t) for c in range(3)), width=2)
    mask = Image.new("L", (s, s), 0)
    ImageDraw.Draw(mask).rounded_rectangle([24, 24, s - 24, s - 24], radius=230, fill=255)
    img = Image.new("RGBA", (s, s), (0, 0, 0, 0))
    img.paste(grad, (0, 0), mask)
    d = ImageDraw.Draw(img)
    ink = (255, 255, 255, 255)
    soft = (168, 199, 250, 255)
    # a T between two trim handles
    d.rounded_rectangle([322, 270, 702, 376], radius=30, fill=ink)
    d.rounded_rectangle([458, 270, 566, 760], radius=30, fill=ink)
    for x, way in ((176, 1), (848, -1)):
        d.line([(x + 70 * way, 270), (x, 270), (x, 760), (x + 70 * way, 760)], fill=soft, width=58, joint="curve")
    return img.resize((size, size), Image.LANCZOS)

draw(256).save("assets/app.ico", sizes=[(n, n) for n in (16, 24, 32, 48, 64, 128, 256)])
open("assets/icon.rgba", "wb").write(draw(64).tobytes())
draw(256).save("assets/icon.png")
