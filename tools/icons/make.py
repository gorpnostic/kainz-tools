"""Draws the weather icons and the Ask AI twinkle (SVG, rasterized by headless Chrome) into assets/icons.png:
one 192 px cell per icon, first row for dark backgrounds, second for light ones.
Usage: python tools/icons/make.py [preview.png]      (needs Chrome and Pillow)"""
import subprocess, sys, tempfile, pathlib, os
from PIL import Image

CELL = 192
ORDER = ["sun", "moon", "mostly_day", "mostly_night", "partly_day", "partly_night", "cloudy", "fog", "drizzle", "rain", "sleet", "snow", "storm", "ask"]
CLOUD = "M17.5 50 A11.5 11.5 0 0 1 15.6 27.2 A16 16 0 0 1 46 24.6 A12.8 12.8 0 0 1 47 50 Z"

def grad(i, a, b, x2=0, y2=1):
    return f'<linearGradient id="{i}" x1="0" y1="0" x2="{x2}" y2="{y2}"><stop offset="0" stop-color="{a}"/><stop offset="1" stop-color="{b}"/></linearGradient>'

def icons(light, u):
    c = dict(cloud=("#C7D6E8", "#8FA8C6"), back=("#93A8C4", "#6F88A8"), dark=("#8496AF", "#55667F"), moon=("#8F9CE6", "#5A68BE"), snow="#4BA6EA", fog="#8FA3BC") if light else \
        dict(cloud=("#FFFFFF", "#C3D3E8"), back=("#A9BBD3", "#7D92B0"), dark=("#A3B2C8", "#66768F"), moon=("#F5F3FF", "#B4BEF0"), snow="#E9F5FF", fog="#B9C8DC")
    defs = "".join([grad(u+"sun", "#FFDD55", "#FF9B21", 0.4), grad(u+"moon", *c["moon"], x2=0.5), grad(u+"cloud", *c["cloud"]), grad(u+"back", *c["back"]), grad(u+"dark", *c["dark"]),
                    grad(u+"rain", "#6FD0FF", "#2B86F0"), grad(u+"bolt", "#FFE552", "#FF9F1A")])
    f = lambda g: f'fill="url(#{u}{g})"'
    n = [0]
    def cut(body, shape, tf):
        """body with a gap around the cloud that sits in front of it"""
        n[0] += 1
        i = f"{u}m{n[0]}"
        return f'<mask id="{i}" maskUnits="userSpaceOnUse" x="0" y="0" width="64" height="64"><rect width="64" height="64" fill="#fff"/><path d="{shape}" transform="{tf}" fill="#000" stroke="#000" stroke-width="6" stroke-linejoin="round"/></mask><g mask="url(#{i})">{body}</g>'
    def sun(x, y, k=1.0, hide=()):
        rays = "".join(f'<rect x="-2.9" y="-28" width="5.8" height="9" rx="2.9" transform="rotate({a})" {f("ray")}/>' for a in range(0, 360, 45) if a not in hide).replace(f("ray"), 'fill="#FFB52E"')
        return f'<g transform="translate({x} {y}) scale({k})">{rays}<circle r="14.5" {f("sun")}/></g>'
    def moon(x, y, k=1.0, turn=0):
        return f'<path transform="translate({x} {y}) scale({k}) rotate({turn})" d="M-3.5 -24 A24 24 0 1 0 23.5 6.5 A19.5 19.5 0 0 1 -3.5 -24 Z" {f("moon")} stroke="url(#{u}moon)" stroke-width="2" stroke-linejoin="round"/>'
    def cloud(tf="", g="cloud"):
        return f'<path d="{CLOUD}" transform="{tf}" {f(g)}/>'
    def drop(x, y, h=11.0, wd=4.8):
        return f'<rect x="{-wd/2}" y="0" width="{wd}" height="{h}" rx="{wd/2}" transform="translate({x} {y}) rotate(20)" {f("rain")}/>'
    def flake(x, y, r=4.8):
        return "".join(f'<path d="M0 {-r}V{r}" transform="translate({x} {y}) rotate({a})" stroke="{c["snow"]}" stroke-width="2.6" stroke-linecap="round"/>' for a in (0, 60, 120))
    up = "translate(0 -9)"       # the cloud with weather under it
    out = {}
    out["sun"] = sun(32, 32)
    out["moon"] = moon(31, 33)
    small = "translate(24 27) scale(.62)"
    out["mostly_day"] = cut(sun(29, 29, .94), CLOUD, small) + cloud(small)
    out["mostly_night"] = cut(moon(28, 30, .9), CLOUD, "translate(23 23) scale(.66)") + cloud("translate(23 23) scale(.66)")
    big = "translate(-1 9) scale(.93)"
    out["partly_day"] = cut(sun(41, 23, .78, (180, 225, 270)), CLOUD, big) + cloud(big)
    out["partly_night"] = cut(moon(42, 23, .76, -130), CLOUD, big) + cloud(big)
    out["cloudy"] = cut(cloud("translate(22 2) scale(.66)", "back"), CLOUD, big) + cloud(big)
    out["fog"] = cloud("translate(0 -11)") + f'<g stroke="{c["fog"]}" stroke-width="4.6" stroke-linecap="round"><path d="M11 47H45M53 47H53.1M20 56.500H52"/></g>'
    out["drizzle"] = cloud(up) + drop(22, 46, 7, 4.4) + drop(34, 51, 7, 4.4) + drop(46, 46, 7, 4.4)
    out["rain"] = cloud(up) + drop(21.5, 45) + drop(34.5, 48.500) + drop(47.5, 45)
    out["sleet"] = cloud(up) + drop(21.5, 45) + flake(32.5, 54) + drop(47.5, 45)
    out["snow"] = cloud(up) + flake(18, 49) + flake(32, 55) + flake(46, 49)
    bolt = "M36 34 L23 49.500 H31 L27.5 62 L42 45 H33.500 Z"
    n[0] += 1
    out["storm"] = f'<mask id="{u}b" maskUnits="userSpaceOnUse" x="0" y="0" width="64" height="64"><rect width="64" height="64" fill="#fff"/><path d="{bolt}" fill="#000" stroke="#000" stroke-width="7" stroke-linejoin="round"/></mask><g mask="url(#{u}b)">{cloud(up, "dark")}</g><path d="{bolt}" {f("bolt")} stroke="url(#{u}bolt)" stroke-width="2.4" stroke-linejoin="round"/>' + drop(16.5, 45) + drop(51, 45)
    # the AI twinkle: a full four-pointed star with soft tips, and a small one; white, colored in the app
    def star(x, y, r, waist, tip):
        r -= tip
        k = waist * r
        return f'<path d="M{x} {y-r} Q{x+k} {y-k} {x+r} {y} Q{x+k} {y+k} {x} {y+r} Q{x-k} {y+k} {x-r} {y} Q{x-k} {y-k} {x} {y-r} Z" fill="#fff" stroke="#fff" stroke-width="{2*tip}" stroke-linejoin="round"/>'
    out["ask"] = star(27, 36, 25, .17, 2.2) + star(51, 13, 11, .2, 1.8)
    return defs, out

def main():
    root = pathlib.Path(__file__).resolve().parents[2]
    body = ""
    for row, light in enumerate((False, True)):
        defs, ic = icons(light, "l" if light else "d")
        body += f'<svg width="0" height="0" style="position:absolute"><defs>{defs}</defs></svg>'
        for col, k in enumerate(ORDER):
            body += f'<svg style="position:absolute;left:{col*CELL}px;top:{row*CELL}px" width="{CELL}" height="{CELL}" viewBox="0 0 64 64">{ic[k]}</svg>'
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as t:
        t = pathlib.Path(t)
        (t / "i.html").write_text(f"<!doctype html><body style='margin:0'>{body}", encoding="utf-8")
        chrome = pathlib.Path(os.environ["ProgramFiles"]) / "Google/Chrome/Application/chrome.exe"
        subprocess.run([str(chrome), "--headless=new", "--disable-gpu", "--hide-scrollbars", "--force-device-scale-factor=1", f"--user-data-dir={t/'p'}", "--default-background-color=00000000",
                        f"--window-size={CELL*len(ORDER)},{CELL*2+200}", f"--screenshot={t/'o.png'}", (t / "i.html").as_uri()], check=True, capture_output=True, timeout=60)
        im = Image.open(t / "o.png").convert("RGBA").crop((0, 0, CELL * len(ORDER), CELL * 2))
    im.save(root / "assets" / "icons.png", optimize=True)
    if len(sys.argv) > 1:   # every icon at the sizes the app uses, on both backgrounds
        sizes = (96, 48, 30, 22)
        pv = Image.new("RGB", (len(ORDER) * 104, 2 * 230), "#2b2b2b")
        pv.paste("#fbfcfe", (0, 230, pv.width, 460))
        for r in range(2):
            for i in range(len(ORDER)):
                cell = im.crop((i * CELL, r * CELL, (i + 1) * CELL, (r + 1) * CELL))
                if ORDER[i] == "ask":
                    cell = Image.merge("RGBA", (*Image.new("RGB", cell.size, "#4cc2ff" if r == 0 else "#0067c0").split(), cell.getchannel("A")))
                y = r * 230 + 6
                for s in sizes:
                    q = cell.resize((s, s), Image.BOX)
                    pv.paste(q, (i * 104 + 52 - s // 2, y), q)
                    y += s + 6
        pv.save(sys.argv[1])
    print((root / "assets" / "icons.png").stat().st_size, "bytes")

main()
