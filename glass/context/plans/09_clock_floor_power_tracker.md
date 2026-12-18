# Plan 09 — Clock floor vs power — Tracker

## Overview

- Status: 0% complete (0/4 tasks)
- Start date: — (set when T1 starts)
- Plan: `context/plans/09_clock_floor_power.md`
- Evidence: `captures/p09_t<n>_<date>/` (gitignored). Environment: M2 Air, Asahi, tuned `balanced`,
  AC, replay of `captures/rec_2026-12-17_still_90s.glassrec` at 29.29 fps, laptop left idle by the
  user during T2/T3.

## Resume Instructions

1. Read `glass/CLAUDE.md` and `../CLAUDE.md`, `context/plans/RULES.md` (in full), then
   `09_clock_floor_power.md`. Skim `context/distilled.md` ("`uclamp.min` = 1024 …", "PRelu is
   ~64 % …") and Plan 05's tracker T1/T9 rows (`completed/05_inference_perf_m2_tracker.md`).
2. Environment: never change the tuned profile (the user switches it; `balanced` is the
   reference). Private `GLASS_SOCKET` in the scratchpad. Never stop a glassd you did not start.
   Samplers (`smc_power.py`, cpufreq) run pinned to cpu0.
3. Ordering: T1 → T2 → T3 (conditional on T2) → T4. **T2 and T3 are benchmarks: tell the user
   right before starting, and they keep the laptop idle until you report back.**
4. Restore the system state after the session (P2.4): no glassd or sampler left running.
5. Commit per task as `[glass][P9][T<n>][<topic>] <summary>`, with **this tracker's row in the same
   commit**.

## Progress

| # | Task | File / Module | Status | Notes |
|---|------|---------------|--------|-------|
| 1 | T1: SMC power sampler | `tools/smc_power.py` | pending | |
| 2 | T2: latency + power matrix over the clock floor | `captures/p09_t2_*/`, Evidence | pending | needs the user: laptop idle |
| 3 | T3: 10 000-frame confirmation (conditional on T2) | Evidence | pending | needs the user: decision on the default |
| 4 | T4: adopt the choice, document, harvest | `glassd/src/main.rs`, README, GOALS, RULES, `distilled.md` | pending | |

**Status values**: `pending` | `in-progress` | `done` | `blocked` | `skipped` | `invalid` —
the last three always carry a reason in the row's Notes cell.

## Evidence

| Date | What ran (command / build / input) | Result | Runs | Spread / notes |
|------|------------------------------------|--------|------|----------------|

## Notes / Deviations

## Follow-ups

| Follow-up | Why | Lands in |
|-----------|-----|----------|
