# Plan 13 — Turn gain: stop head swivels reading as sideways moves

> **Status**: in-progress
> **Created**: 2026-12-18
> **Revised**: 2026-12-18 — T1's timed, printed prompts were unusable (the user looks away from them); now spoken, Enter-paced, beep at the end. The clip has time jumps between takes, so T2 resets per take.
> **Depends on**: Plan 03, Plan 04, Plan 08
> **Goal**: `glass-window` can damp or ignore the eye motion caused by turning/nodding the head, while real head translation keeps its full parallax.
> **Agent**: implementation agent

---

> **Before writing any code, re-read `context/plans/RULES.md` in full.**
> For historical context, completed plans live in `context/plans/completed/`.

---

## TL;DR

**What**: Use the `head_quat` already in every packet to split the viewpoint's motion into "the head turned about the neck" and "the head moved", and scale the first part by a `turn_gain`.

**Deliverables**:
1. `glass-probe --prompts turns` and a recorded clip of turns, nods and eye-only glances with the body still.
2. Measured numbers from that clip: the effective pivot→eye offset, the swivel's share of viewpoint motion, the gaze share, the rotation filter's lag.
3. `turn_gain` in `glass-window` (CLI, `[window]`, live keys), tested on replay, with prediction corrected too.
4. If the numbers call for it: the head orientation gets its own filter in `glass-track`.

**Estimated effort**: Medium (1 day), plus ~1 min of the user recording and a short live check.

---

## Scope

**In**: `tools/glass-probe`, `crates/glass-track/examples/`, `examples/window`, `README.md`, `glass.example.toml`, `context/`; `crates/glass-track/src/filter.rs` only in T4.
**Out**: the packet layout and the meaning of any v1 field (`viewpoint` stays the true eye midpoint); camera/face calibration (Plan 06); rendering from gaze. If a fix needs to cross this line, **stop** and record the blocker in the tracker.

---

## Context

User report, 2026-12-18: "Some times I rotate / swivle my head and gaze and the tracking here treats that as a laeral move".

The eyes sit in front of the neck's turning axis, so a turn really does carry them sideways. A true window should show that shift, but on a flat, non-stereo screen it reads as an unwanted slide. This is the same kind of deliberate departure from the true window as `z_gain`.

### Pre-Identified Bug/Issue

Today's behaviour, from the code: the render eye is `viewpoint` alone. `head_quat` is only copied into the world view's dummy.

```bash
$ grep -n 'predict_viewpoint\|p.viewpoint\|head_quat' examples/window/src/input.rs
170:                        head_quat: p.head_quat,
182:                        Vec3::from(p.predict_viewpoint(now + present_delay_ns)),
186:                    (Vec3::from(p.viewpoint), Source::Glass)
```

There is no recording that shows the size of the effect: `rec_2026-12-17_moves_60s.glassrec.cues` has only centre/left/right/up/down/near/far. T1 records one; T2 measures it.

### Prior Measurements

| Source | Metric | Result | Runs | Spread |
|--------|--------|--------|------|--------|
| `context/distilled.md` (tape check, Plan 06 baseline) | lateral angle error, hfov 70° uncalibrated | ≤ 3° | 1 sitting per spot | not P1-grade |
| — | swivel-induced viewpoint motion | never measured | — | — |

### Why a client-side gain on the swing

With `q` = head orientation and `o` = the pivot→eye-midpoint offset in head-local axes, the part of the viewpoint caused by orientation is

```text
swing(q) = q·o − o                        (zero when the head faces the screen squarely)
eye      = viewpoint − (1 − turn_gain)·swing(q)
```

`turn_gain` 1 = today's true window; 0 = turning does nothing; in between damps.

Rejected:
- **Changing `viewpoint` in glassd.** Packet v1's `viewpoint` is documented as the eye midpoint, and v1 never changes meaning (GOALS G4). Other clients may want the true window.
- **Rendering from `head_pos`.** It is the canonical-face origin, only ~3.5 cm behind the eyes (`context/distilled.md`), so most of the swing would remain. `glassd --fake` also uses a different convention for it.
- **Heavier smoothing of x/y.** It delays real moves as much as swivels.

### Key Facts

| Fact | Value | How confirmed |
|---|---|---|
| Head orientation is solved and published every frame | `head_quat`, identity = facing the screen, nose −Z | `crates/glass-track/src/pipeline.rs`, README *Coordinate frames* |
| Viewpoint = midpoint of the two iris positions, smoothed | iris ray cut at the canonical eye-centre depth | `crates/glass-track/src/eyes.rs` (`place`), `pipeline.rs` (`raw_vp`) |
| Pivot→eye distance | 118 mm forward, 70 mm up; 25–30° turn ≈ 50 mm sideways | T2, 2026-12-18, one sitting |
| Glance share | ~8 mm at ~40° | T2, 2026-12-18, one sitting |
| `viewpoint_vel` contains the swing's velocity | derivative of the raw viewpoint, 1 Hz low-pass (`d_cutoff`) | `crates/glass-track/src/filter.rs` (`OneEuro3::update`) |
| `head_quat` is smoothed with the head **position's** alpha | a pure turn barely moves `head_pos`, so the quaternion may lag the viewpoint | `filter.rs` (`Smoother::update`); T2: yaw lags raw by 32 ms, viewpoint by 20 ms |

### Rejected Claims

- "The tracker ignores rotation" — no. Rotation is solved; `glass-window` does not use it for the eye. Do NOT add a second rotation estimate.

---

## Step-by-Step Tasks

### T1: Record head turns

**File**: `tools/glass-probe/src/guided.rs`, `main.rs`, `README.md`

**What to do**: Add `--prompts turns`: 10 actions (centre, turn-left, turn-right, nod-up, nod-down, eyes-left, eyes-right, centre, shake, centre). Each is read aloud and waits for Enter; then 1.5 s to move, a 3 s hold (shake 5 s), a beep, 1.5 s to come back. Frames while waiting are dropped; a take that lost a frame is repeated. `.cues` has three lines per take: `move`, the action, `return`. Then **the user** records one clip, body still.

**Verify**:
```bash
cargo test -p glass-probe guided
target/release/glass-probe --record captures/rec_<date>_turns.glassrec --prompts turns   # the user runs this
# + project gate steps 1–4
```
Expected: nothing advances without Enter; one beep per action; exit 0; `.cues` has 30 lines. Record size and sha256 in Evidence.

**Commit**: `[glass][P13][T1][probe] add the turns prompt sequence` (code), then the recording's Evidence row.

### T2: Measure what a swivel does

**File**: `crates/glass-track/examples/pose_log.rs` (new), `tools/turn_fit.py` (new)

**What to do**: `pose_log` runs `Pipeline` over a `.glassrec` in order and writes one CSV line per frame: frame, time, raw and smoothed viewpoint, `viewpoint_vel`, `head_pos`, raw and smoothed `head_quat`, gaze. If `Sample` lacks the raw values, get them by also running a pipeline with a pass-through filter; do not widen the hot-path struct for a tool. Each `move` cue starts a new take: the clip jumps in time there, so reset the pipeline and the clock at it. `turn_fit.py` (stdlib only, `python3 -I`) does:
1. Per hold (the frames under the action's own cue): mean viewpoint and yaw/pitch/roll relative to the centre holds.
2. Least-squares fit of `viewpoint_i = c + R_i·o` over the turn, nod and centre segments → pivot `c`, offset `o`, residual RMS.
3. The eyes-left/right viewpoint shift at constant head yaw.
4. On `shake`: the delay between raw and smoothed yaw and between raw and smoothed viewpoint (cross-correlation), and the viewpoint x RMS left after removing the swing at gain 0.

**Verify**:
```bash
cargo run --release -p glass-track --example pose_log -- captures/rec_<date>_turns.glassrec --out captures/p13_pose_turns.csv
python3 -I tools/turn_fit.py captures/p13_pose_turns.csv captures/rec_<date>_turns.glassrec.cues
python3 -I tools/turn_fit.py --selftest      # synthetic pivot + turns → recovers o within 1 mm
# + project gate steps 1–4
```

**Expected observation**:
- **Confirms if**: viewpoint x moves ≥ 20 mm in turn-left and turn-right, with opposite signs and toward the turned side; `o` fits at 60–130 mm forward; residual RMS ≤ 10 mm.
- **Refutes if**: x moves < 10 mm in both turns (the complaint is something else), or `o` is far outside that range (rotation leaks into translation in the solver → hand to Plan 06), or the residual is as large as the motion.
- **Within noise if**: the shift is smaller than the scatter between the centre segments.
- One clip is one sitting. Treat `o` as provisional (P1) until a second recording agrees.

**Commit**: `[glass][P13][T2][track] measure the viewpoint swing of head turns`

### T3: `turn_gain` in glass-window

**File**: `examples/window/src/eye.rs`, `input.rs`, `config.rs`, `main.rs`, `console.rs`, `hud.rs`; `README.md`, `glass.example.toml`

**What to do**: `TurnGain { gain, offset_m }` beside `ZGain`, default gain 1, offset from T2. `[window] turn_gain` and `turn_pivot_mm = [x, y, z]`, `--turn-gain G`, keys `,` / `.` for −/+ 0.1 (confirm they are free; add to `HANDLED_KEYS` and `KEYS`). Apply it in `EyeSource::sample` to tracked packets only, **before** `last_raw` is stored, so `R` recentres on the eye that is drawn. The mouse source is untouched.

Prediction: the extrapolated part must lose the swing's velocity as well, `vel − (1 − gain)·d(swing)/dt`. Take the swing's derivative between successive packets (`t_capture_ns`) with the same 1 Hz low-pass as `viewpoint_vel`, so the two cancel. Reset it on no-face, stale, or reconnect.

**Verify**:
```bash
cargo test -p glass-window turn     # gain 1 = bit-identical to today; pure turn at gain 0 → eye fixed (< 1e-5 m); pure translation unchanged at any gain; ±yaw signs; no overshoot when a predicted turn starts and stops
target/release/glassd --replay captures/rec_<date>_turns.glassrec --replay-fps 29.29 &   # private GLASS_SOCKET
target/release/glass-window --windowed --turn-gain 0 --capture …    # and gain 1, same cue
# + project gate steps 1–4 and 7
```
Expected: at gain 0 the turn-left and centre captures nearly match; at gain 1 they visibly differ; the moves clip still shows left/right parallax at gain 0.

**Commit**: `[glass][P13][T3][window] add turn_gain: damp eye motion from head turns`

### T4: Give the head orientation its own filter *(only if T2 says so)*

**File**: `crates/glass-track/src/filter.rs`

**What to do**: Do this only if T2's shake shows smoothed yaw lagging the smoothed viewpoint by more than one camera frame (34 ms), or if the lag leaves > 5 mm RMS of swing at gain 0. Drive the slerp's alpha from a One Euro on angular speed instead of `h.alpha`. Otherwise mark it `skipped` with the numbers.

**Verify**:
```bash
cargo test -p glass-track filter    # pure rotation step: lag bound; still head: jitter not worse than before
# re-run T2's two commands: yaw lag and gain-0 residual before/after; axis signs (gate step 6)
# gate step 6 latency runs are a benchmark: ASK THE USER first
```

**Expected observation**: **Confirms if** the gain-0 residual on `shake` drops by more than the spread across 3 windows of it; **refutes if** it does not, or at-rest yaw jitter on the still clip grows; **within noise** otherwise.

**Commit**: `[glass][P13][T4][track] filter head orientation by angular speed`

### T5: Live check, default, harvest

**File**: `README.md`, `context/distilled.md`, `context/plans/SERIES.md`

**What to do**: The user tries gains 1, 0.3 and 0 live (keys) and picks the default. Until then the default stays 1. Record the pivot and gaze numbers in `distilled.md`, then close the plan.

**Verify**: the user's answer, quoted in the tracker; the project gate; findings re-read on disk.

**Commit**: `[glass][P13][close] Turn gain: <outcome>`

### T6: Damp glances too *(added after T2; only if T5 says glances still bother)*

**File**: `examples/window/src/eye.rs`, `input.rs`

**What to do**: Remove `(1 − gain)` of the iris offset as well. The packet's `gaze_yaw_pitch` is that offset over a 12 mm radius (`crates/glass-track/src/eyes.rs`, `gaze_yaw_pitch`), so in head axes it is `12 mm · (−sin yaw, sin pitch, 0)`. It is unfiltered in the packet: smooth it, and check jitter on the still clip.

**Verify**: unit test (a glance at gain 0 leaves the eye fixed); the eyes-left/right takes of the turns clip before/after; project gate steps 1–4 and 7.

**Commit**: `[glass][P13][T6][window] damp eye motion from glances`

---

## Critical Files

| File | Change | Priority |
|------|--------|----------|
| `tools/glass-probe/src/main.rs` | `--prompts turns` | P0 |
| `crates/glass-track/examples/pose_log.rs`, `tools/turn_fit.py` | clip → CSV → pivot fit | P0 |
| `examples/window/src/{eye,input}.rs` | the gain and the corrected prediction | P0 |
| `examples/window/src/{config,main,console,hud}.rs` | config, CLI, keys, display | P1 |
| `crates/glass-track/src/filter.rs` | orientation filter, conditional | P1 |
| `README.md`, `glass.example.toml` | docs | P1 |

---

## Open Questions / Risks

1. ~~**Is the swing geometry or tracker error?**~~ RESOLVED (T2): the offset is anatomical (118 mm forward) and removing it leaves ~2 mm in x. The fit cannot fully separate them: body sway and solver leakage both land in `o` and the residual. *How we'll settle it*: T2 compares `o` with anatomy (60–130 mm). Subtracting the fitted swing helps either way; a large mismatch goes to Plan 06.
2. **Sitting off to one side.** Facing the screen centre from the side means a constant non-zero yaw, so gain < 1 shifts the eye by a constant amount. *How we'll settle it*: T3 looks at it on replay; if it is visible, `R` also stores the neutral orientation. T3 measured it: sideways moves come out 10–14 % larger at gain 0, and the resting eye shifts by (−7, −17, −12) mm. Left as is. RESOLVED (T5): the user tried it live and chose 0.4.
3. **Should roll (tilting the head) be damped too?** The full quaternion includes it. *How we'll settle it*: the user, live, in T5. RESOLVED (T5): roll stays included; the user chose 0.4 with it and raised nothing about tilting.
4. **Glances.** The estimated ~4 mm is not removed by `turn_gain`. *How we'll settle it*: if T2 measures > 5 mm, add a task that uses the canonical eye centres instead of the irises. RESOLVED (T2): ~8 mm at ~40°, so T6 was added.
5. **Risk: the pivot differs per person.** *Mitigation*: `turn_pivot_mm` is configurable, and the T2 tools can measure it from any `turns` clip.
6. **Risk: extra per-packet noise from the quaternion.** *Mitigation*: T2's CSV gives the gain-0 jitter on the still clip; compare it with gain 1 before choosing a default. RESOLVED (T2): calmer in x and z, noisier in y (0.20 vs 0.14 mm frame to frame at gain 0).

---

## Verification Checklist

- [x] T1: `glass-probe … --prompts turns` run by the user → exit 0, 30 cue lines, clip and sha256 in Evidence
- [x] T2: `turn_fit.py` prints the per-cue shifts, `o` and residual; `--selftest` passes
- [x] T3: at gain 0 a replayed turn leaves the rendered view nearly still, and replayed moves keep their parallax; gain 1 is unchanged from today
- [x] T4: the orientation lag is fixed with before/after numbers, or the task is skipped with T2's numbers
- [ ] T6: a replayed glance at gain 0 leaves the view still, or the task is skipped on the user's word — unticked: skipped, but the user did not rule on glances explicitly (tracker Follow-ups)
- [x] T5: the user tried it live and chose the default
- [ ] All: the project gate (Rule A) passes on the final commit
- [ ] All: findings harvested into `context/` (Rule D) — bytes on disk, re-read
- [ ] All: plan + tracker `git mv`'d to `completed/`, `SERIES.md` marked done (Rule C)
