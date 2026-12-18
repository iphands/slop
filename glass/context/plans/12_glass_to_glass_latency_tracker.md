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
| 2 | T2: The matrix | tracker Evidence | pending | |

**Status values**: `pending` | `in-progress` | `done` | `blocked` | `skipped` | `invalid` —
the last three always carry a reason in the row's Notes cell.

## Evidence

| Date | What ran (command / build / input) | Result | Runs | Spread / notes |
|------|------------------------------------|--------|------|----------------|
| 2026-12-17 | `glass-probe /dev/video0 --mode <m> --exposure locked --frames 150` (cosmo, C615) | dqbuf p50: YUYV 640x480 32.05 ms, YUYV 320x240 32.04 ms, MJPG 640x480 32.04 ms; 160x120 YUYV `short buffer: 11508 bytes` | 1 each | mode-independent → not transfer volume |
| 2026-12-17 | Try: `glass-probe --mode 640x480@30:YUYV --exposure locked --frames 600 --luma-log …try_windowed.luma.csv` + `glass-window --windowed --no-stats --flash-log …try_windowed.flash.csv --exit-after 17` (camera facing the user, room lit by the TV) + `g2g.py` | 46 edges, 46 matched; luma lo 117.8 / hi 119.0 → **FAIL (levels too close)**; dq − present mean 119.6 ms sd 11.1 | 1 | Not trusted alone. Lag scan (mean luma white − black vs schedule shift): peak +0.87 at 100 ms, +0.83 at 120, falling to +0.40 at 0 and +0.24 at 240 → a real signal at ~100–120 ms |

## Notes / Deviations

## Follow-ups

| Follow-up | Why | Lands in |
|-----------|-----|----------|
| 160x120 YUYV: `short buffer: 11508 bytes` | C615 sends short frames at 160x120 (or the size check is wrong for it) | unplanned |
