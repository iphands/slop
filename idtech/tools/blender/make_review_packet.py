#!/usr/bin/env python3
"""Plan 02 T6: paired review packet for Kess in
model_scratch/plane-demo/kess/review/.

- paired_closeups.png: Blender 1024 head closeup beside the in-engine
  (lavapipe) mirror crop. Framings are NOT matched transforms: the
  mirror camera is fixed in main.cpp; the pair is a read-agreement
  check, not a pixel diff.
- studio_strip.png: front / threequarter / side / back at 512, with a
  tris caption read from the PDM1 header.
- atlas_contact_sheet.png: painted atlas extracted from
  games/plane-demo/assets/kess.pdm (displayed upright: the file stores
  row 0 = v=0 bottom, PNG is top-first, so it is flipped here) beside
  the kess_ao.png diagnostic. The engine is orientation-agnostic
  (UVs compensate); the flip is purely for human comparison.

PIL only; dev tool, not a build dep. Exits 1 naming any missing input.
Run: PYTHONDONTWRITEBYTECODE=1 python3 tools/blender/make_review_packet.py
"""
import os
import struct
import sys

from PIL import Image, ImageDraw, ImageFont, ImageOps

BASE = "model_scratch/plane-demo/kess"
PDM = "games/plane-demo/assets/kess.pdm"
OUT = os.path.join(BASE, "review")
LABEL_H = 36
BG = (20, 20, 20)


def fail(msg):
    print(f"FAIL: {msg}", file=sys.stderr)
    sys.exit(1)


def load(path):
    if not os.path.isfile(path):
        fail(f"missing {path}")
    return Image.open(path).convert("RGB")


def font(size=20):
    try:
        return ImageFont.load_default(size=size)
    except TypeError:  # Pillow < 10.1
        return ImageFont.load_default()


def label_bar(img, text):
    bar = Image.new("RGB", (img.width, LABEL_H), (30, 30, 30))
    ImageDraw.Draw(bar).text((8, 8), text, fill=(240, 240, 240),
                             font=font())
    out = Image.new("RGB", (img.width, img.height + LABEL_H), BG)
    out.paste(bar, (0, 0))
    out.paste(img, (0, LABEL_H))
    return out


def side_by_side(images, gap=8):
    h = max(im.height for im in images)
    sheet = Image.new("RGB", (sum(im.width for im in images)
                              + gap * (len(images) - 1), h), BG)
    x = 0
    for im in images:
        sheet.paste(im, (x, 0))
        x += im.width + gap
    return sheet


def resize_height(img, h):
    return img.resize((max(1, round(img.width * h / img.height)), h),
                      Image.LANCZOS)


def read_pdm_atlas(path):
    if not os.path.isfile(path):
        fail(f"missing {path}")
    with open(path, "rb") as f:
        data = f.read()
    if len(data) < 24:
        fail(f"{path}: smaller than the 24-byte header")
    magic, version, vc, ic, w, h = struct.unpack_from("<4sIIIII", data, 0)
    if magic != b"PDM1":
        fail(f"{path}: bad magic {magic!r}, not PDM1")
    if version != 1:
        fail(f"{path}: version {version}, want 1")
    expected = 24 + vc * 32 + ic * 4 + w * h * 4
    if len(data) != expected:
        fail(f"{path}: {len(data)} bytes, header implies {expected}")
    off = 24 + vc * 32 + ic * 4
    img = Image.frombytes("RGBA", (w, h), data[off:])
    # File row 0 = v=0 (bottom); PNG is top-first -> flip to display
    # upright, matching kess_ao.png and the Blender UV editor.
    img = img.transpose(Image.FLIP_TOP_BOTTOM)
    flat = Image.new("RGB", (w, h), (128, 128, 128))
    flat.paste(img, mask=img.split()[3])
    return flat, ic // 3, w, h


def main():
    os.makedirs(OUT, exist_ok=True)

    head = load(os.path.join(BASE, "render_closeup_head.png"))
    crop = load(os.path.join(BASE, "render_ingame_crop.png"))
    paired = side_by_side([
        label_bar(resize_height(head, 640), "Blender head closeup (1024)"),
        label_bar(resize_height(crop, 640), "In-engine mirror crop (lavapipe)"),
    ])
    out = os.path.join(OUT, "paired_closeups.png")
    paired.save(out)
    print(f"WROTE {out}")

    atlas, tris, w, h = read_pdm_atlas(PDM)
    ao = load(os.path.join(BASE, "kess_ao.png"))
    sheet = side_by_side([
        label_bar(resize_height(atlas, 512),
                  f"Painted atlas {w}x{h} (from kess.pdm, {tris} tris)"),
        label_bar(resize_height(ao, 512), "AO diagnostic (kess_ao.png)"),
    ])
    out = os.path.join(OUT, "atlas_contact_sheet.png")
    sheet.save(out)
    print(f"WROTE {out}")

    strip = side_by_side([
        label_bar(resize_height(load(os.path.join(BASE, f"render_{v}.png")),
                                384),
                  f"Blender {v} (512)")
        for v in ("front", "threequarter", "side", "back")
    ])
    out = os.path.join(OUT, "studio_strip.png")
    strip.save(out)
    print(f"WROTE {out}")


if __name__ == "__main__":
    main()
