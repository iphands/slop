# Plan 04 — Face, eye and 6DoF head tracking in glassd — Tracker

## Overview

- Status: 0% complete (0/10 tasks)
- Start date: — (set when T1 starts)
- Plan: `context/plans/04_face_tracking.md`
- Evidence: `captures/` (gitignored): `frame_<date>_<pose>_640x480.nv12` dumps, `p4_*` overlays,
  `glasscat_<date>_tracked_*` / `glassd_<date>_tracked_*` logs. Environment: M2 Air, Asahi,
  `/dev/video1` apple-isp NV12 640x480 @ 30, release builds, lit room, a face in view.

## Resume Instructions

1. Read `../CLAUDE.md` (slop git discipline), `CLAUDE.md`, `context/plans/RULES.md` (in full),
   then `04_face_tracking.md`; skim `context/ort.md`, `context/v4l2.md`, `context/distilled.md`,
   slop `context/algo.md` (*EPnP*, *One Euro*).
2. Environment: `tools/fetch_models.sh` once (after T1) — models live in `models/`, never committed.
   The first build after adding `ort` needs network (ORT binaries are downloaded by `ort-sys`).
   The room must be lit and the session unlocked for T2, T5, T8, T9 (a human in front of the camera).
3. Ordering: waves in order. T2 can run before T1 (independent). T3 → T4 → T5 strictly; T6 and T7
   need only T5's landmark type and may be built against synthetic data. T8 needs T5–T7. T9 after T8.
4. Restore the system state after the session (P2.4): stop every `glassd` you started (by pid),
   no camera controls exist to restore, leave `models/` in place.
5. Commit per task as `[glass][P4][T<n>][<topic>] <summary>`, with **this tracker's row in the same
   commit**. Never push.

## Open Unknowns

- Landmark model I/O names, flat layout, coordinate units, input value range (T1).
- Detector score activation and box units (T4).
- Which iris block is the user's left (T5); whether the camera image is mirrored (T2, T8).
- Whether `ort`'s run allocates per frame (T8).

## Progress

| # | Task | File / Module | Status | Notes |
|---|------|---------------|--------|-------|
| 1 | T1: glass-track crate, ort CPU backend, fetch_models.sh, inference smoke | `crates/glass-track/`, `tools/fetch_models.sh` | pending | |
| 2 | T2: glass-probe --dump-nv12 + pose set | `tools/glass-probe/src/main.rs` | pending | needs a human for the pose set |
| 3 | T3: NV12 rotated-ROI warp | `crates/glass-track/src/warp.rs` | pending | |
| 4 | T4: detector decode + NMS | `crates/glass-track/src/detect.rs` | pending | |
| 5 | T5: landmarks + detect-on-loss tracker | `crates/glass-track/src/{landmarks,tracker}.rs` | pending | |
| 6 | T6: EPnP + LM head pose | `crates/glass-track/src/{pose,canonical}.rs` | pending | |
| 7 | T7: eyes, camera→screen, One Euro, velocity | `crates/glass-track/src/{eyes,frames,filter}.rs` | pending | |
| 8 | T8: tracking in glassd's hot loop | `crates/glassd/src/{camera,main}.rs` | pending | needs a human for the sign check + look |
| 9 | T9: measure G2 latency, stage costs, rest jitter | tracker Evidence | pending | needs a human in view |
| 10 | T10: docs + harvest | `README.md`, `context/` | pending | |

**Status values**: `pending` | `in-progress` | `done` | `blocked` | `skipped` | `invalid` —
the last three always carry a reason in the row's Notes cell.

## Evidence

| Date | What ran (command / build / input) | Result | Runs | Spread / notes |
|------|------------------------------------|--------|------|----------------|
| 2026-12-17 | Planning baseline: `glassd` camera mode (untracked) + `glass-cat --count 60 --quiet --stats` | 29.98 Hz, 0 gaps, capture→publish p50 84.2 µs / p99 126.4 µs, flags none | 1 | anecdote; T9 re-measures with tracking |

## Notes / Deviations

## Follow-ups

| Follow-up | Why | Lands in |
|-----------|-----|----------|
| `cuda` / `tensorrt` features + measurement on the x86 + NVIDIA box | cannot build or measure here | a later plan on the x86 box |
| Intrinsics, canonical-face scale, depth/lateral accuracy (G3) | out of scope (Open Questions 3, 4) | Calibration plan |
