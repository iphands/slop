# Plan 11 — Track from YUYV webcams — Tracker

## Overview

- Status: 0% complete (0/2 tasks)
- Start date: —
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
| 1 | T1: YUYV → NV12 converter | `glass-capture/src/convert.rs` | pending | |
| 2 | T2: glassd tracks from YUYV | `glassd/src/{main,camera}.rs` | pending | |

**Status values**: `pending` | `in-progress` | `done` | `blocked` | `skipped` | `invalid` —
the last three always carry a reason in the row's Notes cell.

## Evidence

| Date | What ran (command / build / input) | Result | Runs | Spread / notes |
|------|------------------------------------|--------|------|----------------|

## Notes / Deviations

## Follow-ups

| Follow-up | Why | Lands in |
|-----------|-----|----------|
| C615 mirroring + `hfov_deg` | Unmeasured on this camera (Open Question 1) | Plan 06 |
| `glass-probe --record` from YUYV cameras | No replay clips on cosmo; gate step 6 replay needs them | unplanned |
