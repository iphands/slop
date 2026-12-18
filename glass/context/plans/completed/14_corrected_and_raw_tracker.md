# Plan 14 — glassd corrects the data; clients choose corrected, or corrected + raw — Tracker

## Overview

- Status: 100% complete (5/5 tasks)
- Start date: 2026-12-18
- Plan: `context/plans/completed/14_corrected_and_raw.md`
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
| 5 | T5: Prove the contract, document, close | `README.md`, `context/` | done | Contract proven on replay with an unmodified, un-rebuilt client; README and `distilled.md` done. Latency within noise. User, 2026-12-18, after trying it live: "Feels great! Make zgain and turn gain both 0.5 by default!"; both defaults are now 0.5. `pose_log` was done in T2. |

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
| 2026-12-18 | T5: **the contract.** `glassd --replay <turns> --replay-fps 29.29` (release, 10702dd + T4) with benilla-plus's `target/debug/examples/glass_poll` as built 2026-12-17 against its vendored v1 client, next to `glass-cat --raw` → `captures/p14_benilla_turns_g04.txt`, `p14_cat_turns_g04.txt`, `p14_analysis_2026-12-18.txt` | benilla's eye: turn-left −18.6 mm x, turn-right +19.7, nod-up +24.4 y, nod-down −27.8; equal to glassd's corrected viewpoint on all 1843 shared packets (max 0.00 mm), up to 51.9 mm from the uncorrected one | 1 pass | 1843 of 1860 frames |
| 2026-12-18 | T5: then `glass-cat --set turn-gain=1` from another client | benilla's eye follows glassd again (max 0.00 mm over 69 shared packets) and is back at the uncorrected one: 2.2 mm off on the first packet, ≤ 0.1 from the 10th (the filter settling) | 1 | |
| 2026-12-18 | T5: `eye_trace` (the window's real eye code, 60 Hz, prediction on), same clip → `captures/p14_eye_turns_{g04,g0}.csv` | gain 0.4: −18.6 / +19.7 x, +24.4 / −27.9 y, shake x RMS 20.5; gain 0: +1.6 / −2.3 x, +6.1 / −11.1 y, shake **3.0**; uncorrected in both: −48.9 / +52.7 x, +51.8 / −53.2 y, shake 52.6 | 1 pass each | 1859 and 1858 of 1860 frames. Plan 13 at gain 0, corrected after the filter: shake 4.9 |
| 2026-12-18 | T5: moves clip at 120 fps, gain 0.4, `tools/replay_signs.py` | `signs: ok`, exit 0: left −137.8, right +189.7, up +104.3, down −86.4, near −345.2, far +337.4 mm | 1 pass | |
| 2026-12-18 | T5: latency (gate step 6; the user's go-ahead). `glassd --replay <still clip> --replay-fps 29.29` + `glass-cat --stats --quiet --count 1000`, before (a0de949) and after (45de5b7), order old/new/new/old/old/new → `captures/p14_latency_2026-12-18/` | capture→publish p50 3168 → 3192 µs, p99 4559 → 4433 µs: **within noise**. Filter stage p50 0.1 µs in both. 29.29 Hz, 0 gaps in all six | 3 + 3 × 1000 packets | p50 spread 68 / 75 µs, p99 spread 1660 / 1386 µs. `balanced`, AC, 98.5 % idle before the first run; clock floor 1024 and pinning 4 + 5–7 logged in every run. One corrected-only client |
| 2026-12-18 | T5: new defaults, `turn_gain` and `z_gain` 0.5: project gate steps 1–5; `pose_log` on the turns clip → `captures/p14_pose_turns_g05.csv` | all exit 0, 0 failed; corrected vs `centre`: turn-left −23.6 mm x, turn-right +25.2 x, nod-up +29.0 y, nod-down −32.0 y; distance range over the clip 126 → 48 mm | 1 | latency not re-run: the same code, other constants. `z_ref` stays 600 mm, so at another resting distance the eye sits half way toward it until `R` |

## Notes / Deviations

- **`z_gain` 0.5 is now on for every client**, benilla-plus included, on top of its own `shape` setting.

- **The latency change is within noise** (Evidence). The added work per frame is one more One Euro step, one quaternion rotation and,
  after the send, one non-blocking `recv` per client. Heap allocations per tracked frame are unchanged (8, all ONNX
  Runtime; `alloc_check`, 2026-12-18).

## Follow-ups

| Follow-up | Why | Lands in |
|-----------|-----|----------|
| benilla-plus: refresh `third_party/glass` at its next sync | works as it is; its comments still say `viewpoint` is the plain midpoint, and it needs the new library only for raw data | the benilla-plus repo |
