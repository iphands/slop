# Plan 05 — Inference performance on the M2 (meet G2) — Tracker

## Overview

- Status: 0% complete (0/10 tasks)
- Start date: — (set when T1 starts)
- Plan: `context/plans/05_inference_perf_m2.md`
- Evidence: `captures/p05_*` (gitignored) + the Evidence table below. M2 Air, Asahi aarch64,
  tuned `balanced` (schedutil) unless a row says otherwise. Pre-plan probe:
  `captures/p05_probe_2026-12-17/`.

## Resume Instructions

1. Read `../CLAUDE.md` (slop: git discipline), `CLAUDE.md`, `context/plans/RULES.md` (in full),
   then `05_inference_perf_m2.md`. Skim `context/ort.md`, the T9 entry in `context/distilled.md`,
   and the duty-cycle and summary-pipe entries in `context/pitfalls.md`.
2. Environment: models in `models/` (`tools/fetch_models.sh`); real-crop input
   `captures/frame_2026-12-17_centre_640x480.nv12`; `tuned-adm active` recorded with every
   measurement (the user's normal is `balanced`, do not change it). Use a private `GLASS_SOCKET`
   in the session scratchpad — the user may be running glassd on the default socket. Sample CPU
   frequency with the sampler pinned to cpu0.
3. Ordering: Wave 1 (T1 → T2 → T3 (may skip on T1's evidence) → T4), then Wave 2 (T5 first — it
   decides T8; T6 and T7 are independent; T9 after T6–T8; T10 last). T4, T6, T8, T9 need the
   human — ask at the start of each.
4. Restore the system state after the session: no lingering glassd/lm_timing you started (stop by
   pid), no changed tuned profile or sysfs knobs.
5. Gate test step: `set -o pipefail` with the failing-safe summary (P4 pitfall) — never a bare pipe.
6. Commit per task as `[glass][P5][T<n>][<topic>] <summary>`, with **this tracker's row in the same commit**.

## Open Unknowns

- `sched_setattr` in rustix 1.1? (T1)
- EAS keeps `uclamp.min`=1024 threads on the P-cores without pinning? (T1)
- p99 worse with uclamp 1024 in the probe — real or noise? (T1, plan Open Question 2)
- ORT source tag for `api-31`, build prerequisites, python 3.15 acceptance (T6)

## Progress

| # | Task | File / Module | Status | Notes |
|---|------|---------------|--------|-------|
| 1 | T1: scheduling helper + duty-cycle matrix | `glass-track/src/sched.rs`, `examples/lm_timing.rs` | pending | |
| 2 | T2: glassd sets `uclamp.min` by default | `glassd/src/main.rs` | pending | |
| 3 | T3: P-core placement by default (conditional) | `glassd/src/main.rs` | pending | |
| 4 | T4: live measurement after Wave 1 | tracker Evidence | pending | human: face in view |
| 5 | T5: per-op profile of the landmark model | `lm_timing --profile`, `tools/ort_profile_summary.py` | pending | |
| 6 | T6: ORT from source with XNNPACK | `tools/build_ort_xnnpack.sh`, `backend.rs` | pending | human: install build tools |
| 7 | T7: tract spike | `glass-track` feature `tract` | pending | |
| 8 | T8: model-level options (conditional on T5) | `tools/` | pending | human: python venv |
| 9 | T9: adopt the winner, measure live, G2 verdict | backend default, GOALS | pending | human: face in view |
| 10 | T10: docs and harvest | README, GOALS, `context/` | pending | |

**Status values**: `pending` | `in-progress` | `done` | `blocked` | `skipped` | `invalid` —
the last three always carry a reason in the row's Notes cell.

## Evidence

| Date | What ran (command / build / input) | Result | Runs | Spread / notes |
|------|------------------------------------|--------|------|----------------|
| 2026-12-17 | Pre-plan probe: `taskset -c 4-7 [uclamp_exec MIN] lm_timing $F --threads 4 --gap-ms 25`, release @ 3da494f tree, tuned `balanced`; `captures/p05_probe_2026-12-17/` | none: p50 9.06–9.14 ms; 1024: p50 5.63–5.66 ms; 512: p50 8.91–10.30 ms | 2 per setting | p99 noisy (1024: 12.6–13.3; one 512 run 44 ms) — not yet a P1-grade result; T1 repeats it |

## Notes / Deviations

## Follow-ups

| Follow-up | Why | Lands in |
|-----------|-----|----------|
