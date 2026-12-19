#!/usr/bin/env python3
"""Plan 01 T5: grid the three prototype characters into a contact sheet,
and (with --winner-sheet) a rough-vs-refined pair into winner-sheet.png.

Default: rows = front / threequarter / inscene, columns = kess, sable,
ferryman, all at identical size. PIL only; dev tool, not a build dep.

Usage:
  python3 tools/blender/make_contact_sheet.py [--winner-sheet]
"""
import argparse
import os
import sys

from PIL import Image

BASE = "model_scratch/plane-demo"
CHARACTERS = ["kess", "sable", "ferryman"]
VIEWS = ["front", "threequarter", "inscene"]


def load(path, size):
    if not os.path.isfile(path):
        print(f"FAIL: missing {path}", file=sys.stderr)
        sys.exit(1)
    return Image.open(path).convert("RGB").resize(size, Image.LANCZOS)


def main():
    p = argparse.ArgumentParser()
    p.add_argument("--winner-sheet", action="store_true")
    args = p.parse_args()

    if args.winner_sheet:
        # Rough = durable T8 shot; refined = current headless shot.
        rough = os.path.join(BASE, "rough-mirror.ppm")
        refined = "/tmp/plane-refined.ppm"
        for path in (rough, refined):
            if not os.path.isfile(path):
                print(f"FAIL: winner-sheet input missing: {path}", file=sys.stderr)
                sys.exit(1)
        size = (512, 288)
        sheet = Image.new("RGB", (size[0] * 2, size[1]), (20, 20, 20))
        sheet.paste(load(rough, size), (0, 0))
        sheet.paste(load(refined, size), (size[0], 0))
        out = os.path.join(BASE, "winner-sheet.png")
        sheet.save(out)
        print(f"WROTE {out}")
        return

    cell = 384
    sheet = Image.new("RGB", (cell * len(CHARACTERS), cell * len(VIEWS)),
                      (20, 20, 20))
    for row, view in enumerate(VIEWS):
        for col, name in enumerate(CHARACTERS):
            sheet.paste(load(os.path.join(BASE, name, f"render_{view}.png"),
                             (cell, cell)), (col * cell, row * cell))
    out = os.path.join(BASE, "contact-sheet.png")
    sheet.save(out)
    print(f"WROTE {out}")


if __name__ == "__main__":
    main()
