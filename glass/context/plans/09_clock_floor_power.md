# Plan 09 — Clock floor vs power: is `uclamp.min` 1024 still worth it after the PRelu rewrite?

> **Status**: in-progress
> **Created**: 2026-12-17
> **Revised**: 2026-12-17 — T1 found "Heatpipe Power" is an instantaneous SoC snapshot (1–12.8 W swings at 30 fps) while "Total System Power" is smoothed: system power is now the primary metric, heatpipe secondary.
> **Depends on**: Plan 05 (done: uclamp default, pinning, PRelu rewrite), Plan 08 (done: replay)
> **Goal**: Measure capture→publish latency and SoC/system power for `--uclamp-min` 0/512/768/1024 on replay, and keep or lower glassd's default on that evidence.
> **Agent**: implementation agent

---

> **Before writing any code, re-read `context/plans/RULES.md` in full.**
> For historical context, completed plans live in `context/plans/completed/`.

---

## TL;DR

**What**: Find out how many watts glassd's clock floor (`uclamp.min` 1024) costs at 30 fps, and
whether a lower floor still meets G2 now that the landmark model takes 2.8 ms instead of 5.7.

**Deliverables**:
1. `tools/smc_power.py` — samples the SMC power sensors (system, SoC) and summarises a window.
2. A latency + power matrix: `--uclamp-min` {0, 512, 768, 1024} × 3 interleaved rounds on replay,
   with an idle baseline in every round (tracker Evidence).
3. If a lower floor qualifies: a 10 000-frame confirmation run, and the user's decision on the
   default (glassd `--uclamp-min`), with README/GOALS/`context/` updated either way.

**Estimated effort**: Small–Medium (half day; ~35 min of it is unattended measurement with the
laptop left idle).

---

## Scope

**In**: `tools/smc_power.py` (new), the `--uclamp-min` default in `crates/glassd/src/main.rs`,
docs. Measurement on replay at 29.29 fps, tuned `balanced`, AC.
**Out**: new scheduling mechanisms (per-frame boosting, deadline scheduling), battery-discharge
measurements, other fps. If the numbers say a new mechanism is needed, **stop** and record it as a
follow-up instead of expanding scope.

---

## Context

Plan 05 T1 chose `uclamp.min` 1024 because the landmark model then ran at full clock (5.7 ms
instead of 9.2 at 30 fps under schedutil), and it recorded the price: the P-cluster read ≥ 2.9 GHz
in 57–70 % of samples while the model was busy ~18 % of the time (`distilled.md`, "`uclamp.min` =
1024 …"). Plan 05 T8/T9 then halved the model (PRelu rewrite): capture→publish p50 3.23 / p99
3.74 ms against G2's 5 / 8 ms. That headroom might buy back the power. Plan 05's tracker
Follow-ups lists both the battery cost and this question; this plan answers them together.

### Pre-Identified Bug/Issue

Today's behaviour: the floor is 1024 by default, and its cost has never been measured in watts.

```bash
$ target/release/glassd --help | grep -- '--uclamp-min'
      --uclamp-min <UCLAMP_MIN>        Clock floor for the tracking threads: `uclamp.min`, 0..=1024 (0 = none). At 1024 the landmark model runs at full clock under schedutil instead of starting each 30 fps frame at the idle clock (Plan 05 T1: 9.2 → 5.7 ms; 768 gives 7.0). Unprivileged. Ignored with --fake and --no-track [default: 1024]
```

Idle power with no glassd running (10 × 1 s reads of `macsmc_hwmon`, 2026-12-17 ~18:28):
`system mean 4.74 W, SoC(heatpipe) mean 1.13 W (min 0.98, max 1.83)`.

### Prior Measurements

| Source | Metric | Result | Runs | Spread |
|--------|--------|--------|------|--------|
| Plan 05 T1 tracker, `captures/p05_t1_2026-12-17/` | landmark p50, real crop, `--gap-ms 25`, pinned, pre-rewrite | none 9.18, 768 6.98, 1024 5.67 ms | 3 per cell | ≤ 0.3 ms |
| Pre-Plan-05 probe, `captures/p05_probe_2026-12-17/` | same, 512 | 8.91–10.30 ms (no better than none) | 2 | wide |
| Plan 05 T1 | P-cluster ≥ 2.9 GHz share at 1024, 30 fps | 57–70 % of 2 ms samples | 3 | — |
| Plan 05 T9 tracker, `captures/p05_t9_2026-12-17/` | capture→publish, replay, 1024, rewrite on | p50 3.18–3.23, p99 3.69–3.74 ms | 3 × 1000 + 10 000 | ≤ 0.05 ms p50 |

### Why measure on replay with SMC sensors

Rejected: running on battery and timing the discharge. It needs the user to unplug, takes hours
per setting to resolve a watt, and the battery gauge reads a discharge even on AC when full
(`POWER_NOW` −8.97 W with `macsmc-ac/online` = 1, 2026-12-17), so it is not a clean meter. The SMC
reports system and SoC power once a second on AC, unprivileged; differences between floors at
equal load are what we need, and replay gives identical load every run without a person.

### Key Facts

| Fact | Value | How confirmed |
|---|---|---|
| SMC power sensors | hwmon `macsmc_hwmon`: `power1` "Total System Power", `power2` "AC Input Power", `power3` "Heatpipe Power", µW | `cat /sys/class/hwmon/hwmon1/power*_label` on 2026-12-17 |
| Sensor update rate | ~1 Hz (each value repeated over two 0.5 s reads) | 12 reads at 0.5 s, `uniq -c`, 2026-12-17 |
| hwmon numbering | not stable across boots | general Linux behaviour; the tool finds the device by `name` |
| "Heatpipe Power" tracks SoC load but is an **instantaneous snapshot**; "Total System Power" is smoothed | idle 1.12 W (sd 0.11); glassd 1024 mean 5.26 W, sd 4.31, single reads 1.0–12.8 W, 5 reads above system power. System: idle 4.72, glassd 10.55 W, sd 0.27 both | T1, `captures/p09_t1_2026-12-17/idle_then_glassd.tsv`, 2026-12-17 |
| Idle power, nothing of ours running | system 4.74 W, heatpipe 1.13 W (0.98–1.83) | 10 s sample, 2026-12-17 |
| `uclamp.min` → P-cluster clock | 768 → 2568 MHz OPP, 1024 → 3204 MHz; 512 ≈ no clamp | Plan 05 T1 (`distilled.md`) |
| Without a clamp, unpinned threads land on E-cores (22 ms) | pinning (`--pin-threads`, default on) keeps them on cpu4–7 regardless | Plan 05 T1/T12; T2 checks the `.psr` E-core count per run |
| Landmark model at full clock, rewrite on | 2.81–2.84 ms p50 in glassd | Plan 05 T9 glassd logs |
| Predicted landmark time without a floor | ~4.5 ms (2.8 × 9.2/5.7) → capture→publish ~5 ms | estimate from Plan 05 T1's ratio — T2 measures it |

---

## Step-by-Step Tasks

### T1: SMC power sampler

**File**: `tools/smc_power.py` (*new*, stdlib only)

**What to do**: Two modes.
- `smc_power.py record <out.tsv>`: find the hwmon dir whose `name` is `macsmc_hwmon`, read every
  `power*_input` with a `power*_label`, every 0.5 s, and write `t_s` + one W column per label
  (header row = labels). Stop cleanly on SIGTERM/SIGINT. Run it pinned to cpu0 (an E-core, as the
  cpufreq sampler is, so it does not wake the P-cluster).
- `smc_power.py summary <file.tsv>... [--skip S] [--cols "Total System Power,Heatpipe Power"]`:
  per file and column, n, mean, median, p10, p90 over samples after `--skip` seconds.
Then confirm the "Heatpipe = SoC" Key Fact: 30 s idle, then 30 s of `glassd --replay` (defaults),
recorded in one file; the heatpipe column must rise with glassd and stay below system power.

**Verify**:
```bash
taskset -c 0 python3 -I tools/smc_power.py record /tmp/…/p.tsv & P=$!; sleep 5; kill $P; wait $P
python3 -I tools/smc_power.py summary /tmp/…/p.tsv          # → one row per column, n ≈ 10, plausible W
python3 -I tools/smc_power.py summary /nonexistent.tsv        # → error message, exit 1
cargo fmt --all --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace
```
Expected: values in W matching `cat …/power1_input` / 1e6 at the same moment; heatpipe idle ~1 W
and several W higher while glassd tracks.

**Expected observation**:
- **Confirms if**: heatpipe idle 0.8–2 W, rising ≥ 1 W with glassd, always < system power.
- **Refutes if**: heatpipe does not move with glassd load → it is not SoC power; use system power
  only and record that.
- **Within noise if**: n/a (calibration).

**Commit**: `[glass][P9][T1][tools] add smc_power.py: sample and summarise SMC power sensors`

### T2: latency + power matrix over the clock floor

**File**: `captures/p09_t2_<date>/t2_matrix.sh` (gitignored), tracker Evidence

**What to do**: **Tell the user right before starting; they keep the laptop idle (screen on, AC)
until it ends.** Check `tuned-adm active` = `balanced`, AC online, no glassd running, load < 1.
3 rounds; in each round, in a rotated order (round r starts at a different setting, so warm-up
and thermal drift don't line up with one setting), run:
- **idle**: no glassd, `smc_power.py record` for 60 s;
- for each `U` in 0, 512, 768, 1024: `glassd --replay captures/rec_2026-12-17_still_90s.glassrec
  --replay-fps 29.29 --uclamp-min U` (all else default) → after 6 s, `glass-cat --count 1800
  --stats` (~61 s) with `smc_power.py record`, the cpufreq sampler (cpu0) and the per-thread CPU
  sampler running (as Plan 05 T12's `t12_replay.sh`).
Summarise per run: capture→publish p50/p90/p99/max, landmark stage p50 from the glassd windows,
seq gaps, drained, E-core thread samples, P-cluster median clock and ≥ 2.9 GHz share, mean
system and heatpipe W (skip the first 5 s), and glass-cat's summary. Power deltas are taken
against the same round's idle.

**Verify**: every glassd log shows `effective=U` for its setting, `threads pinned … main=4
workers=[5, 6, 7]`, `PRelu rewritten at load`, and the HEAD SHA; 15 runs present with
`glass-cat` exit 0; then the project gate 1–5.

**Expected observation** (written before running):
- **Confirms "lower floor is viable" if**: some `U` < 1024 has p50 < 4.5 ms and p99 < 7 ms in all
  3 runs (margin under G2's 5 / 8 for live camera jitter, Plan 08 T5: replay +0.06 to +0.15 ms)
  *and* its system power is lower than 1024's by more than the round-to-round spread.
- **Refutes if**: every `U` < 1024 misses that latency bar (prediction: 0 and 512 land near
  5 ms p50; 768 near 3.9 ms), or saves no power beyond the spread.
- **Within noise if**: the power difference is inside the spread of the same setting across
  rounds — write "within noise", don't pick a winner on it.

**Commit**: `[glass][P9][T2][measure] clock floor vs latency and power on replay`

### T3: confirm the candidate over 10 000 frames (conditional on T2)

**File**: tracker Evidence

**What to do**: Skip (with T2's evidence) if T2 found no qualifying `U`. Otherwise, in the same
idle session if possible, run the lowest qualifying `U` and 1024 back to back for 10 000 frames
each (`glass-cat --count 10000 --stats`, power recorded), same checks as T2. Then show the user the
table (latency p50/p99/max, W saved vs 1024, % of idle-to-tracking system power) and **ask** which
default they want.

**Verify**: both runs complete, gate log lines as T2; the user's answer recorded in the tracker.

**Expected observation**:
- **Confirms if**: the candidate holds p50 < 5 and p99 < 8 over 10 000 frames (G2's real bar)
  with the same power saving as T2.
- **Refutes if**: p99 ≥ 8 ms or maxima cluster (a clock ramp every frame would show as a fat
  p90–p99) → keep 1024.
- **Within noise if**: the saving shrinks inside T2's spread.

**Commit**: `[glass][P9][T3][measure] 10 000-frame check of uclamp.min <U> vs 1024`

### T4: adopt the user's choice, document it, harvest

**File**: `crates/glassd/src/main.rs` (only if the default changes), `README.md`, `GOALS.md`
(G2 measured line, if the default changes), `context/distilled.md`, `context/plans/RULES.md`
(gate step 6 names the expected `effective=` value)

**What to do**: If the user picks a new default `U`: change `default_value_t` and the help text,
the README knob bullet and example line, RULES gate step 6's expected log line, and GOALS' G2
measured line (T3's numbers). Either way: a `distilled.md` entry (watts per floor, latency per
floor, the decision) and a README note on the power cost.

**Before** (`crates/glassd/src/main.rs:67`):
```rust
    /// Clock floor for the tracking threads: `uclamp.min`, 0..=1024 (0 = none). At 1024 the
    /// landmark model runs at full clock under schedutil instead of starting each 30 fps frame at
    /// the idle clock (Plan 05 T1: 9.2 → 5.7 ms; 768 gives 7.0). Unprivileged. Ignored with --fake
    /// and --no-track.
    #[arg(long, default_value_t = 1024, value_parser = clap::value_parser!(u32).range(0..=1024))]
    uclamp_min: u32,
```

**After** (only if adopted): `default_value_t = <U>`, and the doc comment states T3's latency and
power numbers for `<U>` and 1024.

**Verify**:
```bash
target/release/glassd --help | grep uclamp-min     # → [default: <U>] (or 1024 unchanged)
# replay start log → "hot path clock floor set uclamp_min=<U> effective=<U>"
cargo fmt --all --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace
# + gate 4–5; gate 6 latency only if the default changed (it is then T3's run, same build)
```

**Commit**: `[glass][P9][T4][glassd] <set the clock floor default to U | keep 1024>; document its power cost`

---

## Critical Files

| File | Change | Priority |
|------|--------|----------|
| `tools/smc_power.py` (*new*) | SMC power sampler + summary | P0 |
| `crates/glassd/src/main.rs` | `--uclamp-min` default + help (only if adopted) | P1 |
| `README.md`, `GOALS.md`, `context/plans/RULES.md` | knob docs, G2 line, gate 6 log line | P1 |
| `context/distilled.md` | watts/latency per floor, decision | P1 |

Priority values: `P0` = blocking, `P1` = important, `P2` = nice-to-have.

---

## Open Questions / Risks

1. **Is the effect above noise?** System power includes the display and everything else; it read
   4.74 W idle and swung 6–19 W (SoC) while another glassd ran. *Mitigation*: the user leaves the
   laptop idle; an idle baseline in every round; rotated order; 60 s windows (~55 samples) per run;
   **Total System Power as the primary metric** (T1: sd 0.27 W per reading → SE ~0.04 W per 60 s
   run); heatpipe (SoC) mean as a secondary one (sd 4.3 W per reading while tracking → SE ~0.6 W). If the spread between rounds is as large as the
   differences, the result is "within noise" (P1).
2. **Does the SMC report an average or a snapshot?** At ~1 Hz either way; a 60 s mean is robust to
   both. Recorded as unknown, not needed for the comparison.
3. **Thermal drift.** 15 back-to-back runs warm the SoC, and leakage power rises with temperature.
   *Mitigation*: rotated order per round; idle baselines show drift.
4. **Replay is not the camera.** The camera/ISP draw is the same at every floor, so deltas carry
   over; absolute watts do not (no camera running). Stated in every number we publish.
5. **A lower floor can bring back clock-ramp jitter** (each frame starting at the idle clock). The
   p90–p99 gap and the max show it; T3's 10 000 frames decide.
6. **Who decides the trade-off?** A watt against a millisecond is a product choice. *How we'll
   settle it*: T3 asks the user with the numbers; the default changes only on their answer.

---

## Verification Checklist

- [ ] T1: `smc_power.py summary` on a 5 s recording prints n ≈ 10 per column in W; heatpipe idle
      ~1 W and higher with glassd tracking (or the "not SoC" finding recorded)
- [ ] T2: 15 runs (3 rounds × idle + 4 floors) in the tracker with p50/p99, landmark p50, clock
      share and mean W; every glassd log shows `effective=<U>` and the pinning line
- [ ] T3: 10 000-frame runs for the candidate and 1024 recorded with the user's decision — or
      `skipped` with T2's evidence
- [ ] T4: `glassd --help` shows the chosen default; README/RULES/GOALS/`distilled.md` agree with it
- [ ] All: the project gate (Rule A) passes on the final commit
- [ ] All: findings harvested into `context/` (Rule D) — bytes on disk, re-read
- [ ] All: plan + tracker `git mv`'d to `completed/`, `SERIES.md` marked done (Rule C)
