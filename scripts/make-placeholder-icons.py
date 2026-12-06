#!/usr/bin/env python3
"""Generates the placeholder app icons and Top Shelf images for the Apple app.

Usage: scripts/make-placeholder-icons.py

Writes clients/apple/QuickAV/Assets.xcassets from scratch: the images and every
Contents.json. The artwork is deliberately plain (a blue gradient with a white play
triangle) and only exists so the app has an icon until real artwork is made; replace
the generated files then and delete this script.

The catalog contains:
- AppIcon.appiconset: one 1024 px full-bleed icon for iOS/iPadOS (no alpha, the system
  masks the corners) and the ten macOS sizes (rounded square with a transparent margin,
  as macOS does not mask icons).
- "App Icon & Top Shelf Image.brandassets" for tvOS: the layered icon (back layer with
  the gradient, front layer with the triangle, so the parallax effect works) at
  400x240 @1x/@2x, the 1280x768 App Store icon, and the Top Shelf images (1920x720 and
  2320x720 wide, @1x/@2x). The Top Shelf images are what tvOS shows when the app is in
  the top row and has no Top Shelf extension.

Only the standard library is used (zlib for PNG compression), so it runs anywhere.
"""

import json
import shutil
import struct
import zlib
from pathlib import Path

# The asset catalog this script owns; it is deleted and rebuilt on every run.
CATALOG = Path(__file__).resolve().parent.parent / "clients/apple/QuickAV/Assets.xcassets"

# Gradient colors, top to bottom (RGB).
TOP = (40, 64, 160)
BOTTOM = (16, 150, 190)

# The "info" block Xcode writes into every Contents.json.
INFO = {"author": "xcode", "version": 1}


def png(path, width, height, rows, alpha):
    """Writes a PNG file.

    rows yields one bytes object per row with 3 (RGB) or 4 (RGBA) bytes per pixel.
    """
    raw = bytearray()
    for row in rows:
        raw.append(0)  # Filter type "none" for every row.
        raw += row
    color_type = 6 if alpha else 2

    def chunk(kind, data):
        """Encodes one PNG chunk: length, type, data and CRC."""
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))

    header = struct.pack(">IIBBBBB", width, height, 8, color_type, 0, 0, 0)
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", header)
        + chunk(b"IDAT", zlib.compress(bytes(raw), 9))
        + chunk(b"IEND", b"")
    )


def gradient_color(y, height):
    """The background color of row y."""
    t = y / max(height - 1, 1)
    return tuple(round(a + (b - a) * t) for a, b in zip(TOP, BOTTOM))


def triangle_span(y, cx, cy, size):
    """The horizontal extent of the play triangle in row y, or None if the row misses it.

    The triangle points right, is size pixels tall and is centered on (cx, cy) by its
    bounding box. Returns (left, right) as floats so the right edge can be anti-aliased.
    """
    half = size / 2
    width = size * 0.866  # Equilateral: width = height * sqrt(3) / 2.
    distance = abs(y + 0.5 - cy)
    if distance >= half:
        return None
    left = cx - width / 2
    return left, left + width * (1 - distance / half)


def blend(under, over, coverage):
    """Mixes two RGB colors; coverage is the share of over (0...1)."""
    return tuple(round(u + (o - u) * coverage) for u, o in zip(under, over))


def render(width, height, *, background=True, triangle=None, alpha=True, rounded=None):
    """Renders one image and returns its rows.

    background: fill with the gradient (otherwise transparent).
    triangle: (cx, cy, size) of the white play triangle, or None.
    alpha: emit RGBA rows (otherwise RGB, which requires background).
    rounded: (inset, radius) to clip everything to a rounded square for macOS.
    """
    white = (255, 255, 255)
    rows = []
    for y in range(height):
        base = gradient_color(y, height) if background else None
        pixels = [base] * width
        cover = [1.0 if background else 0.0] * width

        if triangle is not None:
            span = triangle_span(y, *triangle)
            if span is not None:
                left, right = span
                start, end = max(int(left), 0), min(int(right), width - 1)
                for x in range(start, end + 1):
                    # Full coverage inside, the fractional part on the slanted edge.
                    c = min(max(right - x, 0.0), 1.0)
                    if background:
                        pixels[x] = blend(pixels[x], white, c)
                    else:
                        pixels[x], cover[x] = white, c

        if rounded is not None:
            inset, radius = rounded
            for x in range(width):
                cover[x] *= rounded_coverage(x, y, width, height, inset, radius)

        row = bytearray()
        for x in range(width):
            color = pixels[x] or white
            row += bytes(color)
            if alpha:
                row.append(round(cover[x] * 255))
        rows.append(bytes(row))
    return rows


def rounded_coverage(x, y, width, height, inset, radius):
    """How much of pixel (x, y) lies inside the inset rounded square (0...1)."""
    px, py = x + 0.5, y + 0.5
    left, top = inset, inset
    right, bottom = width - inset, height - inset
    if px < left - 0.5 or px > right + 0.5 or py < top - 0.5 or py > bottom + 0.5:
        return 0.0
    # Distance outside the rounded corner, if the pixel is in a corner region.
    cx = min(max(px, left + radius), right - radius)
    cy = min(max(py, top + radius), bottom - radius)
    distance = ((px - cx) ** 2 + (py - cy) ** 2) ** 0.5 - radius
    edge = min(px - left, right - px, py - top, bottom - py)
    return min(max(0.5 - max(distance, -edge), 0.0), 1.0)


def contents(path, data):
    """Writes a Contents.json file in Xcode's formatting."""
    path.mkdir(parents=True, exist_ok=True)
    (path / "Contents.json").write_text(json.dumps({**data, "info": INFO}, indent=2) + "\n")


def app_icon():
    """The iOS/iPadOS and macOS icon set."""
    folder = CATALOG / "AppIcon.appiconset"
    images = []

    size = 1024
    png(folder / "ios-1024.png", size, size,
        render(size, size, triangle=(size * 0.53, size / 2, size * 0.42), alpha=False), alpha=False)
    images.append({"filename": "ios-1024.png", "idiom": "universal", "platform": "ios", "size": "1024x1024"})

    for points in (16, 32, 128, 256, 512):
        for scale in (1, 2):
            pixels = points * scale
            # Apple's macOS grid: an 824/1024 rounded square with a 185/1024 corner radius.
            inset = pixels * 100 / 1024
            radius = pixels * 185 / 1024
            name = f"mac-{points}@{scale}x.png"
            png(folder / name, pixels, pixels,
                render(pixels, pixels, triangle=(pixels * 0.53, pixels / 2, pixels * 0.34),
                       rounded=(inset, radius)), alpha=True)
            images.append({"filename": name, "idiom": "mac", "scale": f"{scale}x", "size": f"{points}x{points}"})

    contents(folder, {"images": images})


def image_stack(folder, width, height, scales):
    """A tvOS layered icon: a gradient back layer and a front layer with the triangle."""
    layers = {
        "Front": {"background": False, "triangle": True},
        "Back": {"background": True, "triangle": False},
    }
    for layer, options in layers.items():
        imageset = folder / f"{layer}.imagestacklayer" / "Content.imageset"
        images = []
        for scale in scales:
            w, h = width * scale, height * scale
            name = f"{layer.lower()}@{scale}x.png"
            triangle = (w * 0.52, h / 2, h * 0.45) if options["triangle"] else None
            png(imageset / name, w, h, render(w, h, background=options["background"], triangle=triangle),
                alpha=True)
            images.append({"filename": name, "idiom": "tv", "scale": f"{scale}x"})
        contents(imageset, {"images": images})
        contents(folder / f"{layer}.imagestacklayer", {})
    contents(folder, {"layers": [{"filename": f"{layer}.imagestacklayer"} for layer in layers]})


def top_shelf(folder, width, height):
    """A Top Shelf image: the gradient with the triangle on the left."""
    images = []
    for scale in (1, 2):
        w, h = width * scale, height * scale
        name = f"top-shelf@{scale}x.png"
        png(folder / name, w, h, render(w, h, triangle=(h * 0.9, h / 2, h * 0.4), alpha=False), alpha=False)
        images.append({"filename": name, "idiom": "tv", "scale": f"{scale}x"})
    contents(folder, {"images": images})


def tv_brand_assets():
    """The tvOS "App Icon & Top Shelf Image" brand assets."""
    folder = CATALOG / "App Icon & Top Shelf Image.brandassets"
    image_stack(folder / "App Icon.imagestack", 400, 240, (1, 2))
    image_stack(folder / "App Icon - App Store.imagestack", 1280, 768, (1,))
    top_shelf(folder / "Top Shelf Image.imageset", 1920, 720)
    top_shelf(folder / "Top Shelf Image Wide.imageset", 2320, 720)
    contents(folder, {"assets": [
        {"filename": "App Icon - App Store.imagestack", "idiom": "tv", "role": "primary-app-icon", "size": "1280x768"},
        {"filename": "App Icon.imagestack", "idiom": "tv", "role": "primary-app-icon", "size": "400x240"},
        {"filename": "Top Shelf Image Wide.imageset", "idiom": "tv", "role": "top-shelf-image-wide", "size": "2320x720"},
        {"filename": "Top Shelf Image.imageset", "idiom": "tv", "role": "top-shelf-image", "size": "1920x720"},
    ]})


def main():
    """Rebuilds the whole catalog."""
    if CATALOG.exists():
        shutil.rmtree(CATALOG)
    contents(CATALOG, {})
    app_icon()
    tv_brand_assets()
    print(f"wrote {CATALOG}")


if __name__ == "__main__":
    main()
