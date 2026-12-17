# Plan 08 — Recorded-frame replay source — Tracker

## Overview

- Status: 0% complete (0/6 tasks)
- Start date: — (set when T1 starts)
- Plan: `context/plans/08_replay_source.md`
- Evidence: `captures/rec_*` (clips) and `captures/p08_*` (gitignored) + the Evidence table below.
  M2 Air, Asahi aarch64, tuned `balanced`, on AC unless a row says otherwise.

## Resume Instructions

1. Read `../CLAUDE.md` (slop: git discipline), `CLAUDE.md`, `context/plans/RULES.md` (in full),
   then `08_replay_source.md`. Skim the summary-pipe, `cargo build &&` and charger entries in
   `context/pitfalls.md`.
2. Environment: models in `models/`; use a private `GLASS_SOCKET` in the session scratchpad (the
   user may run glassd on the default socket); never stop a glassd you did not start.
3. Ordering: T1 → T2 → T3 (no human), then T4 and T5 in **one sitting** with the user (ask first),
   then T6.
4. Restore the system state after the session: no lingering glassd/glass-probe you started (stop by
   pid); the tuned profile is untouched.
5. Gate test step: `set -o pipefail` with the failing-safe summary (P4 pitfall), never a bare pipe.
   Stage changes before building glassd so its banner shows `-dirty` (build.rs reruns on index changes).
6. Commit per task as `[glass][P8][T<n>][<topic>] <summary>`, with **this tracker's row in the same commit**.

## Open Unknowns

- Does glass-probe sustain 29.3 fps while writing ~13.5 MB/s? (T1/T4)
- Replay vs live landmark time and capture→publish? (T5)

## Progress

| # | Task | File / Module | Status | Notes |
|---|------|---------------|--------|-------|
| 1 | T1: `.glassrec` format + `glass-probe --record` | `glass-capture/src/rec.rs`, `glass-probe` | pending | |
| 2 | T2: extract `FrameLoop` | `glassd/src/camera.rs` | pending | |
| 3 | T3: `glassd --replay` | `glassd/src/replay.rs`, `main.rs` | pending | |
| 4 | T4: record the two clips | `captures/rec_*` | pending | human, once |
| 5 | T5: replay vs live parity | tracker Evidence | pending | human ~1 min, same sitting as T4 |
| 6 | T6: replay-based gate step 6 + docs | RULES, README, `context/` | pending | |

**Status values**: `pending` | `in-progress` | `done` | `blocked` | `skipped` | `invalid` —
the last three always carry a reason in the row's Notes cell.

## Evidence

| Date | What ran (command / build / input) | Result | Runs | Spread / notes |
|------|------------------------------------|--------|------|----------------|

## Notes / Deviations

## Follow-ups

| Follow-up | Why | Lands in |
|-----------|-----|----------|
