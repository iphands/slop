# Plan 11 — Track from YUYV webcams — Tracker

## Overview

- Status: 100% complete (2/2 tasks)
- Start date: 2026-12-17
- Plan: `context/plans/completed/11_yuyv_tracking.md`
- Evidence: unit tests, `examples/yuyv_conv` timings, glassd + glass-cat live on cosmo.

## Resume Instructions

1. Read `../CLAUDE.md`, `CLAUDE.md`, `context/plans/RULES.md` (in full), then `11_yuyv_tracking.md`.
2. Environment: cosmo (x86_64, C615 on `/dev/video0`). Models via `tools/fetch_models.sh`. Never stop
   a glassd you did not start (the socket is single-owner).
3. Ordering: T1 → T2.
4. Commit per task as `[glass][P11][T<n>][capture] <summary>`, with **this tracker's row in the same commit**.

## Progress

| # | Task | File / Module | Status | Notes |
|---|------|---------------|--------|-------|
| 1 | T1: YUYV → NV12 converter | `glass-capture/src/convert.rs` | done | `yuyv_to_nv12` + `nv12_len`; 4 tests (tight + padded stride, 2x2, rounding, short stride panics). ~113 µs at 640x480, far below the 500 µs bar. |
| 2 | T2: glassd tracks from YUYV | `glassd/src/{main,camera}.rs` | done | No flags → `YUYV 640x480 @ 30`; faces in 121/121 frames per 5 s window (auto exposure, 24 fps) and 150/150 (`--exposure locked`, 29.9 fps); `check: ok`. `--no-track` still 320x240. Gate 1–5 green; step 6 replay N/A (no clips on cosmo). README updated. |

**Status values**: `pending` | `in-progress` | `done` | `blocked` | `skipped` | `invalid` —
the last three always carry a reason in the row's Notes cell.

## Evidence

| Date | What ran (command / build / input) | Result | Runs | Spread / notes |
|------|------------------------------------|--------|------|----------------|
| 2026-12-17 | `cargo test -q -p glass-capture convert` | 4 passed, 0 failed | 1 | deterministic |
| 2026-12-17 | `glassd` (no flags, build `e5c5a844d-dirty` = T2 tree) + `glass-cat --check --count 300 --stats --quiet`; C615, dim room, auto exposure | `mode=YUYV 640x480 @ 30.00 fps`; `check: ok (300 packets, 0 seq gaps, 0 decode errors)`, 21.4 Hz (cam 24.07 fps); log windows: faces 83/84, 100/100, 121/121, 121/121; build p50 4.06–4.53 ms; landmarks p50 3.5–4.0 ms; dqbuf p50 40–60 ms | 1 | camera rate set by auto exposure (`exposure_dynamic_framerate=1`), see distilled.md |
| 2026-12-17 | `glassd --exposure locked` + same glass-cat | 29.87 Hz, cam 29.98 fps, 0 gaps; publish−capture p50 36.3 / p99 41.2 ms; windows: faces 149/150, 150/150, 150/150; build p50 4.14–4.20 ms; dqbuf p50 32.0 ms | 1 (3 windows) | controls restored afterwards to auto_exposure=3, exposure_dynamic_framerate=1 (exposure_time_absolute reads 415 again) |
| 2026-12-17 | `glassd --no-track` | `mode=YUYV 320x240 @ 30.00 fps` (unchanged default) | 1 | |
| 2026-12-17 | Gate 5: `glassd --fake` + `glass-cat --count 120 --check --stats --quiet` + `glass_c_example 60` | `check: ok`, 120.00 Hz; `ok: 60 packets, 0 seq gaps, 0 decode errors`; first log line SHA `e5c5a844d-dirty` | 1 | |
| 2026-12-17 | `cargo run -q --release -p glass-capture --example yuyv_conv` (640x480, 1000 iters each, cosmo 5950X, synthetic frame) | p50 112.4 / 112.6 / 115.1 µs; p99 130.8 / 116.5 / 119.6 µs | 3 | p50 mean 113.4, range 112.4–115.1 µs |

## Notes / Deviations

- **Gate on cosmo:** `sched_uclamp_round_trip` failed (EOPNOTSUPP: kernel without `CONFIG_UCLAMP_TASK`). Fixed outside the plan in a separate `[glass] track:` commit (test skips on Unsupported); fact in `distilled.md`.

- **No 60 fps on the C615** (user asked, 2026-12-17): every YUYV and MJPG mode is ≤ 30 fps.
- **Open Question 3 settled:** on cosmo the clock floor warns `Operation not supported (os error 95)`
  and `--pin-threads` warns `not enough P-cores; not pinning … perf=[]`; both run on. Compute is
  ~4 ms anyway.
- **Gate step 6 replay: N/A on cosmo** — no `captures/*.glassrec` here and `glass-probe --record`
  is NV12-only (Follow-up). The live-camera part of step 6 ran (rows above).
- A face was in view for every T2 run (detector + landmarks succeeded on ≥ 99 % of frames); axis
  signs on this camera were **not** checked (Follow-up, with mirroring).

## Follow-ups

| Follow-up | Why | Lands in |
|-----------|-----|----------|
| C615 mirroring + `hfov_deg` + axis signs | Unmeasured on this camera (Open Question 1) | Plan 06 |
| UVC capture→DQBUF ≈ 32 ms (one frame) on the C615 | Dominates publish−capture on cosmo (36 ms p50); MJPG or a smaller mode may cut it, but MJPG adds a decode | unplanned |
| `glass-probe --record` from YUYV cameras | No replay clips on cosmo; gate step 6 replay needs them | unplanned |
