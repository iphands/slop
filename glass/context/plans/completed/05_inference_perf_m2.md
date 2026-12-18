# Plan 05 — Inference performance on the M2 (meet G2)

> **Status**: done
> **Created**: 2026-12-17
> **Revised**: 2026-12-17 — T4 and T9 run on `glassd --replay` of a recorded clip (Plan 08) instead of a person at the webcam (user request after T4 was stopped); Plan 05 now depends on Plan 08.
> **Revised**: 2026-12-17 — added T12, pin the landmark-run threads to distinct P-cores (user decision after T4 found the 2.2× slow mode correlates with the main thread sharing a P-core with a pool worker).
> **Revised**: 2026-12-17 — added T11, `lm_timing --clip` (user request): Wave 2 timings and parity run over every frame of the recorded still clip with tracker-derived ROIs, with the single-frame number kept alongside for continuity.
> **Depends on**: Plan 04, Plan 08
> **Goal**: Bring glassd's live capture→publish latency on the M2 to G2 (p50 < 5 ms, p99 < 8 ms) under the user's normal tuned `balanced` profile.
> **Agent**: implementation agent

---

> **Before writing any code, re-read `context/plans/RULES.md` in full.**
> For historical context, completed plans live in `context/plans/completed/`.

---

## TL;DR

**What**: Stop the landmark model from running at idle clocks (uclamp + P-core placement), then
make the model itself faster (XNNPACK source build, tract, model-level rewrites), measuring every
step against Plan 04's baseline.

**Deliverables**:
1. A shared scheduling helper (`uclamp.min`, P-core detection) used by glassd and `lm_timing`.
2. glassd sets `uclamp.min` (and, if still needed, P-core affinity) by default, with flags to turn it off.
3. A per-op profile of the landmark model at full clock.
4. An opt-in `xnnpack` build of glass-track linked against a from-source ONNX Runtime, measured.
5. A tract spike and (if the profile justifies it) a model-level rewrite, both measured with output parity.
6. Live G2 measurements after each wave (3 runs × 1000 packets + one 10 000-frame run), a G2 verdict and docs.

**Estimated effort**: Large (3 days) — the ORT source build alone is hours of compile.

---

## Scope

**In**: `crates/glass-track/` (backend, examples, a new scheduling module), `crates/glassd/src/main.rs`,
`Cargo.toml` features, `tools/`, docs and `context/`.
**Out**: the packet layout, the pose solver, the filter, the window client, x86/NVIDIA (a tracker
follow-up of Plan 04). If a fix needs to cross this line, **stop** and record the blocker in the
tracker instead of expanding scope.

---

## Context

Plan 04 T9 refuted G2 on the M2: pinned capture→publish p50 9.1–9.4 ms, and the landmark model is
almost all of it (8.75–9.03 ms). The model costs 5.6 ms when the P-cluster is clocked up and ~9 ms at
a 30 fps duty cycle, because under schedutil the cluster drops to ~1.7 GHz in the 25 ms idle gaps
between frames and does not ramp up within the ~6 ms of work. Unpinned it is worse (17.4 ms):
the work lands on E-cores. Sources: `completed/04_face_tracking_tracker.md` (T9 Evidence, Notes,
Follow-ups), `distilled.md` (T9 latency entry), `pitfalls.md` (duty-cycle benchmark entry),
`ort.md`, `../../context/high_level.md` (inference runtimes).

The user keeps the laptop on tuned `balanced` and declined a `performance` A/B (2026-12-17), so
the fix must work under `balanced` and must not need root.

### Pre-Identified Bug/Issue

A cheap probe (2026-12-17) already shows the clock half of the problem is fixable without root.
`uclamp_exec` is a 30-line C wrapper that calls `sched_setattr(SCHED_FLAG_UTIL_CLAMP_MIN)` on itself
and `exec`s the command, so every thread inherits the clamp (source and output in
`captures/p05_probe_2026-12-17/`):

```bash
$ tuned-adm active
Current active profile: balanced
$ taskset -c 4-7 [uclamp_exec MIN] target/release/examples/lm_timing $F --threads 4 --gap-ms 25
uclamp none :   real face crop               p50   9142 us  p99  12544 us
uclamp 1024 : uclamp.min=1024 set (unprivileged)   real face crop               p50   5662 us  p99  13292 us
uclamp 512  : uclamp.min=512 set (unprivileged)   real face crop               p50   8911 us  p99   9216 us
uclamp none :   real face crop               p50   9056 us  p99  10162 us
uclamp 1024 : uclamp.min=1024 set (unprivileged)   real face crop               p50   5627 us  p99  12611 us
uclamp 512  : uclamp.min=512 set (unprivileged)   real face crop               p50  10303 us  p99  44079 us
```

(`$F` = `captures/frame_2026-12-17_centre_640x480.nv12`.) `uclamp.min=1024` gives back the
full-clock p50 at a 30 fps duty cycle; 512 does nothing. The p99 column is noisy (one 44 ms
outlier) and is **not** yet understood: see Open Question 2. One run each; T1 does it properly.

### Prior Measurements

| Source | Metric | Result | Runs | Spread |
|--------|--------|--------|------|--------|
| P4 tracker T9, `captures/t9_2026-12-17/` | capture→publish, `taskset -c 4-7`, 4 threads | p50 9.1–9.4 ms, p99 9.6–9.9 ms | 3 × 1000 | ±0.15 ms p50 |
| same | capture→publish, `taskset -c 4-7`, 2 threads | p50 12.0 ms, p99 12.4 ms | 3 × 1000 | — |
| same | capture→publish, unpinned, 4 threads | p50 17.4 ms | 3 × 1000 | — |
| same, glassd stage timings | warp / landmarks / solve | 0.30 ms / 8.75–9.03 ms / 12 µs | 3 | — |
| P4 tracker, `lm_timing --gap-ms 0` vs `--gap-ms 25` | landmarks, real crop, pinned, 4 threads | 5.6 ms @ 3204 MHz vs 8.6–8.9 ms @ 1704 MHz | 3 + 3 | — |
| P4 tracker T1 Evidence, `examples/infer` | landmarks, constant 0.5 input, pinned, 4 threads | p50 3.25–3.56 ms | 3 | constant input ~1.7× faster than real crops: never benchmark with it |

### Why [Approach]

**Clocks first, then the model.** The probe shows ~3.5 ms of the gap is frequency, not compute, and
it costs one syscall. Making the model faster at the wrong clock would be measured against a moving
baseline. Wave 1 fixes the clock; Wave 2 attacks the remaining 5.6 ms.

**`uclamp.min` per task, not a governor change.** Rejected: switching tuned to `performance` or
raising `scaling_min_freq` (needs root, changes the whole machine, the user declined it); a
busy-spin "pre-frame wake-up" (burns a core continuously, and the clock still has to ramp). uclamp
raises the clock only while glassd's threads are runnable, so idle power is unchanged.

**XNNPACK by source build** (the user chose to include it, 2026-12-17) because no prebuilt Linux ORT
has it, and its NEON kernels are the usual win for small mobile convnets. **tract** is the pure-Rust
alternative the Backend trait was built for. Both are compared against the same `lm_timing` real-crop
harness at the same clock.

### Key Facts

| Fact | Value | How confirmed |
|---|---|---|
| Kernel uclamp support | `CONFIG_UCLAMP_TASK=y`, `CONFIG_UCLAMP_TASK_GROUP=y`, 5 buckets; `sched_util_clamp_min/max` = 1024/1024 | `zcat /proc/config.gz`, `/proc/sys/kernel/sched_util_clamp_*`, 2026-12-17 |
| Unprivileged `sched_setattr(UTIL_CLAMP_MIN=1024)` on self | allowed; children and threads inherit it | `uclamp_exec` probe above, 2026-12-17 |
| cgroup limit on uclamp | `user.slice/cpu.uclamp.max` = `max` (no cap); the tmux scope is under `user@1000.service/app.slice` | `cat /sys/fs/cgroup/user.slice/cpu.uclamp.max`, `/proc/self/cgroup`, 2026-12-17; the app.slice levels below are unchecked — confirm in T1 |
| Per-thread clamp is observable | `/proc/<pid>/task/<tid>/sched` prints `uclamp.min` and `effective uclamp.min` | `grep uclamp /proc/self/sched`, 2026-12-17 |
| EAS is on | `/proc/sys/kernel/sched_energy_aware` = 1; `cpu_capacity` cpu0 = 571, cpu4 = 1024; both policies schedutil | `cat`, 2026-12-17 |
| EAS places a task with `uclamp.min` = 1024 only on max-capacity CPUs (uclamp_min counts in "task fits CPU") | expected, so uclamp may make pinning unnecessary | unconfirmed (recollection of `kernel/sched/fair.c` `util_fits_cpu`) — confirm in T1 (unpinned + uclamp run) |
| P-cluster frequencies | 660 … 3204 MHz (14 steps); schedutil `rate_limit_us` = 93 | `/sys/devices/system/cpu/cpufreq/policy4/`, 2026-12-17 |
| glassd's thread model | ORT intra-op pool threads are created in `Session::builder…commit_from_file` (inside `Pipeline::load`); the hot thread is the main thread; `--cpu N` pins only the hot thread, after load | `crates/glassd/src/main.rs:190-221` [REPO] |
| Pinning in T9 | the whole process under `taskset -c 4-7` (not `--cpu`) | `captures/t9_2026-12-17/t9_measure.sh:32` [REPO] |
| `sched_setattr` binding | not in rustix 1.1 (unconfirmed); `libc` has `SYS_sched_setattr` but no `sched_attr` struct, so define it `#[repr(C)]` (size 56, `sched_util_min/max` at offsets 48/52) | struct layout from the probe's C struct, compiled 2026-12-17; rustix — confirm in T1 |
| ort `xnnpack` feature | `ort/xnnpack` → `ort-sys/xnnpack` (EP registration only; the library must contain it) | `ort-2.0.0-rc.15/Cargo.toml:225`, `ort-sys …/Cargo.toml:120`, 2026-12-17 |
| Linking a custom ORT | `ORT_LIB_LOCATION` (+ `ORT_LIB_PROFILE`, `ORT_PREFER_DYNAMIC_LINK`) in ort-sys's build script | `ort-sys-2.0.0-rc.15/build/vars.rs:5-10`, 2026-12-17 |
| ORT version glass uses | `ort =2.0.0-rc.15`, feature `api-31` → ORT 1.31 binaries | `Cargo.toml:42` [REPO]; the exact source tag to build — confirm in T6 |
| ORT source-build prerequisites | cmake, ninja not installed; python 3.15.2, gcc 16.2.1, 258 GB free, 8 cores | `which`, `df`, 2026-12-17. ORT's minimum cmake version and whether python 3.15 is accepted by `build.py` — confirm in T6 |
| XNNPACK EP threading | XNNPACK runs its own thread pool; ORT docs advise session intra-op threads = 1 and setting the EP's `intra_op_num_threads` | unconfirmed [DOC recollection] — confirm in T6 |
| Python `onnx` / `onnxruntime` | not installed | `python3 -c "import onnx"` → ModuleNotFoundError, 2026-12-17 |
| PINTO archive variants | the archive is 18.6 MB; only `face_landmarks_detector_1x3x256x256.onnx` is extracted; other files in it unlisted | P4 plan Key Facts; full listing — confirm in T8 |
| Tuned profile | `balanced` (the user's normal; declined a `performance` A/B) | `tuned-adm active`, user, 2026-12-17 |

### Rejected Claims

- **"More threads will fix it."** 2 → 4 threads took p50 from 12.0 to 9.2 ms in T9; the rest of
  the gap is the clock (probe above), not parallelism. Do not chase 6–8 threads first: the E-cores
  are half the speed and would become the straggler.
- **"512 is enough headroom."** The probe shows `uclamp.min=512` buys nothing (8.9–10.3 ms): the
  request maps to roughly the same OPP schedutil already picks.
- **"Constant-input timings show the model is already 3.3 ms."** Constant inputs run ~1.7×
  faster than real crops (P4 pitfall). Every number in this plan comes from real crops.

---

## Step-by-Step Tasks

### Wave 1 — clocks and placement (no new dependencies)

Wave 1 exits when T4's live numbers are in the tracker Evidence.

### T1: scheduling helper + duty-cycle matrix in `lm_timing`

**File**: `crates/glass-track/src/sched.rs` (*new*), `crates/glass-track/src/lib.rs`,
`crates/glass-track/examples/lm_timing.rs`, `crates/glass-track/Cargo.toml`

**What to do**:
- `sched.rs`: `pub fn set_uclamp_min(value: u32) -> io::Result<()>` (calling thread; `sched_setattr`
  with `KEEP_POLICY | KEEP_PARAMS | UTIL_CLAMP_MIN`, `#[repr(C)] struct SchedAttr` with a
  `const` size assert of 56) and `pub fn perf_cpus() -> Vec<usize>` (the CPUs whose
  `/sys/devices/system/cpu/cpu*/cpu_capacity` is the maximum; fallback `cpufreq/cpuinfo_max_freq`;
  empty if neither exists). Linux-only behind `cfg(target_os = "linux")`, a no-op `Unsupported`
  error elsewhere. Check rustix first; use `libc::syscall` only if rustix lacks it.
- Unit tests: `perf_cpus()` on this machine returns `[4, 5, 6, 7]` only when run here, so test the
  parser on a fake sysfs dir (temp dir with `cpuN/cpu_capacity` files); `set_uclamp_min(0)` succeeds
  and `/proc/thread-self/sched` then reads `uclamp.min … 0`.
- `lm_timing --uclamp-min N`: call `set_uclamp_min` **before** the session loads (so ORT's pool
  threads inherit) and print the value read back from `/proc/thread-self/sched`.
- Run the matrix under `balanced`, real crop, `--threads 4 --gap-ms 25`, **3 runs each**:
  `--uclamp-min` {none, 768, 1024} × {`taskset -c 4-7`, unpinned}. Also one `--gap-ms 0` run per
  pinning as the full-clock reference. Sample the P-cluster frequency with the sampler **pinned to
  cpu0** (P4 pitfall). Raw output to `captures/p05_t1_2026-12-17/`.

**Before** (`crates/glass-track/examples/lm_timing.rs`):
```rust
    #[arg(long, default_value_t = 0)]
    gap_ms: u64,
```

**After**: an extra `#[arg(long)] uclamp_min: Option<u32>` applied before `OrtBackend::load`.

**Verify**:
```bash
cargo test -p glass-track sched -- --nocapture                         # → fake-sysfs parse + uclamp 0 round trip pass
target/release/examples/lm_timing $F --threads 4 --gap-ms 25 --uclamp-min 1024 | grep uclamp   # → "uclamp.min 1024 (effective 1024)"
# project gate 1–3 (+ 4–5 unchanged code paths, run anyway)
```

**Expected observation** (written 2026-12-17, before running):
- **Confirms if**: pinned + 1024 → p50 within 10 % of the `--gap-ms 0` reference (~5.6 ms) in all 3
  runs, cluster at ≥ 2.9 GHz while the model runs.
- **Also confirms (placement)**: unpinned + 1024 → the same p50 as pinned + 1024 ± 10 % (EAS keeps the
  clamped threads on P-cores) — then T3 is `skipped`.
- **Refutes if**: pinned + 1024 stays > 8 ms in any run (the probe was a fluke), or `sched_setattr`
  fails unprivileged here.
- **Within noise if**: 768 vs 1024 differ by < 5 % — then 768 is the default (less power).

**Commit**: `[glass][P5][T1][track] add uclamp/P-core helper and lm_timing --uclamp-min; record the duty-cycle matrix` — *commit before marking done (Rule B), tracker row in the same commit.*

### T2: glassd sets `uclamp.min` by default

**File**: `crates/glassd/src/main.rs`, `README.md` (*Configuration* / flags), `glass.example.toml` if
the value is configurable there

**What to do**: add `--uclamp-min <N>` (default = the value T1 settled, `0` = off). Apply it on the
main thread **before** `Pipeline::load` so ORT's intra-op pool inherits it; log
`tracing::info!(uclamp_min, "hot path clock floor set")`, or `warn!` with the error and carry on.
The accept thread is spawned later by `Server::bind` and would inherit it too: reset it to 0 there
(or document why not). In `--fake` mode do nothing.

**Before** (`crates/glassd/src/main.rs`):
```rust
            let opts = OrtOptions {
                intra_threads: args.threads.max(1),
                spinning: true,
            };
            let p = Pipeline::load(
```

**After**: `glass_track::sched::set_uclamp_min(args.uclamp_min)` (logged) immediately before
`let opts = OrtOptions {`.

**Verify**:
```bash
GLASS_SOCKET=$S/p5.sock target/release/glassd & sleep 3
for t in /proc/$!/task/*; do echo "$(cat $t/comm) $(grep '^uclamp.min' $t/sched)"; done   # → glassd + ORT pool threads at N; accept thread 0
kill $!   # (by pid — only the one started here)
# project gate 1–5
```
Expected: every ORT worker thread and the hot thread report `uclamp.min N`; `--uclamp-min 0`
reports 0 everywhere; the log line is present.

**Commit**: `[glass][P5][T2][glassd] set uclamp.min on the hot path by default` — *tracker row in the same commit.*

### T3: P-core placement by default (conditional on T1)

**File**: `crates/glassd/src/main.rs`, `README.md`

**What to do**: **Skip with T1's evidence** if unpinned + uclamp matched pinned + uclamp. Otherwise:
before `Pipeline::load`, set the process affinity to `sched::perf_cpus()` (threads created after
inherit it); keep `--cpu N` as the hot-thread override; add `--no-pin` to disable. Log the CPU set.

**Before**: the `if let Some(cpu) = args.cpu { … sched_setaffinity … }` block at
`crates/glassd/src/main.rs:214-222`.

**Verify**:
```bash
GLASS_SOCKET=$S/p5.sock target/release/glassd & sleep 3; taskset -apc $! | sort -u -k6   # → all threads 4-7
# project gate 1–5
```

**Commit**: `[glass][P5][T3][glassd] pin the tracking threads to the performance cores by default` — *tracker row in the same commit.*

### T4: measurement after Wave 1, on replay (no human; needs Plan 08)

**File**: tracker Evidence; `captures/p05_t4_<date>/`

**What to do**: `captures/p05_t4_2026-12-17/t4_measure.sh`, adapted to run glassd with its
**new defaults** (no `taskset`) plus `--replay <Plan 08 still clip> --replay-fps 29.29` (the
measured live rate), `balanced`, no human. 3 runs × `glass-cat --count 1000 --stats`, then one
10 000-frame run (G2's own measure). Record stage timings from glassd's log, the tuned profile, load
average, P-cluster frequency (sampler on cpu0) and per-thread CPU placement (decides whether T3's
skip stands). Optional extra rows: `--replay-fps 60` and `120` (duty-cycle effect), 3 runs each.
Never stop the user's glassd; use a private `GLASS_SOCKET`. Before Plan 08 lands, T4 is `blocked`.

**Verify**: the Evidence rows exist, with runs and spread; `glassd` log shows the commit SHA of the
build under test (Rule A.3) and the replay banner (clip + fps). The verdict cites Plan 08 T5's
replay-vs-live parity.

**Expected observation**:
- **Confirms (p99)** if p99 < 8 ms in all runs: landmarks ≈ 5.6 ms + warp 0.3 + overhead ≈ 0.4.
- **Expected miss (p50)**: p50 ≈ 6.0–6.5 ms, still above 5 ms — Wave 2's job.
- **Refutes if** p50 > 8 ms: uclamp is not reaching the threads that do the work (check T2's
  per-thread listing again under load).

**Commit**: `[glass][P5][T4][measure] record replay latency with uclamp defaults (3 runs + 10 000 frames)` — *tracker row in the same commit.*

### Wave 2 — the model itself

Wave 2 exits when T9 picks the backend/model and records live numbers.

**Input for every Wave 2 timing (revised 2026-12-17):** `lm_timing --clip <Plan 08 still clip>`
(T11) gives the primary number. The single-frame `$F` number is reported alongside it for
continuity with T1 and Plan 04. Parity checks (T6–T8) compare landmarks over every 30th clip frame
(max px difference), not one crop. **Ask the user before each measurement set**, and check
`tuned-adm active` = `balanced` first.

### T11: `lm_timing --clip`: time the landmark model over a recorded clip (before T5)

*Numbered T11 because tasks are never renumbered; it runs first in Wave 2.*

**File**: `crates/glass-track/examples/lm_timing.rs`, `crates/glass-track/src/tracker.rs`

**What to do**:
- `Tracker::roi(&self) -> Option<Roi>`: a read-only getter for the ROI the next frame will use.
- `lm_timing --clip <file.glassrec> [--runs N]`. `input` (the single frame) becomes optional; give
  exactly one of the two.
  1. **Pre-pass** (untimed): load the clip (`glass_capture::Clip::load`), run a `Tracker`
     (detector + landmarks, the same models) forward over every frame, and record the ROI each
     frame's landmark run used: the tracker's ROI before the step, or, for a re-detection frame, the
     ROI after it. Print `clip: <n> frames, tracked <t>, re-detections <r>`.
  2. **Timed loop**: for run `i` (default `N` = frames, so each frame once), warp frame `i mod n`
     with its ROI into the input buffer (**outside** the timed region), honour `--gap-ms`, then time
     `run()` only. Report the p50/p99 line as `clip (<n> frames)`. `--uclamp-min` applies as today.
- Without `--clip`, the output is unchanged (T1's matrix stays reproducible).

**Verify**:
```bash
lm_timing --clip captures/rec_2026-12-17_still_90s.glassrec --threads 4 --uclamp-min 1024 --runs 300 --gap-ms 0
# → "clip: 2700 frames, tracked 2700 (or 2699), re-detections 0–1"; a p50 line; no panic
# project gate 1–4
```
Then, **after asking the user** (`balanced`, AC): 3 runs each of `--clip` and the single frame `$F`
at `--uclamp-min 1024`, `--gap-ms 0` and `--gap-ms 25`, pinned `taskset -c 4-7` (the T1 conditions).

**Expected observation** (written 2026-12-17, before running):
- **Confirms (the single frame is representative)**: clip p50 within 5 % of the single-frame p50
  at the same settings.
- **Refutes**: > 5 % apart. The clip number then becomes the reference for T5–T9, and Notes record
  that T1's single-frame numbers are biased.
- **Watch**: whether the clip shows the intermittent ~12.4 ms windows (Plan 08 T5) inside
  `lm_timing`, which has no camera and runs no detector in its timed loop.

**Commit**: `[glass][P5][T11][track] add lm_timing --clip; compare clip vs single-frame landmark timing`

### T12: keep the landmark-run threads on distinct P-cores (fixes the 2.2× slow mode)

*Added by revision 2026-12-17 after T4 (user decision). Runs after T11, before T5.*

**Why**: T4 found the p99 breaker: whole 5 s windows with landmarks at ~12.4 ms instead of ~5.7 ms,
correlated with glassd's main thread (ORT's caller, which runs one shard of every parallel op)
sharing a P-core with a landmark-pool worker (4 of 4 sampled slow windows vs 1 of 94 fast). Over
10 000 frames this alone takes p99 from ~6.5 to 12.85 ms (G2: < 8 ms).

**File**: `crates/glass-track/src/backend.rs` (`OrtOptions`), `crates/glass-track/src/sched.rs`,
`crates/glassd/src/main.rs`, `crates/glass-track/examples/lm_timing.rs`

**What to do** — one candidate at a time, in this order; stop at the first that works:
1. **Affinity (primary).** `OrtOptions.intra_affinity: Option<String>` → session config entry
   `session.intra_op_thread_affinities` (one `;`-separated entry per pool worker, i.e.
   `intra_threads − 1` of them). glassd `--pin-threads` (default **on** when `sched::perf_cpus()` has
   ≥ `--threads` CPUs, else a warning and off): main thread `sched_setaffinity` to the first P-core,
   the pool workers one each to the rest. Both sessions get the same string (detector and landmarks
   never run at the same time). Log the plan once: `pinned main=cpu4 workers=cpu5,cpu6,cpu7`.
   `lm_timing --pin-threads` does the same, so T11/T5+ can use it.
2. Only if 1 fails: intra-op spinning off (`OrtOptions.spinning = false`), no pinning.
3. Only if 1 and 2 fail: `--threads 3` (3 run threads on 4 P-cores leaves slack).

**Verify**:
```bash
# ORT's CPU numbering (0- vs 1-based) is not trusted from memory: read the real masks.
glassd --replay <still clip> --replay-fps 29.29 &  # private GLASS_SOCKET, stop by pid
grep -H Cpus_allowed_list /proc/$GP/task/*/status  # → main: 4; 3 landmark + 3 detector workers: 5,6,7 one each; glass-accept: all
# project gate 1–5; a unit test for the affinity-string builder (perf cpus [4,5,6,7], 4 threads → "6;7;8" or "5;6;7" per the checked base)
```
Then, **after asking the user** (`balanced`, AC): `t4_replay.sh` protocol with pinning on (3 × 1000
+ 10 000 at 29.29 fps), compared with T4's numbers (same clip, same script).

**Expected observation** (written 2026-12-17, before running):
- **Confirms** if no window has landmark p50 > 9 ms across the 4 runs (T4: 5 of 90) **and** p99 <
  8 ms in every run, with p50 within ±0.15 ms of T4 (6.01–6.16 ms).
- **Refutes the co-location cause** if slow windows remain while `Cpus_allowed_list` shows the
  4 threads on distinct cores. Then try candidate 2, and the achieved-clock follow-up (root or
  `perf`, ask the user) becomes the next lead.
- **Watch**: pinning removes the scheduler's escape from a busy core; p99 under a desktop load
  could get worse. Record the load average with every run.

**Commit**: `[glass][P5][T12][sched] pin the landmark-run threads to distinct P-cores` (+ the
measurement in the same task, or a second `[measure]` commit if the code lands first).

### T5: per-op profile of the landmark model

**File**: `crates/glass-track/examples/lm_timing.rs`, `tools/ort_profile_summary.py` (*new*, stdlib only)

**What to do**: `lm_timing --profile <path>` → `SessionBuilder::with_profiling(path)`
(`ort …/session/builder/impl_options.rs:119`). Run at full clock (`--uclamp-min 1024`, pinned, real
crop, 200 runs). Summarise the JSON (`python3 -I tools/ort_profile_summary.py file.json`): time per
op type and the top 10 nodes, share of total. Record in the tracker and `ort.md`.

**Verify**: the summary's total is within 10 % of `lm_timing`'s p50 × runs; gate 1–3.

**Expected observation**:
- Conv (incl. depthwise) ≥ 60 % of the time.
- **PReLU ≥ 10 %** → T8's rewrite is worth doing; **< 5 %** → T8's PReLU part is `skipped`.
- Any single non-conv op ≥ 15 % is a surprise worth a Notes line.

**Commit**: `[glass][P5][T5][track] profile the landmark model per op`

### T6: ONNX Runtime from source with XNNPACK (human prerequisite: build tools)

**File**: `tools/build_ort_xnnpack.sh` (*new*), `crates/glass-track/Cargo.toml` (feature `xnnpack`),
`crates/glass-track/src/backend.rs`, `Cargo.toml`, `context/ort.md`

**What to do**:
1. **Ask the user** to install the build tools (cmake, ninja; whatever ORT's `build.py` needs —
   check its docs for the exact list and minimum cmake). Don't install packages unasked.
2. `tools/build_ort_xnnpack.sh`: clone ORT at the tag matching `api-31` into `../vendor/onnxruntime`
   (slop's gitignored vendor dir), build Release with `--use_xnnpack --build_shared_lib
   --parallel --skip_tests` (confirm flags against the tag's `tools/ci_build/build.py`), print the lib
   dir. Record wall time and commands in the tracker.
3. glass-track feature `xnnpack` = `ort/xnnpack` + a `Backend` option that registers the XNNPACK EP
   (falls back to CPU for unsupported ops). The default build stays `download-binaries`, so the
   project gate never needs the source build. Build with
   `ORT_LIB_LOCATION=<lib dir> cargo build --release -p glass-track --features xnnpack --example lm_timing`.
4. Measure: real crop, full clock and 30 fps duty cycle with uclamp, threads {1, 2, 4} as the EP's
   own pool, 3 runs each; output parity vs CPU EP on the same crop (max landmark difference in px).

**Before** (`crates/glass-track/src/backend.rs:117-125`):
```rust
        let session = Session::builder(&env)?
            .with_optimization_level(GraphOptimizationLevel::All)
            ...
            .with_intra_op_spinning(opts.spinning)
```

**After**: `.with_execution_providers([XNNPACKExecutionProvider::default()...build()])` under
`#[cfg(feature = "xnnpack")]` when `opts` asks for it; CPU EP otherwise.

**Verify**:
```bash
ORT_LIB_LOCATION=… cargo run --release -p glass-track --features xnnpack --example lm_timing -- $F --ep xnnpack --uclamp-min 1024
# → log names the XNNPACK EP and how many nodes it took; p50 recorded; parity ≤ 0.5 px
# project gate 1–5 (default features — must not need the source build)
```

**Expected observation**:
- **Confirms if** landmarks p50 at full clock < 4 ms (≥ 30 % faster than 5.6 ms) with parity ≤ 0.5 px.
- **Within noise if** within ±10 % of the CPU EP.
- **Refutes if** slower, or XNNPACK takes < half the nodes (graph partitioning costs dominate).

**Commit**: `[glass][P5][T6][track] build ORT with XNNPACK and measure the landmark model on it`

### T7: tract spike

**File**: `crates/glass-track/Cargo.toml` (feature `tract`), `crates/glass-track/src/backend.rs` or
`src/tract_backend.rs` (*new*), `lm_timing --backend tract`

**What to do**: implement `Backend` with `tract-onnx` behind the `tract` feature (default off);
load the landmark model with a fixed `1x3x256x256` input fact, optimise, run. Same harness, real crop,
uclamp 1024, 3 runs; parity vs ort on the same crop. Record the crate versions and build time.

**Verify**: `cargo test -p glass-track --features tract` passes (parity test on the dumped crop);
`lm_timing --backend tract` prints p50; gate 1–5 with default features.

**Expected observation**:
- **Confirms (tract wins) if** p50 < the best of T6 / CPU EP by ≥ 10 % with parity ≤ 0.5 px.
- **Expected**: slower than MLAS on this convnet (single-threaded per op) — then it stays a
  documented option, feature off.

**Commit**: `[glass][P5][T7][track] add an optional tract backend and measure it`

### T8: model-level options (conditional on T5)

**File**: `tools/` (a rewrite script, *new*), `tools/fetch_models.sh` (if a variant is adopted)

**What to do**: (a) list the full PINTO `410_FaceMeshV2` archive (`tar tzvf`) for other variants
(fp16, other input sizes) and time any 478-point variant; (b) if T5 shows PReLU ≥ 10 %, rewrite PReLU
into an equivalent the runtime fuses (e.g. `Relu(x) + slope·Min(x, 0)` or fusing into the conv) and
check exact-ish parity; (c) try an fp16 model if the chosen EP has fp16 NEON kernels. (b) and (c) need
python `onnx` in a throwaway venv in the scratchpad — **ask the user first**. Every candidate: 3 runs,
parity ≤ 0.5 px, and the result written down even when negative.

**Verify**: a tracker Evidence row per candidate (p50, parity); gate 1–3.

**Expected observation**: (a) ≥ 15 % from a smaller input with parity ≤ 1 px would be worth a
look-at check of overlays (P4 T5 style); (b) ≤ PReLU's profile share; (c) uncertain — record it.

**Commit**: `[glass][P5][T8][track] try model-level speedups: variants, PReLU rewrite, fp16`

### T9: adopt the winner and measure on replay (no human; needs Plan 08)

**File**: whatever T6–T8 pick (backend default, fetch script, `glass.example.toml`); tracker Evidence

**What to do**: make the fastest parity-passing combination the default where it needs no source
build; where it does (XNNPACK), document the opt-in path and measure both. Same replay protocol as
T4 (3 × 1000 + 10 000), glassd defaults, `balanced`. Write the G2 verdict in GOALS, citing Plan 08
T5's parity for what replay leaves out.

**Verify**: the glassd log shows the build SHA and the backend/EP in use (Rule A.3); Evidence rows
with runs and spread; a look at `glass-window` following the replayed head (no regression from a
model change); project gate 1–5 (+ `--features tract` clippy if T7 added it to the gate).

**Expected observation**:
- **G2 met** if p50 < 5 ms and p99 < 8 ms over the 10 000-frame run.
- If not met: the verdict names the remaining gap per stage and the next lever (Follow-ups).

**Commit**: `[glass][P5][T9][measure] adopt <winner>; G2 verdict on the M2`

### T10: docs and harvest

**File**: `README.md` (status, latency budget, Platforms, flags), `GOALS.md` (G2 line), `context/ort.md`,
`context/distilled.md`, `context/pitfalls.md`, slop `../context/high_level.md` / `algo.md` (ask first)

**What to do**: record uclamp (what, why, unprivileged, the 512 trap), the per-op profile, the XNNPACK
and tract results, and anything that took more than one attempt. Slop-level entries are suggested and
asked, not written silently.

**Verify**: re-read every file named; `grep -n TODO context/ort.md` shows only the tag legend; gate 1–5.

**Commit**: `[glass][P5][T10][docs] document the latency work and harvest findings`

---

## Critical Files

| File | Change | Priority |
|------|--------|----------|
| `crates/glass-track/src/sched.rs` (*new*) | uclamp + P-core detection | P0 |
| `crates/glassd/src/main.rs` | `--uclamp-min`, default placement | P0 |
| `crates/glass-track/examples/lm_timing.rs` | `--uclamp-min`, `--clip`, `--profile`, `--ep`, `--backend` | P0 |
| `crates/glass-track/src/tracker.rs` | `Tracker::roi()` getter (T11) | P1 |
| `crates/glass-track/src/backend.rs`, `crates/glassd/src/main.rs` | `OrtOptions.intra_affinity`, `--pin-threads` (T12) | P0 |
| `crates/glass-track/src/backend.rs` | XNNPACK EP option (feature), tract backend (feature) | P1 |
| `crates/glass-track/Cargo.toml`, `Cargo.toml` | features `xnnpack`, `tract`; `libc` if needed | P1 |
| `tools/build_ort_xnnpack.sh` (*new*) | reproducible ORT source build | P1 |
| `tools/ort_profile_summary.py` (*new*) | profile summary | P2 |
| `README.md`, `GOALS.md`, `context/ort.md`, `context/distilled.md`, `context/pitfalls.md` | docs, harvest | P1 |

Priority values: `P0` = blocking, `P1` = important, `P2` = nice-to-have.

---

## Open Questions / Risks

1. **Is the effect above noise?** The p50 effect of uclamp (9.1 → 5.6 ms) is ~20× the T9
   run-to-run spread (±0.15 ms). Wave 2 effects must be checked against `lm_timing`'s own
   spread, measured in T1.
   *RESOLVED (T7–T9): every Wave 2 effect was measured in interleaved rounds (3 per arm); the
   PRelu rewrite moved p50 by 2.8–2.9 ms against a round-to-round spread of ≤ 0.17 ms.*
2. ~~**Why is p99 worse with uclamp 1024 in the probe (12.6–13.3 ms vs 10.2–12.5 ms)?**~~ RESOLVED (T1): not reproduced. 1024's p99 was 5.86–6.20 ms over 6 runs (pinned and unpinned), vs 9.56–10.43 without a clamp; the probe's tail was noise. Possibly the
   `--gap-ms 25` sleep wake-up landing on a cluster mid-transition, or other load. *How we'll settle
   it*: T1's 3-run matrix with the frequency trace; if it holds, T4's live p99 decides whether it
   matters (G2 p99 < 8 ms).
3. **Power.** uclamp 1024 runs the P-cluster at 3.2 GHz for ~6 ms of every 33 ms. *T1 (2026-12-17): worse than that. The cluster read ≥ 2.9 GHz in 57–70 % of samples and stays up through most idle gaps, and 768 is 23 % slower, so it can't stand in. A tracker follow-up covers the battery measurement.* *Mitigation*: T1
   checks whether 768 is enough; a Notes line records the duty cycle. A battery measurement is a
   follow-up if the user wants it.
   *Deferred — tracker Follow-ups (battery cost; whether the floor is still needed at 2.8 ms).*
4. **Does the clamp survive** a cgroup with `cpu.uclamp.min`/`max` set lower (e.g. a systemd unit
   later)? *Mitigation*: T2 logs `effective uclamp.min` read back from `/proc`, not the requested value.
   *Deferred — no cgroup limit is in use; the logged effective value will show it if one appears.*
5. **The ORT source build may fail** (python 3.15, gcc 16 are newer than ORT's CI). *Mitigation*:
   record the failure and fix attempts in the tracker; if it can't build in reasonable effort, T6 is
   `blocked` with the reason and Wave 2 continues with T7/T8.
   *RESOLVED differently: the build was never attempted (Claude Code's auto mode refused the clone
   and build); T6 skipped by the user's decision once T9 met G2 without it.*
6. **Feature-gated code rots** if the gate never builds it. *Mitigation*: T7's `tract` feature is
   pure Rust — add `cargo clippy -p glass-track --features tract` to the gate if adopted (Rule A.5);
   the `xnnpack` feature can't be in the gate (needs the source build) — say so in README.
   *RESOLVED: tract was not adopted, so it is not in the gate (clippy with `--features tract` was
   run by hand at each P5 commit); no `xnnpack` feature was added.*
7. **Human needed** for T6 (installing build tools) and T8 (a python venv); ask at the start of
   each. *Revised 2026-12-17: T4 and T9 no longer need a face in view; they run on Plan 08's replay.*
   *RESOLVED: T8's rewrite was done in Rust (no Python venv); T6 skipped.*
8. **Replay is not the camera.** Replay's `t_capture_ns` is the tick time, so it leaves out the
   driver→DQBUF delivery and camera jitter, and the clip freezes lighting and pose. *How we'll
   settle it*: Plan 08 T5 measures replay vs live parity; the G2 verdict (T9) cites it.
   *RESOLVED: GOALS G2 (T9) cites Plan 08 T5 (+0.06 to +0.15 ms at p50); a live confirmation is a
   tracker follow-up.*

---

## Verification Checklist

- [x] T1: `lm_timing --uclamp-min 1024` reads back 1024; matrix recorded, 3 runs per cell, frequency sampled on cpu0
- [x] T2: every ORT worker and the hot thread show `uclamp.min N` in `/proc/<pid>/task/*/sched`; `--uclamp-min 0` shows 0
- [x] T3: all tracking threads on cpus 4–7 by default — or skipped with T1's placement evidence
- [x] T4: replay 3 × 1000 + 10 000 packets with new defaults; p50/p99, stage timings and thread placement in Evidence
- [x] T11: `lm_timing --clip` times all clip frames with tracker ROIs; clip vs single-frame p50 recorded (3 runs each, both gaps)
- [x] T12: main + landmark workers pinned to distinct P-cores (masks read back); replay 3 × 1000 + 10 000 with no slow window and p99 < 8 ms, or the refutation recorded
- [x] T5: per-op profile summary recorded; total within 10 % of `lm_timing`
- [x] T6: XNNPACK build reproducible from `tools/build_ort_xnnpack.sh`; p50 and parity recorded (or `blocked` with reason) — **skipped** with reason (user, 2026-12-17: G2 met without it; tracker row 6)
- [x] T7: tract p50 and parity recorded; default build unaffected
- [x] T8: every candidate has a p50 + parity row, negatives included (or parts skipped with T5's evidence)
- [x] T9: winner adopted; replay 3 × 1000 + 10 000; G2 verdict in GOALS, citing Plan 08 T5 parity
- [x] T10: README/GOALS/ort.md/distilled/pitfalls updated and re-read
- [x] All: the project gate (Rule A) passes on the final commit
- [x] All: findings harvested into `context/` (Rule D) — bytes on disk, re-read
- [x] All: plan + tracker `git mv`'d to `completed/`, `SERIES.md` marked done (Rule C)
