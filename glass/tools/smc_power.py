#!/usr/bin/env python3
"""Sample the Apple SMC power sensors (Asahi `macsmc_hwmon`) and summarise recordings (Plan 09).

  smc_power.py record <out.tsv>        # every 0.5 s until SIGTERM/SIGINT; run it pinned: taskset -c 0
  smc_power.py summary <file.tsv>... [--skip S] [--cols "Total System Power,Heatpipe Power"]

`record` writes a header (`t_s` + each sensor's label) and one row per read, in watts. The SMC
updates about once a second, so consecutive rows often repeat. `summary` prints n, mean, median,
p10 and p90 per column after the first S seconds. Stdlib only; run with `python3 -I`.
"""

import argparse
import glob
import os
import signal
import statistics
import sys
import time

HWMON_NAME = "macsmc_hwmon"
PERIOD_S = 0.5


def find_hwmon():
    for d in sorted(glob.glob("/sys/class/hwmon/hwmon*")):
        try:
            with open(os.path.join(d, "name")) as f:
                if f.read().strip() == HWMON_NAME:
                    return d
        except OSError:
            continue
    sys.exit(f"smc_power: no hwmon device named {HWMON_NAME}")


def sensors(d):
    """[(label, input path)] for every power*_input that has a label."""
    out = []
    for inp in sorted(glob.glob(os.path.join(d, "power*_input"))):
        lab = inp[: -len("_input")] + "_label"
        try:
            with open(lab) as f:
                out.append((f.read().strip(), inp))
        except OSError:
            continue
    if not out:
        sys.exit(f"smc_power: {d} has no labelled power sensors")
    return out


def record(path):
    s = sensors(find_hwmon())
    files = [open(inp) for _, inp in s]
    stop = []
    signal.signal(signal.SIGTERM, lambda *_: stop.append(1))
    signal.signal(signal.SIGINT, lambda *_: stop.append(1))
    t0 = time.monotonic()
    with open(path, "w") as out:
        out.write("t_s\t" + "\t".join(label for label, _ in s) + "\n")
        while not stop:
            vals = []
            for f in files:
                f.seek(0)
                vals.append(int(f.read()) / 1e6)
            out.write(f"{time.monotonic() - t0:.2f}\t" + "\t".join(f"{v:.3f}" for v in vals) + "\n")
            out.flush()
            time.sleep(PERIOD_S)


def pct(xs, p):
    return xs[min(len(xs) - 1, len(xs) * p // 100)]


def summary(paths, skip, cols):
    for path in paths:
        try:
            with open(path) as f:
                rows = [line.rstrip("\n").split("\t") for line in f]
        except OSError as e:
            sys.exit(f"smc_power: {e}")
        if len(rows) < 2:
            sys.exit(f"smc_power: {path}: no samples")
        header = rows[0]
        data = [[float(x) for x in r] for r in rows[1:] if len(r) == len(header)]
        data = [r for r in data if r[0] >= skip]
        want = cols or header[1:]
        for c in want:
            if c not in header:
                sys.exit(f"smc_power: {path}: no column {c!r} (have {header[1:]})")
            xs = sorted(r[header.index(c)] for r in data)
            if not xs:
                sys.exit(f"smc_power: {path}: no samples after {skip} s")
            print(
                f"{path}\t{c}\tn {len(xs)}\tmean {statistics.fmean(xs):.3f}\tmedian "
                f"{statistics.median(xs):.3f}\tp10 {pct(xs, 10):.3f}\tp90 {pct(xs, 90):.3f} W"
            )


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawTextHelpFormatter)
    sub = ap.add_subparsers(dest="cmd", required=True)
    r = sub.add_parser("record")
    r.add_argument("out")
    s = sub.add_parser("summary")
    s.add_argument("files", nargs="+")
    s.add_argument("--skip", type=float, default=0.0)
    s.add_argument("--cols", default="")
    a = ap.parse_args()
    if a.cmd == "record":
        record(a.out)
    else:
        summary(a.files, a.skip, [c for c in a.cols.split(",") if c])


if __name__ == "__main__":
    main()
