# Plan 12 — Glass-to-glass latency on cosmo: measure it, then cut it

> **Status**: in-progress
> **Created**: 2026-12-17
> **Depends on**: Plan 10, Plan 11
> **Goal**: An absolute screen-flash → camera-frame latency measurement (`glass-window --flash-log` + `glass-probe --luma-log` + `tools/g2g.py`), and numbers for each knob on cosmo (camera mode, exposure, TV picture mode).
> **Agent**: implementation agent

> **Before writing any code, re-read `context/plans/RULES.md` in full.**
> For historical context, completed plans live in `context/plans/completed/`.

## TL;DR

**What:** the user feels head→screen lag on cosmo (C615 + a Sony TV). Our numbers start at the
uvcvideo timestamp, which is *first USB packet* time, so they miss exposure, sensor readout, on-camera
processing and the display. Measure the whole loop instead (screen flash → camera sees it), then try
each knob with N ≥ 3 runs.

**Deliverables:**
1. `glass-window --flash-log <csv> [--flash-ms N]`: the whole window alternates black/white (period
   N ms ± pseudo-random jitter); each change's present-return time (`CLOCK_MONOTONIC` ns) goes to a CSV.
2. `glass-probe --luma-log <csv>`: per frame `seq, t_ts_ns, t_dq_ns, luma_mean, bytes`.
3. `tools/g2g.py flash.csv luma.csv`: for each flash edge, the first camera frame crossing the
   mid level → `dq − present` and `ts − present` (mean, p50, spread, n).
4. A measured matrix in the tracker: baseline (YUYV 640x480, exposure locked 33.3 ms), 320x240,
   short exposure (e.g. 8 ms), TV Game mode on/off (user switches it), each ≥ 3 runs.

**Estimated effort:** half a day, ~1 h of it with the user at the TV.

## Scope

In: the three tools, the matrix, findings, recommended settings. Out: changing glassd's defaults
(the user decides after T2; a later task or plan), MJPEG (no luma without a decoder: a follow-up if
the YUYV results make it worth it), the M2.

## Context

User (2026-12-17): "It feels very slow on this machine" → after `glassd --exposure locked --mode
320x240@30:YUYV` "Better maybe 55ms but still lacking!! … run some tests to see if we can get some
real numbers to compare".

### Pre-Identified Bug/Issue

Every camera mode shows the same capture→DQBUF, so it measures the frame interval, not the transfer:

```bash
target/release/glass-probe /dev/video0 --mode <m> --exposure locked --frames 150
```
```text
640x480@30:YUYV  dqbuf lat:  p50 32053.9 us  p99 36504.4 us (DQBUF return − buffer timestamp)
320x240@30:YUYV  dqbuf lat:  p50 32037.3 us  p99 36284.1 us
640x480@30:MJPG  dqbuf lat:  p50 32038.9 us  p99 36292.9 us
160x120@30:YUYV  error: short buffer: 11508 bytes
```

### Why a flash test

Rejected: reasoning from driver timestamps. With `hwtimestamps=0` (cosmo's setting) uvcvideo
stamps a buffer with `ktime_get()` at the frame's first payload (FID flip,
`/usr/src/linux/drivers/media/usb/uvc/uvc_video.c:1270`), though it advertises
`V4L2_BUF_FLAG_TSTAMP_SRC_SOE` (`uvc_queue.c:251`). Nothing before that first packet is visible, and
neither is the TV. Rejected: `hwtimestamps=1` (SOF/PTS clock recovery): root-only module
parameter, and it still stops at the camera. A photodiode is out (no hardware). The flash test
covers display → camera → driver in one number; the render side (window read → present) is
already on the HUD.

### Key Facts

| Fact | How confirmed |
|---|---|
| Display: Sony TV on DP-3, 3840x2160 @ 60 Hz | `wlr-randr`, 2026-12-17 |
| C615 on a USB 2.0 hub at 480M (high speed) | `/sys/bus/usb/devices/3-1.4/speed` = 480, 2026-12-17 |
| Buffer timestamp = first-payload `ktime_get()` when `hwtimestamps=0` | `uvc_video.c:1256-1272`, `:829-830` (`clock_update` returns early) |
| capture→DQBUF ≈ 32 ms at 640x480 YUYV, 320x240 YUYV, 640x480 MJPG | glass-probe runs above |
| `exposure_absolute` locked = 333 (33.3 ms, the whole frame period) | glassd `--exposure locked` log, 2026-12-17 |
| HUD on cosmo: `age` ≈ 64 ms (auto exposure), `pub>rd` 5–8 ms | Plan 10 T4 evidence |
| Camera controls at plan start: auto_exposure=1, exposure_time_absolute=333, dynamic_framerate=0 (left by the user's `--exposure locked` run) | `v4l2-ctl -l`, 2026-12-17 — restore at the end (P2.4) |

## Step-by-Step Tasks

### T1: Flash + luma tools, analysis script

**File**: `examples/window/src/main.rs` (+ `--flash-log`, `--flash-ms`), `tools/glass-probe/src/main.rs`
(+ `--luma-log`), `tools/g2g.py` (new), `README.md`.

**What to do**: flash mode draws one opaque full-window quad through the overlay pass (white/black),
toggling every `flash-ms` (default 300) + 0–100 ms jitter so edges land at every camera phase;
logs `t_present_ns,level` after `present()` returns on edges only. luma log: mean of every 4th
luma sample (YUYV/NV12/GREY), plus `bytesused`. g2g.py: levels from the 10th/90th percentiles,
mid = average; per edge, first frame after the edge (by `t_dq`) on the new side of mid within
300 ms; report `dq − present` and `ts − present`.

**Verify**: a 20 s run with the camera seeing the TV or the room it lights → ≥ 40 edges matched,
luma levels well separated (hi − lo ≥ 20); the project gate.

**Expected observation**: dq − present somewhere 60–150 ms; spread ≈ one camera frame (33 ms)
plus display jitter. Refute: < 20 edges matched (camera cannot see the flash → aim it).

**Commit**: `[glass][P12][T1][tools] add a glass-to-glass flash test (window flash, probe luma log, g2g.py)`

### T2: The matrix

**File**: tracker Evidence; `context/distilled.md`.

**What to do**: ≥ 3 runs each, one knob at a time (P1.4): (a) baseline YUYV 640x480 locked 33.3 ms;
(b) 320x240; (c) exposure 8 ms (`--exposure 8000`); (d) TV Game mode toggled by the user (if
the TV has one). Record environment (TV mode, room light) per row.

**Expected observation**: exposure 33 → 8 ms cuts ≈ 12 ms (exposure centre moves); 320x240 ≈ the
same as 640x480 (dqbuf is mode-independent); TV game mode: unknown, often 20–80 ms on TVs. A delta
inside the spread is "within noise".

**Commit**: `[glass][P12][T2][tools] measure glass-to-glass latency per knob on cosmo`

## Critical Files

| File | Change | Priority |
|---|---|---|
| `examples/window/src/main.rs` | flash mode | P0 |
| `tools/glass-probe/src/main.rs` | luma log | P0 |
| `tools/g2g.py` | analysis | P0 |
| `README.md`, `context/distilled.md` | docs, findings | P1 |

## Open Questions / Risks

1. **Camera may not see enough of the flash** if it faces the user. *Mitigation*: a 4K TV at full
   white lights the room; if the levels are too close, the user turns the camera to the TV.
2. **Present-return ≠ photons.** Mailbox shows the image at the next vblank, plus TV processing.
   Both are real user latency, so they belong in the number; the window's own part is on the HUD.
3. **Camera auto-adjustments** (white balance, gain) could chase the flash. *Mitigation*: exposure
   locked in every run; check the luma trace looks like a square wave.
4. **160x120 short buffers** (`bytesused` 11508 < 38400): a capture quirk, not in this plan — Follow-up.

## Verification Checklist

- [ ] T1: a 20 s flash run matches ≥ 40 edges with hi − lo ≥ 20 luma levels; g2g.py prints per-edge stats.
- [ ] T2: each matrix row has ≥ 3 runs with mean + spread and its environment in the tracker.
- [ ] Findings harvested (Rule D): distilled.md (uvc timestamp semantics, cosmo latency budget), pitfalls if any.
- [ ] Plan + tracker moved to `completed/`, SERIES updated (Rule C).
