# Plan 13 — Turn gain: stop head swivels reading as sideways moves — Tracker

## Overview

- Status: 20% complete (1/5 tasks)
- Start date: 2026-12-18
- Plan: `context/plans/13_turn_gain.md`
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
| 2 | T2: Measure what a swivel does | `examples/pose_log.rs`, `tools/turn_fit.py` | pending | |
| 3 | T3: `turn_gain` in glass-window | `examples/window/src/` | pending | |
| 4 | T4: Orientation filter (conditional) | `crates/glass-track/src/filter.rs` | pending | Only if T2 shows the lag; see the plan's thresholds. |
| 5 | T5: Live check, default, harvest | `README.md`, `context/` | pending | Needs the user. |

**Status values**: `pending` | `in-progress` | `done` | `blocked` | `skipped` | `invalid` —
the last three always carry a reason in the row's Notes cell.

## Evidence

| Date | What ran (command / build / input) | Result | Runs | Spread / notes |
|------|------------------------------------|--------|------|----------------|
| 2026-12-18 | T1 code: project gate steps 1–4 | all exit 0, 0 failed; `tests::record_cues` ok | 1 | the prompts themselves are not yet seen live |
| 2026-12-18 | T1 rewrite, partial run on the camera via a pty (espeak-ng voice build) | step 1: waited 12 s without advancing, started on Enter, beep line 4.5 s later, then step 2 announced; stopped at the user's request during step 2 | 1 | **not confirmed:** that speech and beep are audible, a full run, the written `.cues` |
| 2026-12-18 | Piper voice `en_US-lessac-medium` (`python3-piper-tts` 1.4.2): `--list-phrases` → `make_voice.py` | 17 phrases, 1.8–7.2 s; each has a file and `aplay -D null` decodes it; project gate steps 1–4 exit 0 | 1 | not listened to |
| 2026-12-18 | T1: the user ran `glass-probe --record captures/rec_2026-12-18_turns.glassrec --prompts turns` (code as committed in 17cef6a), apple-isp 640x480 NV12 | `ALL DONE`, 1860 frames, 857 088 064 B, `.cues` 30 lines (10 takes); sha256 `caeec114ce4b237f58386fab20a6472b54679895c9703a46be33f3c7170f071c` | 1 | one sitting, one person |

## Notes / Deviations

- **T1's first version was unusable** (user, 2026-12-18: "I cant know when to do the actions I have to go and look"). Timed prompts on screen cannot guide someone looking away. Rewritten; see `context/pitfalls.md`. `captures/rec_2026-12-18_turns_45s.glassrec` is the user's abandoned recording from that version (no `.cues`): do not analyse it.
- **The user runs the recording.** They asked the session not to run the script for them.

## Follow-ups

| Follow-up | Why | Lands in |
|-----------|-----|----------|
