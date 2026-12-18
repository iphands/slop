# Plan 13 — Turn gain: stop head swivels reading as sideways moves — Tracker

## Overview

- Status: 100% complete (6/6 tasks: T1, T2, T3, T5 done; T4, T6 skipped)
- Start date: 2026-12-18
- Plan: `context/plans/completed/13_turn_gain.md`
- Evidence: clips, CSVs and window captures in `captures/` (gitignored); M2 Air, apple-isp camera.

## Resume Instructions

1. Read `../CLAUDE.md`, `CLAUDE.md`, `context/plans/RULES.md` (in full), then `13_turn_gain.md`.
2. Environment: `models/` present; the `turns` clip from T1 (path in Evidence once recorded). Replay on a private `GLASS_SOCKET`; never stop a glassd you did not start.
3. Ordering: T1 → T2 → T3 → T5; T4 only if T2's numbers call for it, before T5. Only T1's recording and T5 need the user. Ask before any latency runs.
4. Restore the system state after the session (P2.4): stop only daemons you started.
5. Commit per task as `[glass][P13][T<n>][<topic>] <summary>`, with **this tracker's row in the same commit**.

## Progress

| # | Task | File / Module | Status | Notes |
|---|------|---------------|--------|-------|
| 1 | T1: Record head turns | `tools/glass-probe/src/{guided,main}.rs`, `tools/make_voice.py` | done | `--prompts turns`: 10 actions, read aloud (Piper files, else `espeak-ng`), Enter to start, beep at the end; lossy takes repeat. Run end to end by the user; clip in Evidence. |
| 2 | T2: Measure what a swivel does | `examples/pose_log.rs`, `tools/turn_fit.py` | done | **Confirmed** by the plan's criteria: ±50 mm in x for 25–30° turns, opposite signs, toward the turned side; offset 118 mm forward / 70 mm up (inside 60–130), residual 4.4 mm RMS. One sitting: the offset is provisional. |
| 3 | T3: `turn_gain` in glass-window | `examples/window/src/`, `examples/window/examples/eye_trace.rs` | done | `--turn-gain`, `[window] turn_gain` / `turn_pivot_mm`, keys `,` / `.`, title; default 1 (unchanged). Prediction corrected too. The keys need a real press: user, T5. |
| 4 | T4: Orientation filter (conditional) | `crates/glass-track/src/filter.rs` | skipped | T2: filtered yaw lags raw by 31.6 ms (threshold 34) and the gain-0 residual on `shake` is 4.6 mm RMS (threshold 5). Close to both; reopen if fast swivels look wobbly live. |
| 5 | T5: Live check, default, harvest | `README.md`, `context/` | done | User, 2026-12-18, after trying it live: "gain 0.4 feels best, make it the default". `TURN_GAIN_DEFAULT` = 0.4; example config and README follow. |
| 6 | T6: Damp glances too | `examples/window/src/eye.rs` | skipped | Added after T2 (Open Question 4): a ~40° glance moves the viewpoint ~8 mm. The user was told and did not say it bothers them when picking 0.4; they did not rule on it either. See Follow-ups. |

**Status values**: `pending` | `in-progress` | `done` | `blocked` | `skipped` | `invalid` —
the last three always carry a reason in the row's Notes cell.

## Evidence

| Date | What ran (command / build / input) | Result | Runs | Spread / notes |
|------|------------------------------------|--------|------|----------------|
| 2026-12-18 | T1 code: project gate steps 1–4 | all exit 0, 0 failed; `tests::record_cues` ok | 1 | the prompts themselves are not yet seen live |
| 2026-12-18 | T1 rewrite, partial run on the camera via a pty (espeak-ng voice build) | step 1: waited 12 s without advancing, started on Enter, beep line 4.5 s later, then step 2 announced; stopped at the user's request during step 2 | 1 | **not confirmed:** that speech and beep are audible, a full run, the written `.cues` |
| 2026-12-18 | Piper voice `en_US-lessac-medium` (`python3-piper-tts` 1.4.2): `--list-phrases` → `make_voice.py` | 17 phrases, 1.8–7.2 s; each has a file and `aplay -D null` decodes it; project gate steps 1–4 exit 0 | 1 | not listened to |
| 2026-12-18 | T1: the user ran `glass-probe --record captures/rec_2026-12-18_turns.glassrec --prompts turns` (code as committed in 17cef6a), apple-isp 640x480 NV12 | `ALL DONE`, 1860 frames, 857 088 064 B, `.cues` 30 lines (10 takes); sha256 `caeec114ce4b237f58386fab20a6472b54679895c9703a46be33f3c7170f071c` | 1 | one sitting, one person |
| 2026-12-18 | T2: `pose_log` on the turns clip (default config, hfov 70° uncalibrated) → `captures/p13_pose_turns.csv`; `turn_fit.py` → `captures/p13_turn_fit_2026-12-18.txt` | Holds vs centre holds, x: turn-left (24.5°) −49.0 mm → +1.9 after removing the swing; turn-right (−29.9°) +52.9 → −1.3. Nods, y: up (36°) +51.8 → +6.2, down (−20°) −53.1 → −11.5. Offset all turns (+5, +70, −118) mm; turns only −118, nods only −132 forward | 1 sitting | centre holds scatter ±2 mm x, ±4 mm y, ±18 mm z; z is therefore weak evidence |
| 2026-12-18 | T2: same, `shake` hold (±32°) | x RMS 51.3 mm filtered today → 4.6 with the swing removed (thirds 5.5 / 2.7 / 3.3); lag behind raw: yaw 31.6 ms, viewpoint x 19.7 ms | 1 | 5 s, 30 fps |
| 2026-12-18 | T2: glances at constant head pose (gaze ±40°) | iris viewpoint minus eye-corner midpoint: −7.6 mm left, +8.5 mm right | 1 | the plan's ~4 mm was for 20° |
| 2026-12-18 | T2: `turn_fit.py --jitter` on the still clip (2700 frames) → `captures/p13_jitter_still_2026-12-18.txt` | frame-to-frame RMS x/y/z: gain 1 0.110/0.140/0.213 mm, gain 0 0.114/0.202/0.167; median 10 s RMS 1.18/0.79/1.53 vs 0.78/1.30/1.24 | 9 windows | gain 0 is calmer in x and z, noisier in y (pitch noise) |
| 2026-12-18 | T3: `glassd --replay <turns> --replay-fps 29.29` + `eye_trace --secs 63` (c7ec7bb + T3 changes; real `EyeSource`, 60 Hz, prediction on) → `captures/p13_eye_turns.csv`, `captures/p13_eye_2026-12-18.txt` | x vs centre, gain 1 → gain 0: turn-left −48.8 → +1.7 mm, turn-right +52.7 → −2.3; y: nod-up +51.8 → +6.1, nod-down −53.2 → −11.1; shake x RMS 53.2 → 4.9, range 132 → 27 mm | 1 pass | 1844 of 1860 clip frames covered |
| 2026-12-18 | T3: same on the moves clip → `captures/p13_eye_moves.csv` | real moves kept at gain 0: left −119.7 → −136.5, right +182.3 → +201.4, up +121.1 → +109.7, down −97.7 → −87.2, near −303.5 → −288.8, far +431.2 → +395.5 mm | 1 pass | 1786 of 1800 frames; signs unchanged |
| 2026-12-18 | T3: window captures `captures/window_2026-12-18_p13_*.ppm`: turns clip at 2 s (centre) and 8 s (turned left) with gain 0, at 8 s with gain 1; gate step 7 layouts with `--fake` | LOOKED: gain 0 centre and turned-left views nearly identical; gain 1 turned left: the room slides clearly. `, .` line in the key help; world/PiP/cone layouts as before. **Invalid:** `_moveleft_g0.ppm` (the window stalled and captured ~15.8 s, not the left move); moves are covered by the row above | 1 | the window stalled for seconds in some runs, so numbers come from `eye_trace` |
| 2026-12-18 | T5: gain 0.4 from T3's `eye_trace` run (the correction is linear: 0.4 × gain 1 + 0.6 × gain 0) → `captures/p13_eye_gain04_2026-12-18.txt` | turn-left −18.5 mm x, turn-right +19.7 x, nod-up +24.4 y, nod-down −27.9 y | computed, not a new run | gain 1 was −48.8 / +52.7 / +51.8 / −53.2 |
| 2026-12-18 | T5: project gate steps 1–4; `glass-window --windowed --mouse --exit-after 0.5` | all exit 0, 0 failed; start-up log `turn gain … gain=0.4` with the user's own `~/.config/glass/glass.toml` (no override there) | 1 | gate step 7 layouts were captured in T3; only the default changed since |

## Notes / Deviations

- **T1's first version was unusable** (user, 2026-12-18: "I cant know when to do the actions I have to go and look"). Timed prompts on screen cannot guide someone looking away. Rewritten; see `context/pitfalls.md`. `captures/rec_2026-12-18_turns_45s.glassrec` is the user's abandoned recording from that version (no `.cues`): do not analyse it.
- **T2: holds are compared with the `centre` holds, not with the start of their take** (the plan said centre; the first version of the tool used the take's start). The user took each pose *before* pressing Enter, so the take's start is already the pose. The pivot fit is unaffected: it uses the motion inside each take.
- **T3: `input.rs` moved from the binary to the library** so that `eye_trace` can run the real eye code with no window. The first check traced frames from `glass-window` itself, but the window stopped getting frames for up to 14 s at a time (probably hidden; not investigated) and missed the turns.
- **T3: gain 0 exaggerates sideways moves by 10–14 % in the moves clip** (Open Question 2): someone who moves sideways also turns back toward the screen, and removing that turn adds to the move.
- **T3: gain 0 shifts the resting eye by about (−7, −17, −12) mm**, because the solved head pitch is ~9° when looking at the screen. `R` recentres x/y.
- **The user runs the recording.** They asked the session not to run the script for them.

## Follow-ups

| Follow-up | Why | Lands in |
|-----------|-----|----------|
| Damp glances (T6 as written in the plan) | ~8 mm at a ~40° glance, not covered by `turn_gain` | unplanned, if the user asks |
| A second `turns` recording | the pivot offset comes from one sitting (P1) | Plan 06 (calibration) or on request |
| `,` / `.` with real key presses | unit-tested and in the key help, but nobody confirmed them live | the user, with Plan 10's key check |
