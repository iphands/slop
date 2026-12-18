# Plan 11 — Track from YUYV webcams — Tracker

## Overview

- Status: 50% complete (1/2 tasks)
- Start date: 2026-12-17
- Plan: `context/plans/11_yuyv_tracking.md`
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
| 2 | T2: glassd tracks from YUYV | `glassd/src/{main,camera}.rs` | pending | |

**Status values**: `pending` | `in-progress` | `done` | `blocked` | `skipped` | `invalid` —
the last three always carry a reason in the row's Notes cell.

## Evidence

| Date | What ran (command / build / input) | Result | Runs | Spread / notes |
|------|------------------------------------|--------|------|----------------|
| 2026-12-17 | `cargo test -q -p glass-capture convert` | 4 passed, 0 failed | 1 | deterministic |
| 2026-12-17 | `cargo run -q --release -p glass-capture --example yuyv_conv` (640x480, 1000 iters each, cosmo 5950X, synthetic frame) | p50 112.4 / 112.6 / 115.1 µs; p99 130.8 / 116.5 / 119.6 µs | 3 | p50 mean 113.4, range 112.4–115.1 µs |

## Notes / Deviations

- **Gate on cosmo:** `sched_uclamp_round_trip` failed (EOPNOTSUPP: kernel without `CONFIG_UCLAMP_TASK`). Fixed outside the plan in a separate `[glass] track:` commit (test skips on Unsupported); fact in `distilled.md`.

## Follow-ups

| Follow-up | Why | Lands in |
|-----------|-----|----------|
| C615 mirroring + `hfov_deg` | Unmeasured on this camera (Open Question 1) | Plan 06 |
| `glass-probe --record` from YUYV cameras | No replay clips on cosmo; gate step 6 replay needs them | unplanned |
