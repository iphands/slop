#!/usr/bin/env python3
"""Plan 03 T5: paired review packet v2 for Kess in
model_scratch/plane-demo/kess/review/.

- paired_closeups.png: Blender 2048 head closeup beside the in-engine
  (--closeup, lavapipe) full-body closeup. Framings are NOT matched
  transforms: the pair is a read-agreement check, not a pixel diff.
- paired_distance.png: Blender 512 front beside the in-engine mirror
  view (lavapipe, --z -5). Same read-agreement caveat.
- atlas_contact_sheet.png: albedo + normal atlas extracted from
  games/plane-demo/assets/kess.pdm (displayed upright: the file stores
  row 0 = v=0 bottom, PNG is top-first, so both are flipped here) beside
  the kess_ao.png diagnostic. The engine is orientation-agnostic
  (UVs compensate); the flip is purely for human comparison. The normal
  atlas shows RGB (tangent space); roughness lives in its alpha.
- studio_strip.png: front / threequarter / side / back at 512, with a
  tris caption read from the PDM1 header.

PIL only; dev tool, not a build dep. Exits 1 naming any missing input.
Run: PYTHONDONTWRITEBYTECODE=1 python3 tools/blender/make_review_packet.py
"""
import os
import struct
import sys

from PIL import Image, ImageDraw, ImageFont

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


def _upright_rgba(data, w, h):
    img = Image.frombytes("RGBA", (w, h), data)
    img = img.transpose(Image.FLIP_TOP_BOTTOM)  # file row 0 = v=0 bottom
    return img


def read_pdm(path):
    """Return (albedo, normal|None, tris, w, h, version) from a PDM1 file."""
    if not os.path.isfile(path):
        fail(f"missing {path}")
    with open(path, "rb") as f:
        data = f.read()
    if len(data) < 24:
        fail(f"{path}: smaller than the 24-byte header")
    magic, version, vc, ic, w, h = struct.unpack_from("<4sIIIII", data, 0)
    if magic != b"PDM1":
        fail(f"{path}: bad magic {magic!r}, not PDM1")
    if version not in (1, 2):
        fail(f"{path}: version {version}, want 1 or 2")
    expected = 24 + vc * 32 + ic * 4 + w * h * 4
    if version == 2:
        expected += w * h * 4  # trailing normal atlas, same dims
    if len(data) != expected:
        fail(f"{path}: {len(data)} bytes, header implies {expected}")
    off = 24 + vc * 32 + ic * 4
    albedo = _upright_rgba(data[off:off + w * h * 4], w, h)
    flat = Image.new("RGB", (w, h), (128, 128, 128))
    flat.paste(albedo, mask=albedo.split()[3])
    normal = None
    if version == 2:
        normal = _upright_rgba(data[off + w * h * 4:], w, h).convert("RGB")
    return flat, normal, ic // 3, w, h, version


def main():
    os.makedirs(OUT, exist_ok=True)

    paired = side_by_side([
        label_bar(resize_height(load(os.path.join(BASE, "render_closeup_head.png")),
                                640),
                  "Blender head closeup (2048)"),
        label_bar(resize_height(load(os.path.join(BASE, "plane-t4-closeup-head.png")),
                                640),
                  "In-engine --closeup-head (lavapipe)"),
    ])
    out = os.path.join(OUT, "paired_closeups.png")
    paired.save(out)
    print(f"WROTE {out}")

    paired = side_by_side([
        label_bar(resize_height(load(os.path.join(BASE, "render_front.png")),
                                512),
                  "Blender front (512)"),
        label_bar(resize_height(load(os.path.join(BASE, "plane-t4.png")),
                                512),
                  "In-engine mirror view (lavapipe, --z -5)"),
    ])
    out = os.path.join(OUT, "paired_distance.png")
    paired.save(out)
    print(f"WROTE {out}")

    albedo, normal, tris, w, h, version = read_pdm(PDM)
    panels = [
        label_bar(resize_height(albedo, 512),
                  f"Albedo {w}x{h} (from kess.pdm v{version}, {tris} tris)"),
    ]
    if normal is not None:
        panels.append(label_bar(resize_height(normal, 512),
                                f"Normal atlas {w}x{h} (roughness in alpha)"))
    panels.append(label_bar(resize_height(load(os.path.join(BASE, "kess_ao.png")),
                                          512),
                            "AO diagnostic (kess_ao.png)"))
    sheet = side_by_side(panels)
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
