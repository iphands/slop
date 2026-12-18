#!/usr/bin/env python3
"""Glass-to-glass latency from a screen-flash run (Plan 12).

    python3 -I tools/g2g.py <flash.csv> <luma.csv> [--json]

flash.csv: `glass-window --flash-log` — `t_present_ns,level` per black/white change (after present).
luma.csv:  `glass-probe --luma-log`   — `seq,t_ts_ns,t_dq_ns,luma_mean,bytes` per camera frame.
Both are CLOCK_MONOTONIC ns.

Levels: lo/hi = 10th/90th percentile of the frame luma; mid = their mean. For each flash edge, the
first frame dequeued after the present whose luma is past mid on the new side (within 400 ms) is
the frame that saw it. Reports, over matched edges:
  dq - present  present returned -> camera frame dequeued (display + camera + USB + driver)
  ts - present  present returned -> driver timestamp (first USB packet of that frame)
Exit 1 if fewer than 10 edges matched or the levels are closer than 10 (camera cannot see it).
"""

import csv
import json
import statistics
import sys

WINDOW_NS = 400_000_000


def read(path):
    with open(path, newline="") as f:
        return list(csv.DictReader(f))


def pct(v, p):
    s = sorted(v)
    return s[min(len(s) - 1, max(0, round(p * (len(s) - 1))))]


def summary(v):
    return {
        "n": len(v),
        "mean": statistics.fmean(v),
        "p50": statistics.median(v),
        "sd": statistics.pstdev(v),
        "min": min(v),
        "max": max(v),
    }


def main(argv):
    if len(argv) < 2:
        print(__doc__, file=sys.stderr)
        return 2
    flashes = [(int(r["t_present_ns"]), int(r["level"])) for r in read(argv[0])]
    frames = [
        (int(r["t_ts_ns"]), int(r["t_dq_ns"]), float(r["luma_mean"]))
        for r in read(argv[1])
        if r["luma_mean"] != ""
    ]
    if not flashes or not frames:
        print("no flashes or no luma frames", file=sys.stderr)
        return 1
    lumas = [f[2] for f in frames]
    lo, hi = pct(lumas, 0.10), pct(lumas, 0.90)
    mid = (lo + hi) / 2
    dq, ts, missed = [], [], 0
    for t, level in flashes:
        hit = None
        for f_ts, f_dq, y in frames:
            if f_dq <= t:
                continue
            if f_dq - t > WINDOW_NS:
                break
            if (y > mid) == bool(level):
                hit = (f_ts, f_dq)
                break
        if hit is None:
            missed += 1
            continue
        ts.append((hit[0] - t) / 1e6)
        dq.append((hit[1] - t) / 1e6)
    out = {
        "edges": len(flashes),
        "matched": len(dq),
        "missed": missed,
        "luma_lo": lo,
        "luma_hi": hi,
        "dq_minus_present_ms": summary(dq) if dq else None,
        "ts_minus_present_ms": summary(ts) if ts else None,
    }
    if "--json" in argv:
        print(json.dumps(out))
    else:
        print(
            f"edges {out['edges']}  matched {out['matched']}  missed {missed}  "
            f"luma lo {lo:.1f} hi {hi:.1f}"
        )
        for name, key in (("dq - present", "dq_minus_present_ms"), ("ts - present", "ts_minus_present_ms")):
            s = out[key]
            if s:
                print(
                    f"{name}: mean {s['mean']:.1f}  p50 {s['p50']:.1f}  sd {s['sd']:.1f}  "
                    f"min {s['min']:.1f}  max {s['max']:.1f} ms  (n {s['n']})"
                )
    ok = len(dq) >= 10 and hi - lo >= 10
    if not ok:
        print("FAIL: too few matched edges or levels too close (can the camera see the flash?)", file=sys.stderr)
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
