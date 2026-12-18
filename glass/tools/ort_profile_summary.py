#!/usr/bin/env python3
"""Summarise an ONNX Runtime profile (`lm_timing --profile`, Plan 05 T5). Stdlib only.

    python3 -I tools/ort_profile_summary.py prof_2026-..json [--skip 20] [--top 10]

Drops the first `--skip` runs (lm_timing's warm-up), assigns each node's `*_kernel_time` event to
the `model_run` whose time window holds it, and prints per run: wall time (model_run p50/mean),
the node-time sum and its share of the run, time per op type, and the top nodes."""
import argparse
import bisect
import collections
import json
import statistics

ap = argparse.ArgumentParser()
ap.add_argument("profile")
ap.add_argument("--skip", type=int, default=20, help="warm-up runs to drop (lm_timing: 20)")
ap.add_argument("--top", type=int, default=10)
a = ap.parse_args()

ev = json.load(open(a.profile))
runs = sorted((e for e in ev if e.get("name") == "model_run"), key=lambda e: e["ts"])
if len(runs) <= a.skip:
    raise SystemExit(f"only {len(runs)} model_run events; nothing left after --skip {a.skip}")
runs = runs[a.skip:]
starts = [r["ts"] for r in runs]

per_op = collections.defaultdict(float)  # op -> total µs over kept runs
op_nodes = collections.Counter()  # op -> node events over kept runs
per_node = collections.defaultdict(float)  # node name -> total µs
node_info = {}
node_sum = [0.0] * len(runs)
for e in ev:
    if e.get("cat") != "Node" or not e["name"].endswith("_kernel_time"):
        continue
    i = bisect.bisect_right(starts, e["ts"]) - 1
    if i < 0 or e["ts"] > runs[i]["ts"] + runs[i]["dur"]:
        continue  # warm-up run or outside any kept run
    op = e["args"].get("op_name", "?")
    per_op[op] += e["dur"]
    op_nodes[op] += 1
    per_node[e["name"]] += e["dur"]
    node_info[e["name"]] = (op, e["args"].get("output_type_shape"))
    node_sum[i] += e["dur"]

n = len(runs)
wall = sorted(r["dur"] for r in runs)
total = sum(per_op.values())
print(f"runs {n} (skipped {a.skip})")
print(f"model_run wall   p50 {wall[n // 2]:7.0f} us  mean {statistics.fmean(wall):7.0f} us")
print(f"node-time sum    p50 {sorted(node_sum)[n // 2]:7.0f} us  mean {total / n:7.0f} us"
      f"  ({100 * total / sum(wall):.1f} % of wall)")
print("\nper op type (per run)")
print(f"  {'op':<12} {'nodes':>5} {'us':>8} {'share':>7}")
for op, t in sorted(per_op.items(), key=lambda kv: -kv[1]):
    print(f"  {op:<12} {op_nodes[op] // n:>5} {t / n:>8.0f} {100 * t / total:>6.1f}%")
conv = sum(t for op, t in per_op.items() if "Conv" in op)
print(f"  {'Conv family':<12} {'':>5} {conv / n:>8.0f} {100 * conv / total:>6.1f}%  (Conv + FusedConv)")
print(f"\ntop {a.top} nodes (per run)")
for name, t in sorted(per_node.items(), key=lambda kv: -kv[1])[: a.top]:
    op, shape = node_info[name]
    out = "x".join(map(str, shape[0].get("float", []))) if shape else "?"
    short = name[: -len("_kernel_time")].split(";")[-1].split("/")[-2:]
    print(f"  {t / n:7.0f} us {100 * t / total:5.1f}%  {op:<10} out {out:<16} {'/'.join(short)}")
