#!/usr/bin/env python3
"""Axis-sign check on a replayed moves clip (Plan 08 T6, RULES gate step 6).

Usage:
  glassd --replay <moves.glassrec> --replay-fps 120 &   # private GLASS_SOCKET
  glass-cat --count <2n> > out.txt                       # at least one full ping-pong cycle
  python3 -I tools/replay_signs.py out.txt <moves.glassrec>.cues <n_frames>

Maps each packet's seq to a clip frame (ping-pong: 0..n-1, n-2..1; exact while glassd drains
nothing, within a frame or two otherwise), keeps forward-pass packets, averages `viewpoint` over the
middle 60 % of every cue segment and checks each move against the mean of the centre segments
around it. README *Coordinate frames*: +X = the user's right, +Y up, +Z toward the viewer.
Exit 0 when every move has the promised sign and at least MIN_MM magnitude.
"""
import re
import sys

MIN_MM = 20.0
# cue -> (axis index, expected sign)
EXPECT = {"left": (0, -1), "right": (0, +1), "up": (1, +1), "down": (1, -1),
          "near": (2, -1), "far": (2, +1)}
AXES = "xyz"
LINE = re.compile(r"^seq\s+(\d+)\s+(\S+)\s+viewpoint\s+\(\s*([-\d.]+),\s*([-\d.]+),\s*([-\d.]+)\)")


def main(cat_path, cues_path, n):
    cues = [(int(i), c) for i, c in (l.split() for l in open(cues_path) if l.strip())]
    cycle = 2 * n - 2
    # frame -> list of viewpoints (forward pass only, tracked packets only)
    vp = {}
    for line in open(cat_path):
        m = LINE.match(line)
        if not m or not m[2].startswith("F"):
            continue
        r = int(m[1]) % cycle
        if r < n:
            vp.setdefault(r, []).append(tuple(float(m[k]) for k in (3, 4, 5)))
    segs = []
    for j, (start, cue) in enumerate(cues):
        end = cues[j + 1][0] if j + 1 < len(cues) else n
        a, b = start + (end - start) // 5, end - (end - start) // 5
        pts = [p for f in range(a, b) for p in vp.get(f, [])]
        if not pts:
            print(f"{cue:>6} frames {a}-{b}: NO tracked forward-pass packets")
            segs.append((cue, None))
            continue
        mean = tuple(sum(p[k] for p in pts) / len(pts) for k in range(3))
        segs.append((cue, mean))
        print(f"{cue:>6} frames {a:4}-{b:4}: viewpoint mm ({mean[0]:7.1f}, {mean[1]:7.1f}, "
              f"{mean[2]:7.1f})  n={len(pts)}")
    ok = True
    for j, (cue, mean) in enumerate(segs):
        if cue not in EXPECT:
            continue
        ref = [m for c, m in segs[max(0, j - 1):j + 2] if c == "centre" and m]
        if mean is None or not ref:
            print(f"FAIL {cue}: no data")
            ok = False
            continue
        ax, sign = EXPECT[cue]
        base = sum(m[ax] for m in ref) / len(ref)
        d = mean[ax] - base
        good = d * sign >= MIN_MM
        ok &= good
        print(f"{'PASS' if good else 'FAIL'} {cue:>5}: {AXES[ax]} moved {d:+7.1f} mm "
              f"(want {'+' if sign > 0 else '-'}, >= {MIN_MM:.0f} mm)")
    print("signs:", "ok" if ok else "FAILED")
    return 0 if ok else 1


if __name__ == "__main__":
    if len(sys.argv) != 4:
        sys.exit(__doc__)
    sys.exit(main(sys.argv[1], sys.argv[2], int(sys.argv[3])))
