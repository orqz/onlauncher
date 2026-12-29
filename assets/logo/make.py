"""Draws the logo and writes what the app needs of it. Needs rsvg-convert, numpy and Pillow.

cat.png holds distances to the edges of flat shapes, so that the shader can move them and draw them sharp at any size.
Left: fur, inside of the ears, closed eyes, mouth. Right: controller, its buttons.
icon.png is for the window, and icon.ico for the program in Windows.
"""
import io, os, subprocess
import numpy as np
from PIL import Image

os.chdir(os.path.dirname(os.path.abspath(__file__)))
FUR, ORANGE, DARK, TILE = "#fff6ea", "#ff6a3d", "#3a1420", "#2a0f18"
# The same numbers are in src/logo/cat.wesl.
FROM, SPAN, REACH = -10, 420, 8
TEXELS, FINE = 384, 4

line = 'fill="none" stroke-linecap="round" stroke-linejoin="round"'
fur = lambda c: (f'<path d="M128 140L112 54Q111 38 125 46L186 92Z M272 140L288 54Q289 38 275 46L214 92Z" fill="{c}" stroke="{c}" stroke-width="14" stroke-linejoin="round"/>'
                 f'<path d="M92 200C84 130 130 76 200 76S316 130 308 200C308 262 262 270 200 270S92 262 92 200Z" fill="{c}"/>')
ears = lambda c: f'<path d="M132 92L126 66L152 84Z M268 92L274 66L248 84Z" fill="{c}" stroke="{c}" stroke-width="8" stroke-linejoin="round"/>'
eyes = lambda c: f'<path d="M124 156C127.3 125 164.7 125 168 156M232 156C235.3 125 272.7 125 276 156" stroke="{c}" stroke-width="11" {line}/>'
mouth = lambda c: f'<path d="M182 166Q191 181 200 167Q209 181 218 166" stroke="{c}" stroke-width="8" {line}/>'
pad = lambda c: f'<path transform="translate(0 60)" d="M130 140H270C320 140 345 190 355 250C363 300 350 338 318 338C290 338 280 300 255 287H145C120 300 110 338 82 338C50 338 37 300 45 250C55 190 80 140 130 140Z" fill="{c}"/>'
buttons = lambda c: f'<path d="M111 262H149M130 243V281" stroke="{c}" stroke-width="15" {line}/><circle cx="256" cy="274" r="11" fill="{c}"/><circle cx="282" cy="250" r="11" fill="{c}"/>'
paws = lambda c, wide: "".join(f'<ellipse cx="{x}" cy="206" rx="{35 + wide}" ry="{28 + wide}" fill="{c}"/>' for x in (84, 316))


def draw(shapes, box, size):
    svg = f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="{box}" width="{size}" height="{size}">{shapes}</svg>'
    png = subprocess.run(["rsvg-convert"], input=svg.encode(), capture_output=True, check=True).stdout
    return Image.open(io.BytesIO(png)).convert("RGBA")


def distances(shape):
    """0.5 is the edge, more is inside, and 0 and 1 are REACH units away."""
    size = TEXELS * FINE
    seen = np.asarray(draw(shape("#fff"), f"{FROM} {FROM} {SPAN} {SPAN}", size))[:, :, 3] / 255.0
    points = []
    for along in (0, 1):
        a, b = (seen[:-1], seen[1:]) if along == 0 else (seen[:, :-1], seen[:, 1:])
        y, x = np.nonzero((a >= 0.5) != (b >= 0.5))
        part = (0.5 - a[y, x]) / (b[y, x] - a[y, x])
        points.append(np.stack([y + (part if along == 0 else 0), x + (part if along == 1 else 0)], 1))
    edge = np.concatenate(points).astype(np.float32) + 0.5
    middles = (np.arange(TEXELS, dtype=np.float32) + 0.5) * FINE
    far = np.zeros((TEXELS, TEXELS), np.float32)
    for row, y in enumerate(middles):
        near = edge[np.abs(edge[:, 0] - y) < (REACH + 2) * size / SPAN]
        if len(near):
            far[row] = np.sqrt(((near[:, 0] - y) ** 2 + (near[:, 1] - middles[:, None]) ** 2).min(1))
        else:
            far[row] = size
    inside = seen[FINE // 2 :: FINE, FINE // 2 :: FINE] >= 0.5
    units = np.where(inside, far, -far) * SPAN / size
    return np.clip((units / REACH + 1) / 2 * 255 + 0.5, 0, 255).astype(np.uint8)


nothing = np.zeros((TEXELS, TEXELS), np.uint8)
left = np.stack([distances(shape) for shape in (fur, ears, eyes, mouth)], 2)
right = np.stack([distances(pad), distances(buttons), nothing, nothing], 2)
Image.fromarray(np.concatenate([left, right], 1), "RGBA").save("cat.png", optimize=True)

hole = f'<mask id="m"><rect x="-60" y="-60" width="520" height="520" fill="#fff"/>{paws("#000", 5)}</mask>'
cat = (f'{hole}<g transform="rotate(-6 200 200)"><g mask="url(#m)">{fur(FUR)}{ears(ORANGE)}{eyes(DARK)}{mouth(DARK)}'
       f'{pad(ORANGE)}{buttons(FUR)}</g>{paws(FUR, -5)}</g>')
tile = f'<rect x="-40" y="-40" width="480" height="480" rx="108" fill="{TILE}"/>'
draw(tile + cat, "-40 -40 480 480", 128).save("icon.png", optimize=True)
sizes = [16, 20, 24, 32, 40, 48, 64, 128, 256]
icons = [draw(tile + cat, "-40 -40 480 480", size) for size in sizes]
icons[-1].save("icon.ico", sizes=[(size, size) for size in sizes], append_images=icons[:-1])
