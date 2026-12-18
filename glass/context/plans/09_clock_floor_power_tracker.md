# Plan 09 — Clock floor vs power — Tracker

## Overview

- Status: 25% complete (1/4 tasks)
- Start date: 2026-12-17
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
| 1 | T1: SMC power sampler | `tools/smc_power.py` | done | `record` (0.5 s, finds `macsmc_hwmon` by name, labels as header) + `summary` (n/mean/median/p10/p90, `--skip`, `--cols`); 5 s smoke test n = 10 per column, values match a direct sysfs read; missing file / bad column / all skipped → message, exit 1; no `__pycache__`. Heatpipe tracks SoC load (1.12 → 5.26 W) but is a snapshot — plan revised: system power is primary. |
| 2 | T2: latency + power matrix over the clock floor | `captures/p09_t2_*/`, Evidence | pending | needs the user: laptop idle |
| 3 | T3: 10 000-frame confirmation (conditional on T2) | Evidence | pending | needs the user: decision on the default |
| 4 | T4: adopt the choice, document, harvest | `glassd/src/main.rs`, README, GOALS, RULES, `distilled.md` | pending | |

**Status values**: `pending` | `in-progress` | `done` | `blocked` | `skipped` | `invalid` —
the last three always carry a reason in the row's Notes cell.

## Evidence

| Date | What ran (command / build / input) | Result | Runs | Spread / notes |
|------|------------------------------------|--------|------|----------------|
| 2026-12-17 | T1: `taskset -c 0 smc_power.py record` for 63 s: 30 s idle, then `glassd --replay …still_90s.glassrec --replay-fps 29.29` (defaults: uclamp 1024 effective 1024, pinned 4/[5,6,7], PRelu rewritten), build `6606a3c-dirty` (untracked files only), `balanced`, AC; `captures/p09_t1_2026-12-17/` | idle (5–30 s): system **4.72 W** (sd 0.27), heatpipe 1.12 W (sd 0.11). glassd (38–62 s): system **10.55 W** (sd 0.27), heatpipe mean 5.26 W, sd 4.31, reads 1.0–12.8 W | 1 (calibration) | one value per SMC update (every 2nd 0.5 s row); heatpipe > system in 5 reads → not averaged like system power |

## Notes / Deviations

- **T1, Key Fact corrected:** the plan assumed "Heatpipe Power" is SoC power comparable with system power. It tracks SoC load, but each read is a near-instantaneous snapshot that catches either a 30 fps burst (up to 12.8 W) or the gap between frames (~1 W), and it exceeds the smoothed system figure in 5 of 24 reads. System power is the primary metric from T2 on (plan revised).
- **T1, size of the prize:** glassd tracking at 30 fps adds ~5.8 W of system power over idle on replay (no camera). T2 shows how much of that the clock floor causes.

## Follow-ups

| Follow-up | Why | Lands in |
|-----------|-----|----------|
