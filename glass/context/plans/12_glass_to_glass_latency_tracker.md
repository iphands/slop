# Plan 12 — Glass-to-glass latency on cosmo — Tracker

## Overview

- Status: 0% complete (0/2 tasks)
- Start date: 2026-12-17
- Plan: `context/plans/12_glass_to_glass_latency.md`
- Evidence: `captures/g2g_<date>_<knob>_<run>.{flash,luma}.csv` (gitignored) + `tools/g2g.py` output.

## Resume Instructions

1. Read `../CLAUDE.md`, `CLAUDE.md`, `context/plans/RULES.md` (in full), then `12_glass_to_glass_latency.md`.
2. Environment: cosmo, C615 on `/dev/video0`, Sony TV on DP-3. Stop glassd first (the camera is
   single-owner); never stop a glassd you did not start — ask.
3. Ordering: T1 → T2. T2 needs the user (TV settings, room light).
4. Restore camera controls after the session (P2.4): see the plan's Key Facts row.
5. Commit per task as `[glass][P12][T<n>][tools] <summary>`, with **this tracker's row in the same commit**.

## Progress

| # | Task | File / Module | Status | Notes |
|---|------|---------------|--------|-------|
| 1 | T1: Flash + luma tools, analysis | `examples/window`, `tools/glass-probe`, `tools/g2g.py` | in-progress | Tools landed and run end to end (46/46 edges matched). Not yet verified: an 800x600 window moves the room's luma by ~1 level (needs ≥ 20): next run fullscreen or with the camera aimed at the TV (user's call). |
| 2 | T2: The matrix | tracker Evidence | in-progress | (a) baseline 118.2 ms, (b) 320x240 within noise, (c) 8 ms exposure ~7 ms lower but faint; (d) TV mode dropped (locked). Added (e): camera-only via keyboard LEDs (`tools/led_flash.py` + `glass-probe --luma-roi`) to split TV vs camera — needs the camera aimed at the LEDs. |

**Status values**: `pending` | `in-progress` | `done` | `blocked` | `skipped` | `invalid` —
the last three always carry a reason in the row's Notes cell.

## Evidence

| Date | What ran (command / build / input) | Result | Runs | Spread / notes |
|------|------------------------------------|--------|------|----------------|
| 2026-12-17 | `glass-probe /dev/video0 --mode <m> --exposure locked --frames 150` (cosmo, C615) | dqbuf p50: YUYV 640x480 32.05 ms, YUYV 320x240 32.04 ms, MJPG 640x480 32.04 ms; 160x120 YUYV `short buffer: 11508 bytes` | 1 each | mode-independent → not transfer volume |
| 2026-12-17 | Try: `glass-probe --mode 640x480@30:YUYV --exposure locked --frames 600 --luma-log …try_windowed.luma.csv` + `glass-window --windowed --no-stats --flash-log …try_windowed.flash.csv --exit-after 17` (camera facing the user, room lit by the TV) + `g2g.py` | 46 edges, 46 matched; luma lo 117.8 / hi 119.0 → **FAIL (levels too close)**; dq − present mean 119.6 ms sd 11.1 | 1 | Not trusted alone. Lag scan (mean luma white − black vs schedule shift): peak +0.87 at 100 ms, +0.83 at 120, falling to +0.40 at 0 and +0.24 at 240 → a real signal at ~100–120 ms |
| 2026-12-17 | **(a) baseline** — fullscreen flash (Sony TV DP-3, 3840x2160@60, TV locked to its computer mode; Mailbox, frame latency 1; RTX PRO 6000) + `glass-probe --mode 640x480@30:YUYV --exposure locked` (333 = 33.3 ms) `--frames 720`, camera facing the user; `g2g_2026-12-17_base_r{1,2,3}` | dq − present mean **117.8 / 119.8 / 117.1 ms** (sd 10.0 / 9.6 / 8.5, n 56/56/57, 0 missed); ts − present 84.4 / 86.4 / 84.0; luma lo/hi 106.5/126.0, 106.0/124.7, 106.9/125.4 | 3 | dq mean **118.2** (117.1–119.8); ts mean **84.9** (84.0–86.4). Per-run sd ≈ 33 ms/√12 = 9.6: camera-frame quantisation |
| 2026-12-17 | **(b) 320x240** — same, `--mode 320x240@30:YUYV`; `…small_r{1,2,3}` | dq − present 117.3 / 121.4 / 120.7 ms; ts − present 84.3 / 87.9 / 87.3; levels ~107/126 | 3 | dq mean 119.8 (117.3–121.4) vs 118.2: **within noise** — resolution does not change latency |
| 2026-12-17 | **(c) exposure 8 ms** — same as (a) with `--exposure 8000`; `…exp8_r{1,2,3}` | dq − present 107.9 / 115.9 / 108.4 ms; ts − present 75.0 / 82.7 / 75.4; levels only ~63/70 → g2g.py FAIL (hi − lo < 10) | 3 | dq mean 110.7 (107.9–115.9): ~7 ms lower, ranges do not overlap (a), but the signal is faint (image darker) → **suggestive, not conclusive** |

## Notes / Deviations

- **(d) TV Game mode: dropped** — the user's TV is locked to its computer mode (user, 2026-12-17).
- **T1 bar "hi − lo ≥ 20" was a guess:** fullscreen runs reach 18.5–19.6 with 55–57/55–57 edges matched
  and per-run sd at the camera-quantisation floor; g2g.py's own bar (≥ 10) is what the tool enforces.
- **What the numbers cover:** present returned → (next vblank, ≤ 16.7 ms) → TV processing → light →
  camera exposure + readout + on-camera processing → first USB byte (`ts`) → last byte/DQBUF (`dq`,
  +33 ms). TV vs camera split is unknown: next, a keyboard-LED test (near-instant light, USB HID
  report) times the camera alone.

## Follow-ups

| Follow-up | Why | Lands in |
|-----------|-----|----------|
| 160x120 YUYV: `short buffer: 11508 bytes` | C615 sends short frames at 160x120 (or the size check is wrong for it) | unplanned |
