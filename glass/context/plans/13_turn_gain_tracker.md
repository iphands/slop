# Plan 13 — Turn gain: stop head swivels reading as sideways moves — Tracker

## Overview

- Status: 0% complete (0/5 tasks)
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
| 1 | T1: Record head turns | `tools/glass-probe/src/main.rs` | pending | |
| 2 | T2: Measure what a swivel does | `examples/pose_log.rs`, `tools/turn_fit.py` | pending | |
| 3 | T3: `turn_gain` in glass-window | `examples/window/src/` | pending | |
| 4 | T4: Orientation filter (conditional) | `crates/glass-track/src/filter.rs` | pending | Only if T2 shows the lag; see the plan's thresholds. |
| 5 | T5: Live check, default, harvest | `README.md`, `context/` | pending | Needs the user. |

**Status values**: `pending` | `in-progress` | `done` | `blocked` | `skipped` | `invalid` —
the last three always carry a reason in the row's Notes cell.

## Evidence

| Date | What ran (command / build / input) | Result | Runs | Spread / notes |
|------|------------------------------------|--------|------|----------------|

## Notes / Deviations

## Follow-ups

| Follow-up | Why | Lands in |
|-----------|-----|----------|
