# Plan 05 — Inference performance on the M2 (meet G2) — Tracker

## Overview

- Status: 27% complete (3/11 tasks)
- Start date: 2026-12-17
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
3. Ordering: Wave 1 (T1 → T2 → T3 (may skip on T1's evidence) → T4), then Wave 2 (**T11 first**:
   the clip harness every later timing uses; then T5 — it decides T8; T6 and T7 are independent;
   T9 after T6–T8; T10 last). Ask the user before every measurement set; `balanced` first. T4 and T9 run on Plan 08's
   replay (no human; revised 2026-12-17). T6 and T8 need the human; ask at the start of each.
4. Restore the system state after the session: no lingering glassd/lm_timing you started (stop by
   pid), no changed tuned profile or sysfs knobs.
5. Gate test step: `set -o pipefail` with the failing-safe summary (P4 pitfall) — never a bare pipe.
6. Commit per task as `[glass][P5][T<n>][<topic>] <summary>`, with **this tracker's row in the same commit**.

## Open Unknowns

- ~~`sched_setattr` in rustix 1.1? (T1)~~ RESOLVED (T1): not in rustix 1.1.6 (only `sched_setaffinity`, `rustix-1.1.6/src/thread/sched.rs:127`); `libc::syscall(SYS_sched_setattr)` with our own VER1 struct.
- ~~EAS keeps `uclamp.min`=1024 threads on the P-cores without pinning? (T1)~~ RESOLVED (T1): yes. Unpinned + 1024 p50 5.66 ms = pinned + 1024 5.67 ms (3 runs each).
- ~~p99 worse with uclamp 1024 in the probe — real or noise? (T1, plan Open Question 2)~~ RESOLVED (T1): not reproduced. With 1024, p99 is 5.86–6.20 ms over 6 runs, vs 9.56–10.43 ms without a clamp; the probe's tail was noise.
- ORT source tag for `api-31`, build prerequisites, python 3.15 acceptance (T6)

## Progress

| # | Task | File / Module | Status | Notes |
|---|------|---------------|--------|-------|
| 1 | T1: scheduling helper + duty-cycle matrix | `glass-track/src/sched.rs`, `examples/lm_timing.rs` | done | 6 `sched` tests pass; `lm_timing --uclamp-min 1024` → `uclamp.min 1024 (effective 1024)`, pool threads inherit. Matrix (3 runs/cell, `balanced`, AC): 1024 → 5.67 ms p50, within 1.4 % of the 5.59 ms full-clock reference: CONFIRMS. Unpinned + 1024 = pinned: T3 to be skipped. 768 is 23 % slower (not < 5 %), so the default is **1024**. |
| 2 | T2: glassd sets `uclamp.min` by default | `glassd/src/main.rs` | done | `--uclamp-min` (default 1024, range 0..=1024, set before `Pipeline::load`; log reads back requested + effective). Live, banner `71dfc10-dirty`: default → hot thread + 6 ORT pool threads (2 sessions × 3) at 1024/1024, `glass-accept` 0/0; `--uclamp-min 0` → all 0; 768 → 768; `--fake` sets nothing; 1025 rejected by clap. RULES gate step 6 now checks the log line. |
| 3 | T3: P-core placement by default (conditional) | `glassd/src/main.rs` | skipped | Plan's skip condition met: T1 unpinned + 1024 p50 5.66 ms = pinned + 1024 5.67 ms (3 runs each). T2 live sample: all tracking threads on cpu4–7 unpinned. Reopens if T4's per-thread sampling catches the slow unpinned mode (T2 Notes, Follow-ups). |
| 4 | T4: measurement after Wave 1, on replay | tracker Evidence | pending | Unblocked 2026-12-17: Plan 08 done (replay + clips; ask the user before running, `balanced` first). A live attempt on 2026-12-17 was stopped by the user partway through run 1; no numbers kept. The plan is revised so this runs on replay without a human. |
| 5 | T5: per-op profile of the landmark model | `lm_timing --profile`, `tools/ort_profile_summary.py` | pending | |
| 6 | T6: ORT from source with XNNPACK | `tools/build_ort_xnnpack.sh`, `backend.rs` | pending | human: install build tools |
| 7 | T7: tract spike | `glass-track` feature `tract` | pending | |
| 8 | T8: model-level options (conditional on T5) | `tools/` | pending | human: python venv |
| 9 | T9: adopt the winner, measure on replay, G2 verdict | backend default, GOALS | pending | replay (Plan 08) |
| 10 | T10: docs and harvest | README, GOALS, `context/` | pending | |
| 11 | T11: `lm_timing --clip` (runs before T5) | `examples/lm_timing.rs`, `tracker.rs` | pending | Added by revision 2026-12-17 (user request) |

**Status values**: `pending` | `in-progress` | `done` | `blocked` | `skipped` | `invalid` —
the last three always carry a reason in the row's Notes cell.

## Evidence

| Date | What ran (command / build / input) | Result | Runs | Spread / notes |
|------|------------------------------------|--------|------|----------------|
| 2026-12-17 | T1 matrix: `[taskset -c 4-7] lm_timing $F --threads 4 --gap-ms 25 [--uclamp-min N]`, real crop, build 225a494, tuned `balanced`, AC every run, 0 `Elec Cause` events 14:49–15:04; cpufreq sampler on cpu0; `captures/p05_t1_2026-12-17/` (`t1_matrix.sh`, `summarize.py`) | p50 mean pinned / unpinned: none 9.18 / 22.40 ms; 768 6.98 / 6.99; **1024 5.67 / 5.66**. p99 mean: none 9.86 / 23.32; 768 7.06 / 7.80; 1024 5.96 / 6.02 | 3 per cell, interleaved rounds | p50 ranges: none 9.01–9.28 / 22.26–22.65; 768 6.95–7.00 / 6.85–7.11; 1024 5.67–5.68 / 5.65–5.67. P-cluster median 1704 (none, pinned) / 2568 (768) / 3204 MHz (1024); share of samples ≥ 2.9 GHz: 1024 57–70 %, 768 3–9 % |
| 2026-12-17 | T2 smoke runs (not a measurement): glassd default `--uclamp-min 1024`, face in view, `glass-cat --count 150 --stats`, build 71dfc10-dirty (T2 code staged), `balanced`, AC | unpinned: p50 **12.72** ms (landmarks 12.38), then 5.97, 6.01, 5.93 ms (landmarks 5.62, 5.67, 5.57); `taskset -c 4-7`: 6.04 ms (landmarks 5.68) | 4 unpinned + 1 pinned × 150 packets | first unpinned run an unexplained outlier (detect 13.9 ms, everything ~2.2× slower; no power/tuned/thermal event); unpinned thread CPUs sampled in a later run: all tracking threads on cpu4–7 |
| 2026-12-17 | T1 references: `lm_timing $F --threads 4 --gap-ms 0`, no clamp, same build/env | pinned p50 5.59 / p99 5.63 ms; unpinned 5.94 / 6.05 ms | 1 per pinning (reference, as planned) | P-cluster ≥ 2.9 GHz in 99.6–99.7 % of samples |
| 2026-12-17 | Pre-plan probe: `taskset -c 4-7 [uclamp_exec MIN] lm_timing $F --threads 4 --gap-ms 25`, release @ 3da494f tree, tuned `balanced`; `captures/p05_probe_2026-12-17/` | none: p50 9.06–9.14 ms; 1024: p50 5.63–5.66 ms; 512: p50 8.91–10.30 ms | 2 per setting | p99 noisy (1024: 12.6–13.3; one 512 run 44 ms) — not yet a P1-grade result; T1 repeats it |

## Notes / Deviations

- **T1, Key Fact correction:** the plan says `libc` has no `sched_attr` struct. libc 0.2.191 does have one (`src/unix/linux_like/linux/mod.rs:970`), but it is the 48-byte VER0 layout, with no `sched_util_min/max` fields, so the plan's own 56-byte `#[repr(C)]` struct is still needed. libc supplies `SYS_sched_setattr` and the `SCHED_FLAG_*` constants.
- **T1, Key Fact confirmed:** every cgroup level from `user.slice` down to the tmux scope under `user@1000.service/app.slice` has `cpu.uclamp.min` = 0.00 and `cpu.uclamp.max` = `max` (2026-12-17); nothing caps the clamp.
- **T1, environment:** at 14:33 on 2026-12-17 `tuned-adm active` reported `throughput-performance` (both policies governor `performance`, P-cluster at 3204 MHz), not the user's normal `balanced`. Under that governor uclamp has nothing to fix, so the matrix waits for `balanced`. Not changed by this session.
- **T1 result:** the default for T2 is **1024**. The plan's rule picks 768 only if 768 and 1024 are within 5 % of each other; they are 23 % apart (6.98 vs 5.67 ms).
- **T1, power (plan Open Question 3):** with 1024, the P-cluster stays at ≥ 2.9 GHz for 57–70 % of samples, even though the model is busy only ~18 % of each cycle: it holds the clock through most idle gaps. That is more power than the plan assumed. A battery measurement remains a follow-up.
- **T1, unpinned without a clamp is 22.4 ms in `lm_timing`** vs 17.4 ms for glassd in Plan 04 T9. Different harnesses (lm_timing's 25 ms sleep vs glassd's camera wait), so not comparable; recorded, not interpreted.
- **T2, unexplained slow run:** the first unpinned live check after T2 ran at p50 12.7 ms, with landmarks sustained at 12.4 ms over 144 frames. The next three unpinned runs and one pinned run gave 5.9–6.0 ms. tuned stayed `balanced`, power stayed on AC, and the journal shows no thermal or power event. Thread placement was not sampled during the slow run, so a bimodal EAS placement (pool threads sometimes on E-cores) can't be ruled out. T4 samples per-thread CPU (`/proc/<pid>/task/*/stat` field 39) on every run, so T3's skip is decided on live data, not only on T1's `lm_timing` result.
- **T2, accept thread:** `Server::bind` spawns `glass-accept` after the clamp is set, so it resets its own clamp to 0 (`crates/glassd/src/server.rs`). It sleeps in `accept()` and must not boost the cluster when a client connects.
- **Revision (2026-12-17):** the user stopped T4's live run (`captures/p05_t4_2026-12-17/`, partial run1000_1 only, not used) and asked for recorded frames instead of sitting at the camera. Plan 08 adds `glassd --replay`, and T4/T9 are revised to use it (`[P5][revise]` commit).
- **Decision (user, 2026-12-17): `balanced` stays the reference profile for every Plan 05 number; no worst-case runs (power-saver, battery, thermal).** Asked after proposing power-saver benchmarks. On this M2, tuned `powersave` keeps `schedutil` with no frequency cap; it only sets `cpufreq/boost` = 0, whose effect is unmeasured. Any benchmark first checks `tuned-adm active` = `balanced`, and the user switches it; the session never changes it.
- **Gate note:** glassd's banner read `5fb3e64` (no `-dirty`) with unstaged edits. This is known (`distilled.md`, build.rs reruns only on HEAD/index/ref changes). T1 does not change glassd; for T2, stage before building so the banner proves the build.

## Follow-ups

| Follow-up | Why | Lands in |
|-----------|-----|----------|
| Rule out a bimodal unpinned placement (T2's 12.7 ms run) | One unexplained slow unpinned run; T3's skip depends on unpinned = pinned live. **Recurs** (Plan 08 T5, 2026-12-17): whole 5 s windows at ~12.4 ms landmarks, in 6 of 21 replay windows and 1 of 7 live windows | T4 on replay: sample per-thread CPU and P/E-cluster frequency each run; if it is placement, T3 is done, not skipped |
| Battery cost of `uclamp.min` 1024 (P-cluster ≥ 2.9 GHz for 57–70 % of samples) | Plan Open Question 3; the clamp holds the clock through idle gaps | T4 Notes (power draw with/without, if the user wants it), else a later plan |
