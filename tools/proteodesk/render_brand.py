#!/usr/bin/env python3
"""Draw every icon and banner of ProteoDesk from the three files in res/brand.

    python3 tools/proteodesk/render_brand.py

Edit glyph.svg, glyph-small.svg (up to 24 pixels) or wordmark.svg, then run it.
It needs Google Chrome or Chromium (set CHROME to its path if it is not found).
Do not edit the written files by hand.
"""

import base64
import json
import os
import re
import shutil
import struct
import subprocess
import tempfile
import zlib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
BRAND = ROOT / "res/brand"
ANDROID = ROOT / "flutter/android/app/src/main/res"
IOS = ROOT / "flutter/ios/Runner/Assets.xcassets/AppIcon.appiconset"
MAC_CHROME = "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome"

BLUE = "#0f4c81"
INK = "#152536"
WHITE = "#fff"
SMALL = 24  # up to this size the pointer is left out
ICO_SIZES = (16, 20, 24, 32, 40, 48, 64, 96, 128, 256)
DENSITIES = {"mdpi": 1, "hdpi": 1.5, "xhdpi": 2, "xxhdpi": 3, "xxxhdpi": 4}
# macOS cannot read PNG data in the old 16 and 32 pixel entries (icp4, icp5).
# It takes these sizes from ic11, which is 16 points on a sharp display.
ICNS = {"ic11": 32, "ic12": 64, "ic07": 128,
        "ic13": 256, "ic08": 256, "ic14": 512, "ic09": 512, "ic10": 1024}


def inner(name):
    text = (BRAND / name).read_text(encoding="utf-8")
    return re.search(r"<svg[^>]*>(.*)</svg>", text, re.S).group(1)


def width_of(name):
    text = (BRAND / name).read_text(encoding="utf-8")
    return int(re.search(r'viewBox="0 0 (\d+) ', text).group(1))


def svg(body, width=512, height=512):
    return (f'<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}" '
            f'viewBox="0 0 {width} {height}">{body}</svg>\n')


def glyph(small=False, scale=1.0, colour=None):
    """The letter, scaled around the centre, in its colours or in one colour."""
    body = inner("glyph-small.svg" if small else "glyph.svg")
    if colour:
        body = re.sub(r'(fill|stroke)="#[0-9a-f]+"', rf'\1="{colour}"', body)
    if scale == 1.0:
        return body
    shift = 256 * (1 - scale)
    return f'<g transform="translate({shift:g} {shift:g}) scale({scale:g})">{body}</g>'


def tile(small=False, radius=116):
    return f'<rect width="512" height="512" rx="{radius}" fill="{BLUE}"/>' + glyph(small)


def padded(small=False):
    """The tile with the margin that macOS and old Android launchers expect."""
    return f'<g transform="translate(50 50) scale({412 / 512:g})">{tile(small)}</g>'


def lockup(ink):
    word = inner("wordmark.svg").replace(INK, ink)
    width = 236 + width_of("wordmark.svg")
    return svg(f'<g transform="scale({200 / 512:g})">{tile()}</g>'
               f'<g transform="translate(236 0)">{word}</g>', width, 200)


def centred(width, height, scale, ink, background):
    """The mark with the name on a filled area."""
    full = 236 + width_of("wordmark.svg")
    left, top = (width - full * scale) / 2, (height - 200 * scale) / 2
    body = re.search(r"<svg[^>]*>(.*)</svg>", lockup(ink), re.S).group(1)
    return svg(f'<rect width="{width}" height="{height}" fill="{background}"/>'
               f'<g transform="translate({left:g} {top:g}) scale({scale:g})">{body}</g>',
               width, height)


def rasterise(jobs):
    """Draw all (svg, width, height) with one start of the browser. Returns RGBA bytes."""
    chrome = os.environ.get("CHROME") or next(
        (p for p in map(shutil.which, ("google-chrome", "chromium", "chromium-browser")) if p),
        MAC_CHROME)
    page = """<!DOCTYPE html><pre id="out"></pre><script>
const jobs = %s;
(async () => {
  const all = [];
  for (const [source, width, height] of jobs) {
    const image = new Image();
    image.src = "data:image/svg+xml;base64," + source;
    await image.decode();
    const canvas = new OffscreenCanvas(width, height);
    const context = canvas.getContext("2d");
    context.drawImage(image, 0, 0, width, height);
    const data = context.getImageData(0, 0, width, height).data;
    let text = "";
    for (let i = 0; i < data.length; i += 32768)
      text += String.fromCharCode(...data.subarray(i, i + 32768));
    all.push(btoa(text));
  }
  document.getElementById("out").textContent = all.join(" ") + " end";
})();
</script>""" % json.dumps([[base64.b64encode(s.encode()).decode(), w, h] for s, w, h in jobs])
    with tempfile.TemporaryDirectory() as folder:
        path = Path(folder) / "page.html"
        path.write_text(page, encoding="utf-8")
        result = subprocess.run(
            [chrome, "--headless=new", "--disable-gpu", f"--user-data-dir={folder}/profile",
             "--virtual-time-budget=60000", "--dump-dom", path.as_uri()],
            check=True, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, timeout=120)
    parts = re.search(rb'<pre id="out">([^<]*)</pre>', result.stdout).group(1).split()
    if len(parts) != len(jobs) + 1 or parts[-1] != b"end":
        raise SystemExit("The browser did not draw every picture.")
    pictures = [base64.b64decode(part) for part in parts[:-1]]
    for picture, (_, width, height) in zip(pictures, jobs):
        if len(picture) != width * height * 4:
            raise SystemExit("A picture has the wrong size.")
    return pictures


def png(pixels, width, height, alpha=True):
    channels = 4 if alpha else 3
    if not alpha:
        pixels = b"".join(pixels[i:i + 3] for i in range(0, len(pixels), 4))
    row = width * channels
    raw = b"".join(b"\0" + pixels[y * row:(y + 1) * row] for y in range(height))

    def chunk(name, data):
        return (struct.pack(">I", len(data)) + name + data
                + struct.pack(">I", zlib.crc32(name + data)))
    header = struct.pack(">IIBBBBB", width, height, 8, 6 if alpha else 2, 0, 0, 0)
    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", header)
            + chunk(b"IDAT", zlib.compress(raw, 9)) + chunk(b"IEND", b""))


def bitmap(pixels, size):
    """A 32-bit bitmap for an ICO file: rows from the bottom, and an empty mask."""
    rows = []
    for y in reversed(range(size)):
        line = bytearray(pixels[y * size * 4:(y + 1) * size * 4])
        line[0::4], line[2::4] = line[2::4], line[0::4]
        rows.append(bytes(line))
    mask = b"\0" * ((size + 31) // 32 * 4 * size)
    header = struct.pack("<IiiHHIIiiII", 40, size, size * 2, 1, 32, 0, 0, 0, 0, 0, 0)
    return header + b"".join(rows) + mask


def ico(pictures):
    entries, body, offset = b"", b"", 6 + 16 * len(pictures)
    for size, pixels in pictures:
        data = png(pixels, size, size) if size == 256 else bitmap(pixels, size)
        entries += struct.pack("<BBBBHHII", size % 256, size % 256, 0, 0, 1, 32,
                               len(data), offset + len(body))
        body += data
    return struct.pack("<HHH", 0, 1, len(pictures)) + entries + body


def icns(pictures):
    body = b"".join(name.encode() + struct.pack(">I", len(data) + 8) + data
                    for name, data in pictures)
    return b"icns" + struct.pack(">I", len(body) + 8) + body


def main():
    jobs, writers = [], []

    def draw(source, width, height, write):
        jobs.append((source, width, height))
        writers.append(write)

    def picture(path, source, width, height=None, alpha=True):
        height = height or width
        draw(source, width, height,
             lambda pixels: path.write_bytes(png(pixels, width, height, alpha)))

    res = ROOT / "res"
    # Vector files. The app shows assets/icon.svg at 16 and 30 pixels.
    (res / "logo.svg").write_text(svg(tile()), encoding="utf-8")
    (res / "scalable.svg").write_text(svg(tile()), encoding="utf-8")
    (ROOT / "flutter/assets/icon.svg").write_text(svg(tile(True)), encoding="utf-8")
    (res / "proteodesk-banner.svg").write_text(lockup(INK), encoding="utf-8")
    (res / "proteodesk-banner-dark.svg").write_text(lockup(WHITE), encoding="utf-8")
    (res / "logo-header.svg").write_text(
        centred(1280, 370, 0.7, INK, "#f3f6f9"), encoding="utf-8")

    # Desktop.
    for name, size in (("32x32", 32), ("64x64", 64), ("128x128", 128),
                       ("128x128@2x", 256), ("icon", 1024)):
        picture(res / f"{name}.png", svg(tile(size <= SMALL)), size)
    picture(res / "mac-icon.png", svg(padded()), 1024)
    # The menu bar of macOS uses only the opacity.
    picture(res / "mac-tray-dark-x2.png", svg(glyph(True, 1.3, "#000")), 60)
    picture(res / "mac-tray-light-x2.png", svg(glyph(True, 1.5, WHITE)), 48)
    icons = {}
    for size in ICO_SIZES:
        draw(svg(tile(size <= SMALL)), size, size,
             lambda pixels, size=size: icons.__setitem__(size, pixels))
    draw(svg(tile(True)), 32, 32,
         lambda pixels: (res / "tray-icon.ico").write_bytes(ico([(32, pixels)])))
    mac = {}
    for size in sorted(set(ICNS.values())):
        draw(svg(padded(size == ICNS["ic11"])), size, size,
             lambda pixels, size=size: mac.__setitem__(size, png(pixels, size, size)))

    # Android. The foreground stays in the inner circle that every launcher shows.
    for density, factor in DENSITIES.items():
        folder = ANDROID / f"mipmap-{density}"
        launcher = round(48 * factor)
        picture(folder / "ic_launcher.png", svg(padded()), launcher)
        picture(folder / "ic_launcher_round.png",
                svg(f'<circle cx="256" cy="256" r="236" fill="{BLUE}"/>{glyph(False, 0.8)}'),
                launcher)
        picture(folder / "ic_launcher_foreground.png", svg(glyph(False, 0.7)),
                round(108 * factor))
        picture(folder / "ic_stat_logo.png", svg(glyph(True, 1.4, WHITE)), round(24 * factor))
    colours = ANDROID / "values/ic_launcher_background.xml"
    colours.write_text(re.sub(r'(ic_launcher_background">)#[0-9a-fA-F]+', rf"\g<1>{BLUE}",
                              colours.read_text(encoding="utf-8")), encoding="utf-8")
    picture(ROOT / "fastlane/metadata/android/en-US/images/icon.png", svg(tile()), 256)

    # iOS rounds the corners itself and allows no transparency.
    for path in sorted(IOS.glob("Icon-App-*.png")):
        points, factor = re.fullmatch(r"Icon-App-([\d.]+)x[\d.]+@(\d)x", path.stem).groups()
        size = round(float(points) * int(factor))
        picture(path, svg(tile(size <= SMALL, 0)), size, alpha=False)

    # The picture that GitHub shows for a shared link.
    picture(BRAND / "social-preview.png", centred(1280, 640, 0.8, WHITE, "#0b1622"),
            1280, 640, alpha=False)

    # The two pictures inside src/ui.rs: first macOS, then the others.
    embedded = []
    for source in (padded(), tile()):
        draw(svg(source), 128, 128, lambda pixels: embedded.append(
            base64.b64encode(png(pixels, 128, 128)).decode()))

    for write, pixels in zip(writers, rasterise(jobs)):
        write(pixels)

    icon = ico(sorted(icons.items()))
    (res / "icon.ico").write_bytes(icon)
    (ROOT / "flutter/windows/runner/resources/app_icon.ico").write_bytes(icon)
    (ROOT / "flutter/macos/Runner/AppIcon.icns").write_bytes(
        icns([(name, mac[size]) for name, size in ICNS.items()]))

    code = ROOT / "src/ui.rs"
    text = code.read_bytes().decode("utf-8")
    text, count = re.subn(r"(data:image/png;base64,)[A-Za-z0-9+/=]+",
                          lambda match: match.group(1) + embedded.pop(0), text)
    if count != 2:
        raise SystemExit(f"src/ui.rs has {count} pictures instead of 2.")
    code.write_bytes(text.encode("utf-8"))
    print(f"{len(jobs)} pictures drawn.")


if __name__ == "__main__":
    main()
