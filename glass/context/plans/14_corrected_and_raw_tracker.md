# Plan 14 — glassd corrects the data; clients choose corrected, or corrected + raw — Tracker

## Overview

- Status: 80% complete (4/5 tasks)
- Start date: 2026-12-18
- Plan: `context/plans/14_corrected_and_raw.md`
- Evidence: CSVs and window captures in `captures/` (gitignored); Plan 13's `rec_2026-12-18_turns.glassrec` and Plan 08's moves clip; M2 Air.

## Resume Instructions

1. Read `../CLAUDE.md`, `CLAUDE.md`, `context/plans/RULES.md` (in full), then `14_corrected_and_raw.md`.
2. Environment: `models/` and the two clips present. Use a private `GLASS_SOCKET`; never stop a glassd you did not start.
3. Ordering: T1 → T2 → T3 → T4 → T5. Ask the user before latency runs.
4. Restore the system state after the session (P2.4): stop only daemons you started.
5. Commit per task as `[glass][P14][T<n>][<topic>] <summary>`, with **this tracker's row in the same commit**.

## Progress

| # | Task | File / Module | Status | Notes |
|---|------|---------------|--------|-------|
| 1 | T1: Protocol and client libraries | `glass-proto`, `glass-client`, `include/glass.h`, `clients/c` | done | Packet v2 (same layout), 192-byte `Raw`, 16-byte `Control`, setting ranges in `glass_proto::limits`. Old calls unchanged; `latest_full` / `recv_full` / `request_raw` / `send_control` and the C equivalents added. |
| 2 | T2: Correction in the tracker | `glass-track/src/{tuning,pipeline,filter,config}.rs`, `glassd` | done | New `tuning.rs`: `ViewTuning`, `Corrector`. `[viewpoint]` in glass.toml (old `[window]` keys warn), `glassd --turn-gain --z-gain --z-ref-mm`; `--fake` is corrected too. glass-window's own gain is set to 1 until T4 removes it, so nothing is corrected twice. |
| 3 | T3: Modes and live control | `glassd/src/server.rs`, `glass-cat` | done | Mode per client; `Server::poll_controls` after each publish (≤ 4 messages per client, non-blocking, no allocation); messages of a client that hangs up still count. `glass-cat --raw`, `--set` (waits until glassd reports the value). |
| 4 | T4: Slim down glass-window | `examples/window` | done | All correction maths, config and flags removed (−544 / +146 lines before the new tests). Keys step the value glassd reports; the console says why when it cannot. New tests play glassd on a socket pair. |
| 5 | T5: Prove the contract, document, close | `README.md`, `context/` | pending | |

**Status values**: `pending` | `in-progress` | `done` | `blocked` | `skipped` | `invalid` —
the last three always carry a reason in the row's Notes cell.

## Evidence

| Date | What ran (command / build / input) | Result | Runs | Spread / notes |
|------|------------------------------------|--------|------|----------------|
| 2026-12-18 | T1: project gate steps 1–5 (`glassd --fake`, debug build, private socket) | all exit 0, 0 failed; `glass-cat --check` ok on 120 packets, C example ok on 60 | 1 | glassd does not send the raw block yet: covered by unit tests only |
| 2026-12-18 | T2: project gate steps 1–5 (debug build, private socket) | all exit 0, 0 failed | 1 | |
| 2026-12-18 | T2: `pose_log` on the turns clip (release) → `captures/p14_pose_turns.csv`, compared with Plan 13's `p13_pose_turns.csv` | uncorrected output, measured and smoothed: 23 columns × 1860 frames, largest difference **0.0** | 1 | the measured velocity column is left out: it is now always 0 |
| 2026-12-18 | T2: corrected viewpoint in the same file, turn gain 0.4, holds vs `centre` holds | turn-left −18.6 mm x, turn-right +19.7 x, nod-up +24.4 y, nod-down −27.8 y (uncorrected −48.9 / +52.7 / +51.8 / −53.1); shake x RMS 51.3 → 20.0 | 1 sitting | Plan 13 computed −18.5 / +19.7 / +24.4 / −27.9 |
| 2026-12-18 | T3: project gate steps 1–5 in both modes (debug build, `--fake`, private socket) | all exit 0, 0 failed; corrected only: 120 packets, 0 raw blocks; `--raw`: 119 of 120 (the first left before the request was read); C example 60 ok, 59 with raw data; 0 gaps, 0 decode errors | 1 | |
| 2026-12-18 | T3: live settings: `glassd --fake --turn-gain 1`, then `glass-cat --set turn-gain=0 --set z-gain=0.5 --set z-ref-mm=here` | confirmed in force (0.00 / 0.50 / 607 mm); a different client then got the corrected eye at x 24.6 mm for an uncorrected 27.2; `--set turn-gain=3` is refused (exit 2) | 1 | |
| 2026-12-18 | T4: project gate steps 1–4; step 5 in both modes on the release build | all exit 0, 0 failed; 120 packets ok, 0 / 119 with raw data; 0 gaps, 0 decode errors | 1 | |
| 2026-12-18 | T4: gate step 7, `glass-window --windowed` on `glassd --fake` → `captures/window_2026-12-18_p14_{real,world,pip,pipswapped,keys}.ppm` | LOOKED: all four layouts as before, webcam cone with `--webcam-cone`, key help names glassd's gains, stats line live; no warnings in the logs | 1 | no real key press: see Follow-ups |

## Notes / Deviations

## Follow-ups

| Follow-up | Why | Lands in |
|-----------|-----|----------|
