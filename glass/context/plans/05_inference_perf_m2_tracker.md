# Plan 05 — Inference performance on the M2 (meet G2) — Tracker

## Overview

- Status: 42% complete (5/12 tasks)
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
   the clip harness every later timing uses; **then T12** (distinct P-cores, the p99 fix); then T5 — it decides T8; T6 and T7 are independent;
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
| 3 | T3: P-core placement by default (conditional) | `glassd/src/main.rs` | skipped | Plan's skip condition met: T1 unpinned + 1024 p50 5.66 ms = pinned + 1024 5.67 ms (3 runs each). T2 live sample: all tracking threads on cpu4–7 unpinned. Reopens if T4's per-thread sampling catches the slow unpinned mode (T2 Notes, Follow-ups). **T4: the skip stands** for E-core placement (0 of 5887 thread samples on E-cores at 29.29 fps), but the slow mode is co-location *inside* the P-cluster, which `taskset -c 4-7` would not fix (Follow-ups). |
| 4 | T4: measurement after Wave 1, on replay | tracker Evidence | done | Replay, build 11e0101, `balanced`, AC (user approved, incl. 60/120 fps). 29.29 fps: p50 6.01–6.16 ms (3 × 1000), 10 000: p50 6.14 / p99 12.85 ms. Expected p50 miss: CONFIRMED (Wave 2's job). p99 < 8 ms in all runs: **REFUTED**, 3 of 4 runs at 12.85–16.20 ms, all from the 2.2× slow mode, which correlates with the main thread sharing a P-core with a landmark worker (all 4 slow 29.29 fps windows that have thread samples vs 1 of 94 fast windows at any rate). 60 fps: p99 6.85–7.09, no slow windows. A live attempt earlier that day was stopped by the user; no numbers kept. |
| 5 | T5: per-op profile of the landmark model | `lm_timing --profile`, `tools/ort_profile_summary.py` | pending | |
| 6 | T6: ORT from source with XNNPACK | `tools/build_ort_xnnpack.sh`, `backend.rs` | pending | human: install build tools |
| 7 | T7: tract spike | `glass-track` feature `tract` | pending | |
| 8 | T8: model-level options (conditional on T5) | `tools/` | pending | human: python venv |
| 9 | T9: adopt the winner, measure on replay, G2 verdict | backend default, GOALS | pending | replay (Plan 08) |
| 10 | T10: docs and harvest | README, GOALS, `context/` | pending | |
| 11 | T11: `lm_timing --clip` (runs before T5) | `examples/lm_timing.rs`, `tracker.rs` | done | Added by revision 2026-12-17 (user request). Code ca56480 (`Tracker::roi()`, `lm_timing --clip/--runs`). Measured (user approved): clip vs single frame within 5 % in all 6 same-round pairs (−3.7 … +3.1 %): **CONFIRMS**, the single frame is representative at p50; the clip stays the primary Wave 2 number per the plan. Watch item: the 2.2× slow mode **reproduces in `lm_timing`** at `--gap-ms 25` (75–732 of 2700 clip runs > 9 ms), never back to back (0 of 8100). |
| 12 | T12: distinct P-cores for the landmark-run threads (after T11, before T5) | `backend.rs`, `sched.rs`, `glassd/src/main.rs` | pending | Added by revision 2026-12-17 (user decision after T4) |

**Status values**: `pending` | `in-progress` | `done` | `blocked` | `skipped` | `invalid` —
the last three always carry a reason in the row's Notes cell.

## Evidence

| Date | What ran (command / build / input) | Result | Runs | Spread / notes |
|------|------------------------------------|--------|------|----------------|
| 2026-12-17 | T11: `taskset -c 4-7 lm_timing {--clip captures/rec_2026-12-17_still_90s.glassrec \| $F} --threads 4 --uclamp-min 1024 --gap-ms {0,25}`, code ca56480, `balanced`, AC every run, load 0.52–2.03; 3 interleaved rounds; `captures/p05_t11_2026-12-17/` (`t11_measure.sh`, `measure.log`) | p50 clip / frame, gap 0: 5.74 / 5.65, 6.64 / 6.55, 6.26 / 6.50 ms; gap 25: 5.77 / 5.60, 5.77 / 5.67, 5.73 / 5.73 ms. Clip p99: gap 0 5.77–6.72 ms; gap 25 12.41–15.41 ms. Clip runs > 9 ms: gap 0 0 / 0 / 0, gap 25 **732 / 119 / 75** of 2700 | 3 per cell (clip: 2700 timed runs each; frame: 300) | Same-round clip − frame: gap 0 +1.5, +1.5, −3.7 %; gap 25 +3.1, +1.7, −0.1 %. Pre-pass every clip run: `2700 frames, tracked 2700, re-detections 1`. Gap-0 p50 drifts by round (5.65–6.64 ms) in both modes alike: unexplained, requested/achieved clock not sampled |
| 2026-12-17 | T4 on replay, 29.29 fps: `glassd --replay captures/rec_2026-12-17_still_90s.glassrec --replay-fps 29.29` (defaults: `--uclamp-min 1024`, no taskset; log `effective=1024`), banner 11e0101, `glass-cat --count N --stats --timeout 10`, tuned `balanced`, AC, load 0.18–1.48, private socket; `captures/p05_t4_2026-12-17_replay/` (`t4_replay.sh`, `analyze.py`, `colocation.txt`) | 1000 × 3: p50 6.06 / 6.16 / 6.01 ms, p99 12.93 / 16.20 / 6.52 ms. **10 000: p50 6.14, p90 6.26, p99 12.85, max 23.41 ms.** Stage p50 (fast windows): warp ~316 µs, landmarks 5.61–5.76 ms, solve 8.5 µs | 3 × 1000 + 1 × 10 000 | 0 seq gaps, 0 drained in every run. Slow windows (landmark p50 12.28–12.46 ms): 3 of 21 in the 1000-packet runs, 2 of 69 in the 10 000 run (glassd windows, incl. the first ~5 s before glass-cat connects: r29_1000_3's one slow window is that one, hence its clean p99). glassd-named threads (main + 6 ORT workers; `glass-accept` excluded) on E-cores: 0 of 5887 samples |
| 2026-12-17 | T4 on replay, 60 and 120 fps (plan's optional rows), same build/script (`t4_replay.sh extra`), `balanced`, AC, load 1.55–5.23 (rose during the 120 fps rows) | 60 fps: p50 6.14 / 6.07 / 6.08, p99 7.09 / 7.05 / 6.85 ms; 0 of 12 windows slow. 120 fps: run 1 **overran** (delivered 74.4 Hz, 328 frames drained, p50 15.92 / p99 41.10 ms, one slow window with threads on E-cores); runs 2–3 p50 7.11 / 6.65, p99 8.38 / 7.37 ms (26 / 0 drained) | 3 × 1000 each | Requested P-clock ≥ 2.9 GHz in 100 % of 60/120 fps samples vs ~50 % at 29.29 fps. 120 fps landmarks 6.2–6.5 ms vs 5.7 at lower rates, unexplained. E-core samples: 60 fps 8 of 672; 120 fps 27 of 161 / 0 of 112 / 0 of 112 |
| 2026-12-17 | T4 slow-mode analysis (`colocation.txt`): per 5 s window, modal last-run CPU (`/proc/<pid>/task/*/stat` field 39) of thread 0 (main, ORT caller) and 4–6 (landmark pool; 1–3 = detector pool, by TID order = creation order, `pipeline.rs` loads detector first) | Main shares a CPU with a landmark worker in **4 of 4** slow 29.29 fps windows that have samples (the 5th, r29_1000_3's first window, predates the sampler) vs **1 of 94** fast windows at any rate (in that one, distinct in 89 % of samples). The other slow window (120 fps run 1) had distinct CPUs but run threads on E-cores, under overload | all runs' windows with ≥ 5 samples | Correlation, not proof: last-run CPU is a proxy for wake-up CPU. Frequency trace is the *requested* clock (`scaling_cur_freq` = `policy->cur`; the measured `cpuinfo_cur_freq` is root-only, `perf` not installed): slow windows requested more (3011–3194 MHz mean, 84–98 % ≥ 2.9 GHz) than fast ones (~2600 MHz, ~50 %), so a governor clock drop is ruled out; a hardware cap is not |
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
- **T4, slow mode explained (likely):** ORT runs each landmark inference as a parallel-for over the caller (glassd's main thread) plus 3 pool workers, with intra-op spinning on (`backend.rs:48`). With 4 P-cores and the threads sleeping between frames, wake-up placement prefers each thread's previous CPU; when the main thread and a worker end up on the same core, that core does two shards serially while a spinning worker competes for it. That fits the near-constant 2.2× (12.28–12.46 ms vs 5.6–5.8 ms) and the stickiness (whole 5 s windows; placement is stable once settled). Plan 08 T5's live slow window and T2's 12.7 ms live run look the same, so it is not a replay artefact. Pinning the 4 threads to distinct cores would test it directly (Follow-ups).
- **T4, `measure.log` wording:** the script's "tracking-thread samples on E-cores" counts all 7 glassd-named threads (main + 6 ORT workers), not only the tracking thread; `glass-accept` is excluded. The Evidence rows use the precise wording.
- **T4, glassd banner:** the release binary read `a7982dc` at HEAD 11e0101 (built before the P8 close and P5 revise commits); rebuilt before measuring, banner `11e0101` in every run log.
- **T11 result:** the clip and the single frame agree within 5 % at p50 in every same-round pair, so T1's single-frame numbers stand (not biased). Clip and frame track each other even when the whole round drifts (gap 0: 5.65 → 6.55 ms between rounds 1 and 2), so same-round pairing is what makes the comparison valid; any later A/B in Wave 2 should interleave the same way.
- **T11, slow mode in `lm_timing`:** with `--gap-ms 25` (threads sleep between runs) 75–732 of 2700 clip runs exceed 9 ms and p99 is 12.4–15.4 ms; back to back (spinning workers stay hot on their cores) 0 of 8100. `lm_timing` has one session (main + 3 workers) under `taskset -c 4-7`, no camera, no detector, no replay. This fits T4's co-location reading (placement is redone at every wake-up) and gives **T12 a fast harness**: `lm_timing --clip … --gap-ms 25`, with vs without `--pin-threads`, before the replay runs.
- **T11, clap pitfall:** `#[arg(requires = "clip")]` on `--runs` did nothing when `input` was given: clap waives a missing required argument when a present argument conflicts with it (`input` conflicts with `--clip`). Fixed by `conflicts_with = "input"` on `--runs`; both bad forms now exit 2 (checked).
- **T11, pre-pass ROI rule:** a frame's ROI is the one carried into its step, or on a re-detection frame the ROI after the step (the detector's own ROI is not exposed; the post-step ROI is the face in the same frame). The pre-pass sessions are dropped before the timed session loads, so their pools are gone during timing.
- **Gate note:** glassd's banner read `5fb3e64` (no `-dirty`) with unstaged edits. This is known (`distilled.md`, build.rs reruns only on HEAD/index/ref changes). T1 does not change glassd; for T2, stage before building so the banner proves the build.

## Follow-ups

| Follow-up | Why | Lands in |
|-----------|-----|----------|
| ~~Rule out a bimodal unpinned placement (T2's 12.7 ms run)~~ | ANSWERED (T4): not E-core placement and not a governor clock drop; correlates with main + landmark worker sharing a P-core (4/4 sampled slow windows vs 1/94 fast) | T4 (done) |
| **Fix the slow mode: keep the 4 landmark-run threads on distinct P-cores** | It alone breaks G2's p99 (12.85 ms vs < 8 ms over 10 000 frames; 6.52 ms in r29_1000_3, whose only slow window fell before glass-cat connected). Candidates: ORT `session.intra_op_thread_affinities` with the main thread pinned to the remaining P-core; intra-op spinning off; 3 threads. One change at a time, on replay | T12 (added 2026-12-17, user decision) |
| Measure the achieved clock, not the requested one | `scaling_cur_freq` is the governor's target; `cpuinfo_cur_freq` needs root, `perf` is not installed. Matters for the unexplained 120 fps landmark slowdown (6.2–6.5 ms at a requested 3204 MHz) | Only if a later task needs it (needs the user: root or `perf` install) |
| Battery cost of `uclamp.min` 1024 (P-cluster ≥ 2.9 GHz for 57–70 % of samples) | Plan Open Question 3; the clamp holds the clock through idle gaps | T4 Notes (power draw with/without, if the user wants it), else a later plan |
