#!/usr/bin/env python3
"""Convert the BandAuth logo into the o65m launcher icon resource.

Output format matches the reference modules (sleep-h4-o65m /
breath-h4-o65m / pressure-h4-o65m `*_launcher.bin`): LVGL v9 binary
image, 128x128, color format I8 (0x0A) -- a 256-entry BGRA8888
palette followed by one index byte per pixel, stride = width.
Index 0 is fully transparent (the reference icons use it for the
corners).

The source logo is a circle on a white background, so the corners
are made transparent with a circular mask (supersampled for
anti-aliasing, white un-blended at the rim) before quantization.

Usage:
    python3 tools/make_launcher_icon.py <source-image> \
        [output=resources/bandauth_launcher.bin]

Requires Pillow.
"""

import struct
import sys

from PIL import Image, ImageDraw

SIZE = 128
SUPERSAMPLE = 4
LVGL_MAGIC = 0x19
LV_COLOR_FORMAT_I8 = 0x0A


def circular_rgba(src: Image.Image) -> Image.Image:
    """Resize to SIZE, cut the white corners with a circular mask."""
    big = SIZE * SUPERSAMPLE
    img = src.convert("RGB").resize((big, big), Image.LANCZOS)
    mask = Image.new("L", (big, big), 0)
    ImageDraw.Draw(mask).ellipse((0, 0, big - 1, big - 1), fill=255)
    # Un-blend the white background at the rim: observed = fg*a + 255*(1-a)
    px = img.load()
    mk = mask.load()
    out = Image.new("RGBA", (big, big))
    op = out.load()
    for y in range(big):
        for x in range(big):
            a = mk[x, y]
            if a == 0:
                op[x, y] = (0, 0, 0, 0)
            elif a == 255:
                r, g, b = px[x, y]
                op[x, y] = (r, g, b, 255)
            else:
                r, g, b = px[x, y]
                f = a / 255.0
                op[x, y] = (
                    max(0, min(255, round((r - 255 * (1 - f)) / f))),
                    max(0, min(255, round((g - 255 * (1 - f)) / f))),
                    max(0, min(255, round((b - 255 * (1 - f)) / f))),
                    a,
                )
    return out.resize((SIZE, SIZE), Image.LANCZOS)


def to_i8(img: Image.Image) -> bytes:
    """Quantize RGBA to a 256-entry palette; index 0 = transparent."""
    # Reserve index 0 for fully transparent pixels: quantize the rest
    # to 255 colors, then shift indices by one.
    alpha = img.getchannel("A")
    q = img.quantize(colors=255, method=Image.Quantize.FASTOCTREE)
    palette = q.getpalette()  # RGB triples, may be short
    pal_rgba = []
    # FASTOCTREE on RGBA drops alpha from the palette; recover each
    # entry's alpha as the mean alpha of pixels using it.
    idx = list(q.getdata())
    a_data = list(alpha.getdata())
    sums = {}
    counts = {}
    for i, a in zip(idx, a_data):
        sums[i] = sums.get(i, 0) + a
        counts[i] = counts.get(i, 0) + 1
    for i in range(255):
        r, g, b = palette[i * 3 : i * 3 + 3]
        a = round(sums[i] / counts[i]) if i in counts else 0
        pal_rgba.append((r, g, b, a))
    # Pixels that are fully transparent must land on index 0.
    out_idx = bytes(0 if a == 0 else i + 1 for i, a in zip(idx, a_data))
    header = struct.pack(
        "<BBHHHHH", LVGL_MAGIC, LV_COLOR_FORMAT_I8, 0, SIZE, SIZE, SIZE, 0
    )
    pal = bytearray()
    pal += bytes((0, 0, 0, 0))  # index 0: transparent
    for r, g, b, a in pal_rgba:
        pal += bytes((b, g, r, a))  # BGRA8888
    assert len(pal) == 256 * 4
    return header + bytes(pal) + out_idx


def main() -> int:
    if len(sys.argv) < 2:
        print(__doc__)
        return 2
    src = Image.open(sys.argv[1])
    out_path = sys.argv[2] if len(sys.argv) > 2 else "resources/bandauth_launcher.bin"
    data = to_i8(circular_rgba(src))
    with open(out_path, "wb") as f:
        f.write(data)
    print(f"wrote {out_path}: {len(data)} bytes")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
