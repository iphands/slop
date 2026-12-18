# Plan 14 — glassd corrects the data; clients choose corrected, or corrected + raw

> **Status**: done
> **Created**: 2026-12-18
> **Depends on**: Plan 01, Plan 04, Plan 08, Plan 13
> **Goal**: Every client gets the corrected eye from `glassd` with no change of its own, and a client that asks also gets the raw data in the same message.
> **Agent**: implementation agent

---

> **Before writing any code, re-read `context/plans/RULES.md` in full.**
> For historical context, completed plans live in `context/plans/completed/`.

---

## TL;DR

**What**: Move Plan 13's turn correction and `z_gain` from `glass-window` into `glassd`, and let a client subscribe to corrected data only (default) or corrected + raw.

**Deliverables**:
1. Packet v2: same 128 bytes, `viewpoint` / `viewpoint_vel` / `eye_l` / `eye_r` corrected.
2. A 192-byte raw block that `glassd` appends for clients that ask, and 16-byte client → `glassd` control messages.
3. `[viewpoint]` settings in `glass.toml`, `glassd` flags, live changes from any client (`glass-window` keys, `glass-cat --set`).
4. `glass-window` with no correction maths left in it.

**Estimated effort**: Medium (1 day), plus a short live check by the user.

---

## Scope

**In**: `crates/*`, `include/glass.h`, `clients/c`, `tools/glass-cat`, `examples/window`, `README.md`, `GOALS.md`, `glass.example.toml`, `context/`.
**Out**: the `benilla-plus` repo (it must inherit the fix unmodified; refresh its vendored library at its next sync); the 478 landmarks or camera pixels in the raw block; damping eye-only glances. If a fix needs to cross this line, **stop** and record the blocker in the tracker.

---

## Context

User, 2026-12-18: "The contract should be taht they go into glassd so all clients transparently inherit this type of upgrade." Then, on the first draft of this plan: "I want clients to be able to hook to two forms of data … Mode 1) ONLY corrected data (most clients just use this) … Mode 2) Corrected AND raw data … This way a client can decide to handle more things for themselves if they choose to do so." They also chose to keep the live keys and to move `z_gain`.

### Pre-Identified Bug/Issue

Plan 13's correction exists only in `glass-window`; the other real client reads the uncorrected fields and nothing else:

```bash
$ grep -rln 'turn_gain\|TurnGain' crates examples tools clients
examples/window/src/config.rs
examples/window/src/eye.rs
examples/window/src/input.rs
examples/window/src/main.rs
examples/window/examples/eye_trace.rs
$ grep -n 'p\.viewpoint' ~/prog/wow/benilla-plus/crates/benilla-glass/src/source.rs
159:                        Vec3::from_array(p.viewpoint)
164:                        Vec3::from_array(p.viewpoint_vel)
```

### Prior Measurements

| Source | Metric | Result | Runs | Spread |
|--------|--------|--------|------|--------|
| Plan 13 tracker, T3 | eye x, turn-left / turn-right, gain 1 → gain 0 | −48.8 → +1.7 / +52.7 → −2.3 mm | 1 sitting | centre holds ±2 mm |
| Plan 13 tracker, T5 | same at gain 0.4 | −18.5 / +19.7 mm | computed | — |
| Plan 13 tracker, T3 | shake, x RMS at gain 0 (correction after the filter) | 4.9 mm | 1 | 5 s |

### Why the default packet carries the corrected eye

The alternative (leave `viewpoint` true, add corrected fields) makes every client change before it gains anything, which is the opposite of the contract. Bumping `version` to 2 marks the new meaning; the layout is the same, and every reader we know of accepts any version ≥ 1.

The raw data rides in the **same message** as the packet, not a second message or socket: a frame's two halves then always arrive, or are missed, together, and drain-to-newest stays one loop.

### Key Facts

| Fact | Value | How confirmed |
|---|---|---|
| Readers accept version 2 | Rust, C and benilla's vendored copy reject only version 0 | `glass-proto/src/lib.rs` `decode`; `glass_client.c` `recv_one`; `diff -r` of benilla `third_party/glass` vs `crates/`: identical, 2026-12-18 |
| Receive buffers | 256 bytes in both client libraries, so a 320-byte message needs a larger one | `glass-client/src/lib.rs` `RECV_BUF`; `glass_client.c` |
| `glassd` never reads its clients today | only `accept` and `send` | `crates/glassd/src/server.rs` |
| Filtered rotation lags raw by 31.6 ms, the viewpoint by 19.7 ms | correct raw with raw, before the filter | Plan 13 tracker, T2 |
| The user's `glass.toml` has no `[window]` turn or z settings | no migration needed | read 2026-12-18 |

### Rejected Claims

- **"`viewpoint` must stay the true eye midpoint"** (Plan 13 scope, README, GOALS G4 "v1 never changes meaning"). Overridden by the user's contract, 2026-12-18. The uncorrected value stays available in the raw block.

---

## Design

### Message sent to clients

Bytes 0..128: the packet, as today, `version` = 2. For a client that asked, bytes 128..320 are the **raw block**:

| Offset | Type | Field |
|---|---|---|
| 0 | `u8[4]` | magic `GLR1` |
| 4 | `u16` | version (1) |
| 6 | `u16` | length in bytes (192; grows at the end, readers use what they know) |
| 8 | `u32` | flags: bit 0 = the face detector ran on this frame |
| 12 | `f32` | pose fit error (px) |
| 16 / 28 / 40 | `f32[3]` each | **measured** (unfiltered) viewpoint, `eye_l`, `eye_r` |
| 52 | `f32[3]` | measured `head_pos` |
| 64 | `f32[4]` | measured `head_quat` |
| 80 / 92 | `f32[3]` each | **smoothed**, uncorrected viewpoint and its velocity |
| 104 / 116 | `f32[3]` each | smoothed, uncorrected `eye_l`, `eye_r` |
| 128 | `f32` | setting: turn gain |
| 132 | `f32[3]` | setting: neck pivot → eyes (m, head axes) |
| 144 / 148 | `f32` each | setting: z gain, z reference (m) |
| 152..176 | `u32` × 6 | stage times (ns): camera delivery, detect, warp, landmarks, solve, filter |
| 176 | `u32[4]` | reserved, 0 |

The pose fields are valid when the packet has `FACE`; the settings always are.

### Control message (client → glassd)

16 bytes: magic `GLC1`, `version: u16` = 1, `op: u16`, `value: f32`, `reserved: u32`.

| op | Meaning | Scope |
|---|---|---|
| 1 | raw block on (non-zero) / off (0) | the sender |
| 2 | turn gain, clamped to 0..=1 | everyone |
| 3 | z gain, clamped to 0..=2 | everyone |
| 4 | z reference (m), clamped | everyone |
| 5 | z reference = the current uncorrected eye distance (ignored without a face) | everyone |

Non-finite values, unknown ops and malformed messages are ignored and counted. Settings last until `glassd` restarts; it logs the `glass.toml` line that would keep them.

### Order of the maths (`glass-track`)

1. Measured viewpoint − (1 − turn gain)·swing(measured quaternion), **before** the One Euro filter, so value and velocity are both right.
2. One Euro, then distance: `z' = ref + g·(z − ref)`, `vz' = g·vz`.
3. Both eyes shift so that their midpoint is the corrected `viewpoint` (as today).
4. A second One Euro on the uncorrected viewpoint feeds the raw block. With gains of 1 the two are identical.

---

## Step-by-Step Tasks

### T1: Protocol and client libraries

**File**: `crates/glass-proto/src/lib.rs`, `crates/glass-client/src/lib.rs`, `include/glass.h`, `clients/c/{glass_client,example}.c`
**What to do**: `Raw`, `Full` (packet + raw), `Control`, `VERSION` 2; offset asserts in Rust and C. Rust `request_raw()`, `latest_full()`, `recv_full()`, `send_control()`; C `glass_want_raw()`, `glass_latest_full()`, `glass_set()`. The existing calls keep their signatures. Receive buffers grow to 1024.
**Verify**: unit tests (layout, round trips, short/long/garbage raw part, a longer future block); project gate 1–4.
**Commit**: `[glass][P14][T1][proto] packet v2, raw block, control messages`

### T2: Correction in the tracker

**File**: `crates/glass-track/src/{tuning,pipeline,filter,config,lib}.rs`, `crates/glassd/src/{main,camera,fake,replay}.rs`, `glass.example.toml`
**What to do**: *Order of the maths* above. `[viewpoint]` `turn_gain`, `turn_pivot_mm`, `z_gain`, `z_ref_mm`; `glassd --turn-gain --z-gain --z-ref-mm`. `--fake` goes through the same correction.
**Verify**: unit tests: gains of 1 → corrected equals uncorrected bit for bit; the uncorrected values do not depend on the gains; a pure turn at gain 0 keeps the corrected eye still with ~0 velocity; `--fake` velocity still matches the finite difference; project gate 1–5.
**Commit**: `[glass][P14][T2][track] correct the viewpoint in the tracker`

### T3: Modes and live control in the server

**File**: `crates/glassd/src/{server,camera,main,replay}.rs`, `crates/glassd/tests/ipc.rs`, `tools/glass-cat/src/main.rs`
**What to do**: per-client mode; `publish` sends 128 or 320 bytes; read at most 4 messages per client per frame **after** publishing, no allocation. `glass-cat --raw`, `glass-cat --set turn-gain=0.4`.
**Verify**: IPC tests: a corrected-only and a raw client side by side; one client's setting reaches another; garbage and floods neither block nor crash; send-and-close still applies; project gate 1–5 in both modes.
**Commit**: `[glass][P14][T3][glassd] raw mode per client, live settings`

### T4: Slim down glass-window

**File**: `examples/window/src/{eye,input,config,main,console}.rs`, `examples/window/examples/eye_trace.rs`
**What to do**: delete `TurnGain`, `SwingTrack`, `ZGain`, their config and flags. Connect in raw mode (ask again after a reconnect). Render from the corrected eye; the world view's dummy uses the uncorrected eyes. `,` `.` `[` `]` send controls; the message and title show what `glassd` reports, or say it is missing or too old. `R` recentres x/y locally and sends op 5.
**Verify**: unit tests; `grep -rn 'swing\|TurnGain\|ZGain' examples/window/src` → nothing; project gate 1–4, 7.
**Commit**: `[glass][P14][T4][window] send settings to glassd, drop the local correction`

### T5: Prove the contract, document, close

**File**: `crates/glass-track/examples/pose_log.rs`, `README.md`, `context/`
**What to do**: `pose_log` from one pipeline run; README (two modes, layouts, control message, examples in Rust and C); harvest; live check by the user.
**Verify**: replay of the turns and moves clips through `glassd`; benilla's unmodified `glass_poll` example against the same replay.
**Expected observation**:
- **Confirms if**: at gain 0.4 the corrected x moves −18.5 / +19.7 mm ± 3 mm on turn-left / turn-right, at 0 within ±5 mm, shake x RMS at 0 ≤ 4.9 mm, uncorrected ≈ ±50 mm throughout; `glass_poll` shows the damped eye and follows `glass-cat --set`; `replay_signs.py` says `signs: ok`.
- **Refutes if**: `glass_poll` shows the uncorrected eye, or the corrected numbers differ from Plan 13's by more than that.
- **Latency** (gate step 6): a benchmark: ask the user first. Within noise if p50 and p99 move by less than the spread of 3 runs.

**Commit**: `[glass][P14][T5][docs] two data modes; contract checked with an unmodified client`

---

## Critical Files

| File | Change | Priority |
|------|--------|----------|
| `crates/glass-proto/src/lib.rs`, `include/glass.h` | Raw block, control message, v2 | P0 |
| `crates/glass-track/src/{tuning,pipeline}.rs` | The correction | P0 |
| `crates/glassd/src/server.rs` | Modes, reading clients | P0 |
| `examples/window/src/*` | Remove the correction, send settings | P0 |
| `tools/glass-cat/src/main.rs` | `--raw`, `--set` | P1 |
| `README.md` | The contract for client writers | P1 |

---

## Open Questions / Risks

1. **Risk: double correction** by an old `glass-window` build against a new `glassd`. *Mitigation*: both are built from this workspace; stated in the README.
2. **Risk: settings are shared.** A key press in one client changes the corrected data for all. *Mitigation*: intended (user); the raw block is never affected; stated in the README.
3. **Risk: reading clients slows the hot loop.** *Mitigation*: after publish, non-blocking, bounded; IPC flood test; latency runs with the user's go-ahead.
4. **Risk: a new client with an old `glassd`** gets no correction. *Mitigation*: `glass-window` says so when the packet is version 1.
5. **Question: does correcting before the filter still feel right at 0.4?** *How we'll settle it*: T5 replay numbers (done: same turns as Plan 13, less residue on fast shakes), then the user live. RESOLVED (T5): "Feels great!"; they then picked 0.5 for both gains.

---

## Verification Checklist

- [x] T1: `cargo test -p glass-proto -p glass-client` ok; the C example compiles with `-Werror` and its asserts hold
- [x] T2: at gains of 1 the corrected and uncorrected values are bit-identical in a test
- [x] T3: `glass-cat --set turn-gain=1` changes what a second client receives
- [x] T4: no correction maths left under `examples/window/src`
- [x] T5: benilla's unmodified `glass_poll` shows a turn-left of about −19 mm, not −49
- [x] All: the project gate (Rule A) passes on the final commit
- [x] All: findings harvested into `context/` (Rule D) — bytes on disk, re-read
- [x] All: plan + tracker `git mv`'d to `completed/`, `SERIES.md` marked done (Rule C)
