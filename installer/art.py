"""Images de l'assistant d'installation, claires et sombres. Usage : python installer/art.py"""
import os
from PIL import Image, ImageDraw, ImageFilter, ImageFont

HERE = os.path.dirname(os.path.abspath(__file__))
TEAL = (116, 217, 206)
THEMES = {
    "light": dict(top=(226, 243, 241), low=(250, 252, 252), ink=(20, 23, 31), soft=(87, 97, 115), card=(255, 255, 255), bar=(241, 244, 246), line=(205, 214, 221)),
    "dark": dict(top=(26, 52, 58), low=(16, 19, 26), ink=(232, 236, 244), soft=(156, 166, 187), card=(27, 31, 42), bar=(36, 42, 56), line=(70, 79, 99)),
}


def font(size, bold=False):
    return ImageFont.truetype("segoeuib.ttf" if bold else "segoeui.ttf", size)


def side(theme):
    """Panneau de l'accueil et de la fin : une fenêtre d'aperçu stylisée."""
    c = THEMES[theme]
    k = 2
    w, h = 328 * k, 628 * k
    image = Image.new("RGB", (w, h))
    draw = ImageDraw.Draw(image)
    for y in range(h):
        t = y / h
        draw.line([(0, y), (w, y)], fill=tuple(round(a + (b - a) * t) for a, b in zip(c["top"], c["low"])))

    def window(x, y, ww, hh):
        shadow = Image.new("RGBA", image.size, (0, 0, 0, 0))
        ImageDraw.Draw(shadow).rounded_rectangle([x, y + 10 * k, x + ww, y + hh + 10 * k], 14 * k, fill=(0, 0, 0, 80))
        image.paste(Image.new("RGB", image.size, (0, 0, 0)), mask=shadow.filter(ImageFilter.GaussianBlur(14 * k)).getchannel("A"))
        d = ImageDraw.Draw(image)
        d.rounded_rectangle([x, y, x + ww, y + hh], 14 * k, fill=c["card"], outline=c["line"], width=k)
        return d

    d = window(44 * k, 96 * k, 240 * k, 190 * k)
    d.rounded_rectangle([45 * k, 97 * k, 283 * k, 128 * k], 13 * k, fill=c["bar"])
    d.rectangle([45 * k, 114 * k, 283 * k, 128 * k], fill=c["bar"])
    d.rounded_rectangle([58 * k, 107 * k, 70 * k, 119 * k], 3 * k, fill=TEAL)
    d.rounded_rectangle([80 * k, 110 * k, 160 * k, 116 * k], 3 * k, fill=c["soft"])
    colors = [(196, 167, 255), c["line"], (156, 219, 165), (245, 185, 122), c["line"], (124, 196, 248)]
    for i, (a, b) in enumerate([(60, 110), (74, 196), (74, 150), (88, 226), (88, 170), (60, 128)]):
        y = (146 + i * 21) * k
        d.rounded_rectangle([a * k, y, b * k, y + 7 * k], 3 * k, fill=colors[i])
        d.rounded_rectangle([(b + 8) * k, y, min(b + 58, 268) * k, y + 7 * k], 3 * k, fill=c["line"])
    # La touche Espace, geste central de l'application.
    d = window(84 * k, 322 * k, 160 * k, 44 * k)
    d.line([(128 * k, 341 * k), (128 * k, 350 * k), (200 * k, 350 * k), (200 * k, 341 * k)], fill=TEAL, width=4 * k, joint="curve")

    d.text((44 * k, 430 * k), "RQuickLook", font=font(34 * k, True), fill=c["ink"])
    d.text((44 * k, 482 * k), "Aperçu instantané\npour Windows", font=font(18 * k), fill=c["soft"], spacing=6 * k)
    return image


def main():
    icon = Image.open(os.path.join(HERE, "..", "assets", "rquicklook.ico"))
    icon.size = (256, 256)
    icon = icon.convert("RGBA")
    for theme in THEMES:
        full = side(theme)
        for scale in (100, 150, 200):
            size = (164 * scale // 100, 314 * scale // 100)
            full.resize(size, Image.LANCZOS).save(os.path.join(HERE, "images", f"side-{theme}-{scale}.png"), optimize=True)
    for edge in (58, 87, 116):
        icon.resize((edge, edge), Image.LANCZOS).save(os.path.join(HERE, "images", f"icon-{edge}.png"), optimize=True)


main()
