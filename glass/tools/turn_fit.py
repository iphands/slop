#!/usr/bin/env python3
"""What does turning the head do to the viewpoint? (Plan 13 T2)

Usage:
  python3 -I tools/turn_fit.py captures/p13_pose_turns.csv    # from the pose_log example
  python3 -I tools/turn_fit.py --jitter captures/p13_pose_still.csv   # clip of a still person
  python3 -I tools/turn_fit.py --selftest

Screen frame: +X user's right, +Y up, +Z toward the user; head-local -Z = out of the nose. Angles:
yaw + = nose toward the user's LEFT, pitch + = nose up, roll about the nose axis.

Pivot fit: in one take the neck pivot c stays put and viewpoint = c + R(q) o, with o the
pivot -> eye-midpoint offset in head axes. Subtracting each take's mean removes its c, so the
person may shift between takes; o is shared. `iris` fits the published viewpoint, `face` the eye
corners' midpoint (head_pos + R(q) EYE_MID), which glances cannot move.
"""
import csv
import math
import sys

EYE_MID = (0.0, 0.026, -0.035)  # head-local, context/distilled.md
FIT_CUES = ("turn-left", "turn-right", "nod-up", "nod-down", "shake")


def rot(q):
    x, y, z, w = q
    return ((1 - 2 * (y * y + z * z), 2 * (x * y - z * w), 2 * (x * z + y * w)),
            (2 * (x * y + z * w), 1 - 2 * (x * x + z * z), 2 * (y * z - x * w)),
            (2 * (x * z - y * w), 2 * (y * z + x * w), 1 - 2 * (x * x + y * y)))


def mul(m, v):
    return tuple(sum(a * b for a, b in zip(r, v)) for r in m)


def add(a, b, k=1.0):
    return tuple(x + k * y for x, y in zip(a, b))


def mean(vs):
    vs = list(vs)
    return tuple(sum(c) / len(vs) for c in zip(*vs))


def angles(q):
    """(yaw, pitch, roll) in degrees: R = Ry(yaw) Rx(pitch) Rz(roll)."""
    m = rot(q)
    return tuple(math.degrees(a) for a in (
        math.atan2(m[0][2], m[2][2]), math.asin(max(-1, min(1, -m[1][2]))),
        math.atan2(m[1][0], m[1][1])))


def solve3(a, b):
    a = [list(r) + [v] for r, v in zip(a, b)]
    for i in range(3):
        p = max(range(i, 3), key=lambda r: abs(a[r][i]))
        a[i], a[p] = a[p], a[i]
        for r in range(3):
            if r != i:
                k = a[r][i] / a[i][i]
                a[r] = [x - k * y for x, y in zip(a[r], a[i])]
    return tuple(a[i][3] / a[i][i] for i in range(3))


def fit(takes):
    """takes: lists of (q, eye). Returns (o, residual RMS, RMS of the demeaned motion)."""
    ata = [[0.0] * 3 for _ in range(3)]
    atb = [0.0] * 3
    rows = []
    for tk in takes:
        rs = [rot(q) for q, _ in tk]
        mr = [mean(r[i] for r in rs) for i in range(3)]
        me = mean(e for _, e in tk)
        for r, (_, e) in zip(rs, tk):
            for i in range(3):
                a = add(r[i], mr[i], -1)
                b = e[i] - me[i]
                rows.append((a, b))
                for j in range(3):
                    atb[j] += a[j] * b
                    for k in range(3):
                        ata[j][k] += a[j] * a[k]
    o = solve3(ata, atb)
    n = len(rows) / 3
    res = math.sqrt(sum((b - sum(x * y for x, y in zip(a, o))) ** 2 for a, b in rows) / n)
    return o, res, math.sqrt(sum(b * b for _, b in rows) / n)


def swing(q, o):
    return add(mul(rot(q), o), o, -1)


def lag(a, b, fps, span=8):
    """Delay (ms) of b behind a: peak of the normalised cross-correlation, parabola-refined."""
    def corr(k):
        p = [(a[i], b[i + k]) for i in range(len(a)) if 0 <= i + k < len(b)]
        ma, mb = (sum(x) / len(p) for x in zip(*p))
        sab = sum((x - ma) * (y - mb) for x, y in p)
        return sab / math.sqrt(sum((x - ma) ** 2 for x, _ in p) * sum((y - mb) ** 2 for _, y in p))
    c = {k: corr(k) for k in range(-span, span + 1)}
    k = max(range(-span + 1, span), key=lambda i: c[i])
    d = c[k - 1] - 2 * c[k] + c[k + 1]
    return (k + 0.5 * (c[k - 1] - c[k + 1]) / d) * 1e3 / fps


def rms(v):
    m = sum(v) / len(v)
    return math.sqrt(sum((x - m) ** 2 for x in v) / len(v))


def mm(v):
    return "(" + ", ".join(f"{x * 1e3:+7.1f}" for x in v) + ")"


def load(path):
    takes = {}
    for r in csv.DictReader(open(path)):
        g = lambda p, ns: tuple(float(r[p + n]) for n in ns)
        d = {"cue": r["cue"], "t": float(r["t_s"]), "conf": float(r["conf"]),
             "gaze": math.degrees(float(r["gaze_yaw"]))}
        for p in "rf":
            d[p + "v"] = g(p + "_", ("vx", "vy", "vz"))
            d[p + "h"] = g(p + "_", ("hx", "hy", "hz"))
            d[p + "q"] = g(p + "_", ("qx", "qy", "qz", "qw"))
        d["face"] = add(d["rh"], mul(rot(d["rq"]), EYE_MID))
        takes.setdefault(int(r["take"]), []).append(d)
    out = []
    for k in sorted(takes):
        name = next(d["cue"] for d in takes[k] if d["cue"] not in ("move", "return"))
        out.append((name, takes[k]))
    return out


def report(path):
    takes = load(path)
    fps = 1 / (takes[0][1][1]["t"] - takes[0][1][0]["t"])
    print("\nPivot fit: eye = pivot + R(q) o; o in head axes (right, up, back), mm")
    sets = [("all turns", FIT_CUES)] + [(c, (c,)) for c in FIT_CUES] + [
        ("turns only", ("turn-left", "turn-right", "shake")), ("nods only", ("nod-up", "nod-down"))]
    best = {}
    for label, cues in sets:
        for kind, key in (("iris", "rv"), ("face", "face")):
            o, res, tot = fit([[(d["rq"], d[key]) for d in tk] for n, tk in takes if n in cues])
            best.setdefault((label, kind), o)
            print(f"  {label:<11}{kind:<5} o {mm(o)}  motion RMS {tot * 1e3:5.1f} -> "
                  f"left {res * 1e3:5.1f}")

    o = best["all turns", "iris"]
    # Baseline = the `centre` holds, not the start of each take: a person may take the pose first
    # and press Enter after (the 2026-12-18 clip). The fit above never used the holds' mean
    # position, so `left` (after removing the swing, gain 0) is a check on it, body sway included.
    holds = [(n, [d for d in tk if d["cue"] == n]) for n, tk in takes]
    base = [d for n, h in holds if n == "centre" for d in h]
    col = lambda h, k: mean(d[k] for d in h)
    ang = lambda h: mean(angles(d["rq"]) for d in h)
    sw = lambda h: mean(swing(d["rq"], o) for d in h)
    gz = lambda h: sum(d["gaze"] for d in h) / len(h)
    print("\nHolds vs the mean of the centre holds; mm and degrees")
    print(f"{'action':<11}{'viewpoint x,y,z':^28}{'left at gain 0':^28}{'face-eyes x,y,z':^28}"
          f"{'yaw':>7}{'pitch':>7}{'roll':>7}{'gaze':>7}")
    for name, h in holds:
        if name == "shake":
            continue
        dv, df = (add(col(h, k), col(base, k), -1) for k in ("rv", "face"))
        left = add(dv, add(sw(h), sw(base), -1), -1)
        a = add(ang(h), ang(base), -1)
        print(f"{name:<11}{mm(dv):^28}{mm(left):^28}{mm(df):^28}"
              f"{a[0]:7.1f}{a[1]:7.1f}{a[2]:7.1f}{gz(h) - gz(base):7.1f}")

    print("\nShake hold: lag of the filtered signal behind the raw one; motion left in x (RMS mm)")
    for name, tk in takes:
        if name != "shake":
            continue
        h = [d for d in tk if d["cue"] == name]
        ry, fy = ([angles(d[k])[0] for d in h] for k in ("rq", "fq"))
        rx, fx = ([d[k][0] for d in h] for k in ("rv", "fv"))
        print(f"  yaw range {min(ry):+.0f}..{max(ry):+.0f} deg, raw x range "
              f"{(max(rx) - min(rx)) * 1e3:.0f} mm")
        print(f"  lag: yaw {lag(ry, fy, fps):+.1f} ms, viewpoint x {lag(rx, fx, fps):+.1f} ms")
        left = lambda v, q: [d[v][0] - swing(d[q], o)[0] for d in h]
        third = len(h) // 3
        for label, v in (("raw, gain 1", rx), ("filtered, gain 1 (today)", fx),
                         ("raw, gain 0", left("rv", "rq")), ("filtered, gain 0", left("fv", "fq"))):
            parts = " ".join(f"{rms(v[i * third:(i + 1) * third]) * 1e3:.1f}" for i in range(3))
            print(f"  {label:<26}{rms(v) * 1e3:6.1f}   thirds {parts}")


def jitter(path, o=(0.0, 0.07, -0.117)):
    """Filtered viewpoint noise with the person still, today (gain 1) and with the swing removed."""
    f = [(tuple(float(r[f"f_{k}"]) for k in ("vx", "vy", "vz")),
          tuple(float(r[f"f_{k}"]) for k in ("qx", "qy", "qz", "qw")))
         for r in csv.DictReader(open(path))]
    n = 300  # 10 s at 30 fps
    print(f"{len(f)} frames, pivot offset {mm(o)} mm; per axis x, y, z")
    for label, v in (("gain 1", [e for e, _ in f]), ("gain 0", [add(e, swing(q, o), -1) for e, q in f])):
        step = [add(b, a, -1) for a, b in zip(v, v[1:])]
        f2f = [math.sqrt(sum(s[k] ** 2 for s in step) / len(step)) for k in range(3)]
        win = [[rms([e[k] for e in v[i:i + n]]) for k in range(3)] for i in range(0, len(v) - n + 1, n)]
        med = [sorted(w[k] for w in win)[len(win) // 2] for k in range(3)]
        print(f"  {label}: frame-to-frame RMS {' '.join(f'{x * 1e3:.3f}' for x in f2f)} mm; "
              f"median RMS over {len(win)} windows of 10 s {' '.join(f'{x * 1e3:.2f}' for x in med)} mm")


def selftest():
    def quat(yaw, pitch):
        (sy, cy), (sp, cp) = ((math.sin(a / 2), math.cos(a / 2)) for a in (yaw, pitch))
        return (cy * sp, sy * cp, -sy * sp, cy * cp)
    truth = (0.002, 0.07, -0.1)
    takes = []
    for n, (ya, pa) in enumerate(((0.5, 0), (-0.5, 0.05), (0, 0.35), (0.02, -0.35))):
        c = (0.01 * n, -0.1, 0.7 + 0.02 * n)  # the person shifts between takes
        tk = []
        for i in range(90):
            q = quat(ya * i / 89, pa * i / 89)
            tk.append((q, add(c, mul(rot(q), truth))))
        takes.append(tk)
    o, res, _ = fit(takes)
    assert max(abs(a - b) for a, b in zip(o, truth)) < 1e-6 and res < 1e-6, (o, res)
    y, p, r = angles(quat(0.3, -0.2))
    assert abs(y - math.degrees(0.3)) < 1e-6 and abs(p + math.degrees(0.2)) < 1e-6 and abs(r) < 1e-6
    # A left turn carries the eyes to the user's left (-X).
    assert swing(quat(0.5, 0), truth)[0] < -0.04
    s = [math.sin(i / 5) for i in range(150)]
    d = [math.sin((i - 1.5) / 5) for i in range(150)]
    assert abs(lag(s, d, 30) - 50) < 3, lag(s, d, 30)
    print("selftest: ok")


if __name__ == "__main__":
    if len(sys.argv) == 3 and sys.argv[1] == "--jitter":
        sys.exit(jitter(sys.argv[2]))
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    selftest() if sys.argv[1] == "--selftest" else report(sys.argv[1])
