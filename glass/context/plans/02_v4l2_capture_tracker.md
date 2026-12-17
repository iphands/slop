# Plan 02 — V4L2 webcam capture (fastest mode, drain-to-newest) — Tracker

## Overview

- Status: 14% complete (1/7 tasks)
- Start date: 2026-12-16
- Plan: `context/plans/02_v4l2_capture.md`
- Evidence: `glass-probe` / `glass-cat --stats` output in `captures/probe_<date>_<variant>_<run>.txt` (gitignored). Camera: built-in `apple-isp` `/dev/video1` (NV12, 30 fps max). No ≥ 60 fps webcam available.

## Resume Instructions

1. Read `glass/CLAUDE.md`, slop `CLAUDE.md`, `context/plans/RULES.md` (in full), `02_v4l2_capture.md`, and `context/v4l2.md`.
2. Environment: Plan 01 done (workspace, `glassd`, `glass-cat`). Camera free (close other apps using `/dev/video1`). AC power, light background load for measurements (P1.5). `v4l2-ctl` is not installed — don't install it unasked.
3. Ordering: T1 → T2 → T3 → T4 (probe) → T5 (measurements need the probe) → T6 → T7. T3 can slip after T4 if controls block progress; note it.
4. Restore the system state after the session (P2.4): camera controls back to auto exposure, no stray `glassd`, CPU affinity experiments undone.
5. Commit per task as `[glass][P2][T<n>][<topic>] <summary>`, with **this tracker's row in the same commit**.

## Open Unknowns

- Does `apple-isp` set `V4L2_BUF_FLAG_TIMESTAMP_MONOTONIC`, and is it SOE or EOF? (T2)
- Does `apple-isp` expose exposure/AE controls? (T3)
- Does it drop below 30 fps in dim light? (T5)

## Progress

| # | Task | File / Module | Status | Notes |
|---|------|---------------|--------|-------|
| 1 | T1: Device discovery + mode selection | `crates/glass-capture/src/mode.rs` | done | 7 unit tests: apple-isp table → NV12 640x480@30 (landscape over portrait); UVC table → YUYV 320x240@60, MJPG 640x480@120 only with allow_mjpeg; GREY>NV12>YUYV at equal fps; exact fraction compare (29.97 < 30); empty → None; parse_mode. |
| 2 | T2: MMAP ring, drain-to-newest | `crates/glass-capture/src/{ring,frame}.rs` | pending | |
| 3 | T3: Exposure control | `crates/glass-capture/src/controls.rs` | pending | |
| 4 | T4: `glass-probe` | `tools/glass-probe` | pending | |
| 5 | T5: Measure built-in camera | tracker Evidence, `context/v4l2.md` | pending | |
| 6 | T6: `glassd` camera mode | `crates/glassd/src/camera.rs` | pending | |
| 7 | T7: Docs + harvest | `README.md`, `context/` | pending | |

**Status values**: `pending` | `in-progress` | `done` | `blocked` | `skipped` | `invalid` —
the last three always carry a reason in the row's Notes cell.

## Evidence

| Date | What ran (command / build / input) | Result | Runs | Spread / notes |
|------|------------------------------------|--------|------|----------------|
| 2026-12-16 | VIDIOC_ENUM_FRAMEINTERVALS probe (scratch python, `/dev/video1`, NV12) | 30 fps only, all sizes | 1 | enumeration is deterministic |

## Notes / Deviations

## Follow-ups

| Follow-up | Why | Lands in |
|-----------|-----|----------|
| Verify ≥ 60 fps mode selection and drain behaviour on a real fast UVC webcam | built-in camera max is 30 fps; no fast webcam available (2026-12-16) | later plan / x86 box |
| Counting allocator to assert zero allocations in the hot loop | GOALS engineering goal; inspection only in this plan | tracking plan |
