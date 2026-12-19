#!/usr/bin/env python3
"""Plain-python3 PIL pass for build_proportions_sheet.py (PIL is not
importable inside blender --background).

Usage: composite_proportions_sheet.py <front.png> <side.png> <out.png>
       <total_h> <head_unit> <ortho_scale> <target_z> <resolution>

Lays the two 512x512 ortho renders side by side and draws:
- 0.1 m gridlines across both panels (phase anchored at
  z_bottom = target_z - ortho_scale/2),
- head-unit ticks (every head_unit metres) on the front panel,
- landmark labels (ankle/knee/hip/waist/shoulder/head_top) on the front
  panel, so Gate 0/1 is decidable from the sheet alone.
"""
import sys

from PIL import Image, ImageDraw, ImageFont

LANDMARKS = [
    ("ankle", 0.12), ("knee", 0.55), ("hip", 0.95),
    ("waist", 1.08), ("shoulder", 1.44), ("head_top", 1.78),
]


def main(argv):
    if len(argv) != 9:
        print("usage: composite_proportions_sheet.py <front> <side> <out> "
              "<total_h> <head_unit> <ortho_scale> <target_z> <resolution>",
              file=sys.stderr)
        return 2
    front_p, side_p, out = argv[1:4]
    total_h, head_unit = float(argv[4]), float(argv[5])
    ortho_scale, target_z, res = float(argv[6]), float(argv[7]), int(argv[8])
    px_per_m = res / ortho_scale
    z_bottom = target_z - ortho_scale / 2.0

    def row(z, panel_x):
        # Image row for world z: z_bottom maps to the bottom pixel row.
        return int(round(res - 1 - (z - z_bottom) * px_per_m)) + panel_x * 0

    front = Image.open(front_p).convert("RGB")
    side = Image.open(side_p).convert("RGB")
    if front.size != (res, res) or side.size != (res, res):
        print(f"FAIL: expected {res}x{res} renders, got {front.size}/{side.size}",
              file=sys.stderr)
        return 1
    sheet = Image.new("RGB", (2 * res, res), (255, 255, 255))
    sheet.paste(front, (0, 0))
    sheet.paste(side, (res, 0))
    d = ImageDraw.Draw(sheet)
    font = ImageFont.load_default()

    # 0.1 m grid on both panels.
    z = z_bottom
    while z <= target_z + ortho_scale / 2.0 + 1e-9:
        for panel in (0, 1):
            d.line([(panel * res, row(z, panel)), ((panel + 1) * res - 1, row(z, panel))],
                   fill=(210, 210, 210), width=1)
        z = round(z + 0.1, 6)

    # Head-unit ticks on the front panel only (orange, stronger than grid).
    z = head_unit
    while z <= total_h + 1e-9:
        d.line([(0, row(z, 0)), (res - 1, row(z, 0))], fill=(230, 120, 20), width=2)
        d.text((res - 58, row(z, 0) - 11), f"unit {z / head_unit:.0f}", fill=(180, 80, 0), font=font)
        z = round(z + head_unit, 6)

    # Landmark labels, front panel, coloured line + text at the left edge.
    for name, z in LANDMARKS:
        d.line([(0, row(z, 0)), (res - 1, row(z, 0))], fill=(40, 90, 200), width=2)
        d.text((6, row(z, 0) + 3), f"{name} {z:.2f} m", fill=(20, 50, 140), font=font)

    d.text((10, 10), "FRONT", fill=(0, 0, 0), font=font)
    d.text((res + 10, 10), "SIDE", fill=(0, 0, 0), font=font)
    sheet.save(out)
    print(f"COMPOSITED {out} px_per_m={px_per_m:.1f} z_bottom={z_bottom}")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
