# Plan 08 — Recorded-frame replay source: tracking tests without a human at the camera

> **Status**: done
> **Created**: 2026-12-17
> **Depends on**: Plan 02, Plan 04
> **Goal**: `glass-probe --record` writes a looping-safe NV12 clip once, and `glassd --replay <clip> --replay-fps N` tracks it through the same hot path as the camera, so latency and axis-sign checks run unattended.
> **Agent**: implementation agent

---

> **Before writing any code, re-read `context/plans/RULES.md` in full.**
> For historical context, completed plans live in `context/plans/completed/`.

---

## TL;DR

**What**: Record two clips of the user once (90 s still, ~60 s of prompted moves). Then replay them
through glassd's real tracking loop at a chosen rate (30/60/120 fps), so Plan 05's latency runs
and gate step 6 no longer need a person at the webcam.

**Deliverables**:
1. A `.glassrec` v1 clip format (header + packed NV12 frames), with a shared encoder/decoder.
2. `glass-probe --record <file> --frames N [--prompts still|moves]`, writing a cues sidecar for moves.
3. glassd's per-frame hot path extracted into a `FrameLoop` (camera behaviour unchanged).
4. `glassd --replay <file> [--replay-fps N] [--replay-frames N]`: ping-pong playback,
   camera-like drain semantics.
5. Two recorded clips, a replay-vs-live parity measurement, a replay-based gate step 6, and docs.

**Estimated effort**: Medium (1 day). Human time: about 4 minutes, once (T4 + T5).

---

## Scope

**In**: `crates/glass-capture` (new `rec` module), `tools/glass-probe`, `crates/glassd`
(`camera.rs` refactor, new `replay.rs`, `main.rs` flags), RULES gate step 6, README, `context/`.
**Out**: the packet layout, the tracker/pose/filter, MJPEG/YUYV clips (NV12 only), compression,
recording from inside glassd. If a fix needs to cross this line, **stop** and record the blocker
in the tracker instead of expanding scope.

---

## Context

Plan 05 T4 needs the user sitting still in front of the webcam for ~8 minutes, and T9 needs it
again. Gate step 6 needs it on every tracking change. On 2026-12-17 the user stopped T4 partway
and asked for a one-time recording that is looped instead. Because replay is decoupled from the
camera, it can also run at 60 or 120 fps, which isolates the duty-cycle effect Plan 05 is fighting.

### Pre-Identified Bug/Issue

Today the only offline input is one frame (`glass-probe --dump-nv12`), and glassd's tracked path
only runs from a live camera:

```bash
$ grep -n "dump_nv12\|fn run" tools/glass-probe/src/main.rs crates/glassd/src/camera.rs
tools/glass-probe/src/main.rs:46:    dump_nv12: Option<PathBuf>,
tools/glass-probe/src/main.rs:220:fn run(args: Args) -> Result<bool> {
tools/glass-probe/src/main.rs:268:    if args.dump_nv12.is_some() && &neg.mode.fourcc != b"NV12" {
tools/glass-probe/src/main.rs:292:        if args.dump_nv12.is_some() && i + 1 == args.frames {
tools/glass-probe/src/main.rs:343:    if let Some(p) = &args.dump_nv12 {
crates/glassd/src/camera.rs:156:pub fn run(
$ target/release/glassd --help | grep -c replay
0
```

### Prior Measurements

| Source | Metric | Result | Runs | Spread |
|--------|--------|--------|------|--------|
| P2 tracker T5 | DQBUF − driver timestamp | p99 70–80 µs pinned, ~0.5 ms unpinned | 3 | — |
| P5 tracker T2 smoke | live capture→publish, uclamp 1024, unpinned | p50 5.93–6.04 ms (one outlier 12.7) | 5 × 150 pkts | not a measurement |
| `distilled.md` apple-isp entry | delivered fps, lit room | 29.29 fps (nominal 30) | — | — |

### Why [Approach]

**Replay inside glassd, through the same per-frame code as the camera.** The numbers then measure
the real hot loop: the same `Pipeline`, packet fill, publish and stage rings. Rejected: a separate
replay harness binary, which would drift from glassd and measure something else.

**Record with glass-probe, not glassd.** glass-probe is already the capture tool (`--dump-nv12`),
and recording inside glassd would add file I/O to the loop being measured.

**Ping-pong playback.** A forward loop jumps from the last pose to the first, and the filter and ROI
tracker would see a teleport every 90 s. Playing forward then backward keeps the motion continuous.

**Drain to the current frame on overrun**, like the camera's `next_newest`. Queueing would turn one
slow frame into a burst and measure a pipeline the camera never runs.

### Key Facts

| Fact | Value | How confirmed |
|---|---|---|
| Packed NV12 layout | Y rows (w×h), then CbCr rows (w×h/2), no stride padding; 640×480 → 460 800 B | `pack_nv12` `tools/glass-probe/src/main.rs:142` [REPO]; `captures/frame_2026-12-17_centre_640x480.nv12` is 460 800 B (`ls -la`, 2026-12-17) |
| Tracker reads packed frames | `Nv12::packed(data, w, h)` | `crates/glass-track/src/warp.rs:55` [REPO] |
| Camera hot-loop body | track → fill/clear → stamp → publish → stage rings → 5 s log | `crates/glassd/src/camera.rs:206-306` [REPO] |
| Absolute-deadline sleep exists | `sleep_until(t_ns)` via `clock_nanosleep_absolute` | `crates/glassd/src/main.rs:79` [REPO] |
| Clip size | 90 s × 29.29 fps × 460 800 B ≈ 1.21 GB; RAM 23 GB (19 available); `/home` 211 GB free | `free -g`, `df -h .`, 2026-12-17 |
| Frame drop signals | `Frame::drained` (older frames skipped), driver `sequence` gaps | `crates/glass-capture/src/frame.rs:37-60` [REPO] |
| `captures/` is gitignored | `glass/.gitignore:2:/captures/` | `git check-ignore -v`, 2026-12-17 |

### Rejected Claims

- **"Replay latency equals live latency."** Not by construction: replay's `t_capture_ns` is the tick
  time, so it leaves out the driver→DQBUF delivery (~70 µs pinned) and the camera's own timing
  jitter. T5 measures how close it is; the README states what it excludes.

---

## Step-by-Step Tasks

### T1: `.glassrec` format + `glass-probe --record`

**File**: `crates/glass-capture/src/rec.rs` (*new*), `crates/glass-capture/src/lib.rs`, `tools/glass-probe/src/main.rs`

**What to do**:
- `rec.rs`: `RecHeader { width, height, fps_milli, frames, frame_bytes }` with
  `encode() -> [u8; 64]` and `decode(&[u8]) -> io::Result<RecHeader>`. Layout: magic `GLASSREC`,
  u32 version = 1, fourcc `NV12`, u32 width, height, fps_milli, frame_bytes, u64 frames, then zero
  padding to 64; little-endian. `RecHeader::check_len(file_len)` validates `64 + frames × frame_bytes`.
  Tests: round trip, bad magic, wrong version, truncated file.
- glass-probe: `--record <file>` (NV12 only) packs every streamed frame with `pack_nv12` and writes
  it through a `BufWriter`. It writes the header with `frames = 0` first and patches the count at
  the end (seek). `--prompts still|moves` prints cues on stderr at fixed frame indices; `moves` also
  writes `<file>.cues` (`frame_index cue` per line). Run summary: seq gaps and drained; **exit
  non-zero if either is > 0**.

**Verify**:
```bash
cargo test -p glass-capture rec                                   # → 4 tests pass
target/release/glass-probe --record $S/t.glassrec --frames 60     # → "seq gaps: 0  drained: 0", exit 0
stat -c %s $S/t.glassrec                                          # → 27648064 (64 + 60 × 460800)
# project gate 1–4 (glass-probe is not in gate 5)
```

**Commit**: `[glass][P8][T1][capture] add the .glassrec clip format and glass-probe --record`

### T2: extract glassd's per-frame hot path into `FrameLoop`

**File**: `crates/glassd/src/camera.rs`

**What to do**: move the loop body after `next_newest` (track, fill/clear, stage rings, stamp,
publish, the 5 s log windows) into `pub struct FrameLoop` (rings, scratch, packet, `FpsEma`, seq,
window counters, tracking) with `fn handle(&mut self, server, frame: Option<&Nv12>, t_cap, t_dq,
drv_seq, drained) -> Result<()>` (`None` frame = `--no-track`). `camera::run` keeps capture,
exposure and error handling, and calls `handle`. No behaviour change, same log text. It does not
allocate (same rule as today).

**Verify**: `cargo test -p glassd` (ring + EMA tests unchanged); `glassd --no-track` on the
camera + `glass-cat --count 150 --stats --check` → `check: ok`, ~29 Hz, stage log line in the same
format; gate 1–5.

**Commit**: `[glass][P8][T2][glassd] extract the per-frame hot path into FrameLoop`

### T3: `glassd --replay`

**File**: `crates/glassd/src/replay.rs` (*new*), `crates/glassd/src/main.rs`, `README.md`

**What to do**:
- Flags: `--replay <file>`, `--replay-fps <f64>` (default 30, range (0, 1000]), `--replay-frames
  <N>` (use the first N). `--replay` conflicts with `--fake`, `--device`, `--mode`, `--exposure`,
  `--no-track`.
- Load the clip fully into RAM (`std::fs::read`, header checked) before binding the socket. Apply
  `--uclamp-min` and load the pipeline exactly as camera mode does.
- Loop: frame `k` is due at `start + k × period`. `sleep_until(due)`; `t_cap = due`, `t_dq = now`.
  If `now` is already past later ticks, skip to the newest due tick and set `drained` = the number
  skipped. Clip index = `pingpong(k, n)` (0…n−1, n−2…1, repeat; n = 1 → 0). Call
  `FrameLoop::handle` with `drv_seq = k`.
- Banner: `replay <file> @ <fps> fps, <n> frames (<MB> MB)`.
- Unit tests: `pingpong` for n = 1, 2, 5 over two cycles; the drain arithmetic (due/now →
  index, skipped).

**Verify**:
```bash
for r in 30 60 120; do GLASS_SOCKET=$S/p8.sock target/release/glassd --replay $S/t.glassrec --replay-fps $r & G=$!; sleep 4
  target/release/glass-cat --count 300 --stats --check | head -3; kill $G; wait $G; done
# → check ok, rate within 1 % of r, seq gaps 0; banner shows the SHA (stage before building)
# project gate 1–5
```

**Commit**: `[glass][P8][T3][glassd] add --replay: track a recorded clip at a chosen rate`

### T4: record the two clips (human, once)

**File**: `captures/rec_2026-12-17_still_90s.glassrec`, `captures/rec_2026-12-17_moves_60s.glassrec` + `.cues` (gitignored); tracker Evidence

**What to do**: ask the user first. Still: ~60 cm, facing the screen, `--frames 2700
--prompts still`. Moves: `--frames 1800 --prompts moves`, about 5 s per cue. No other glassd on
the camera. Record sha256, frame count, size, gaps/drained (must be 0), tuned, AC, light level
(mean luma of frame 0).

**Verify**: both runs exit 0 with `seq gaps: 0  drained: 0`; `glassd --replay` on each gives
`FE--` packets for most frames (face fraction recorded).

**Commit**: `[glass][P8][T4][capture] record the still and moves clips; checksums in Evidence`

### T5: replay vs live parity (human: ~1 min, right after T4)

**File**: tracker Evidence; `captures/p08_t5_2026-12-17/`

**What to do**: in the same sitting, one live run: glassd defaults, `glass-cat --count 1000 --stats`,
stage log kept. Then, without the human, 3 runs of `glassd --replay <still> --replay-fps 29.29`
(the measured live rate) × 1000 packets. Same build, `balanced`, AC, per-run env as in Plan 05 T1.

**Expected observation** (written 2026-12-17, before running):
- **Confirms if**: replay landmark p50 within 10 % of live, and replay capture→publish p50 within
  live ± 0.3 ms.
- **Refutes if**: landmarks differ by > 10 % (e.g. memory/cache effects of a 1.2 GB clip vs DMA
  buffers), or face fraction differs by > 5 points.
- **Within noise**: anything inside the 3 replay runs' own spread.

**Commit**: `[glass][P8][T5][measure] replay vs live parity on the still clip`

### T6: replay-based gate step 6 + docs + harvest

**File**: `context/plans/RULES.md` (gate step 6), `README.md`, `context/distilled.md`, `context/pitfalls.md` (if anything bit)

**What to do**: rewrite gate step 6 so latency runs on `glassd --replay <still clip>` (3 × 1000,
no human), and the axis-sign check replays the moves clip and checks each cue segment's `viewpoint`
sign against README *Coordinate frames* (a small `tools/` script over `glass-cat` output +
`.cues`, or manual reading if a script is not worth it; say which). Keep a "live camera" sub-step
only for changes to `glass-capture`/camera code. README: `--record`, `--replay`, the format, and
what replay leaves out. distilled: the format and the parity result.

**Verify**: run the new gate step 6 end to end with no human; re-read every edited file; gate 1–5.

**Commit**: `[glass][P8][T6][docs] make gate step 6 replay-based; document record/replay`

---

## Critical Files

| File | Change | Priority |
|------|--------|----------|
| `crates/glass-capture/src/rec.rs` (*new*) | clip header encode/decode | P0 |
| `tools/glass-probe/src/main.rs` | `--record`, `--prompts`, cues | P0 |
| `crates/glassd/src/camera.rs` | `FrameLoop` extraction | P0 |
| `crates/glassd/src/replay.rs` (*new*), `crates/glassd/src/main.rs` | `--replay*` | P0 |
| `context/plans/RULES.md` | gate step 6 | P1 |
| `README.md`, `context/distilled.md` | docs, harvest | P1 |

Priority values: `P0` = blocking, `P1` = important, `P2` = nice-to-have.

---

## Open Questions / Risks

1. ~~**Does replay match live?** Replay frames come from a 1.2 GB heap buffer (cache-cold, as DMA
   frames are), and `t_capture_ns` is the tick, not a sensor time. *How we'll settle it*: T5 parity.~~
   RESOLVED (T5): at p50, yes. Capture→publish 6.11–6.20 ms (replay, 3 runs) vs 6.05 ms (live);
   landmarks 5.69–5.80 vs 5.69 ms. The tails are set by an intermittent slow mode present in both
   (tracker Notes).
2. ~~**Can glass-probe sustain 30 fps while writing 13.8 MB/s?** *Mitigation*: `BufWriter`, and the
   recorder fails on any drained frame; if it does, write from a second thread with a frame queue.~~
   RESOLVED (T1, T4): `BufWriter` was enough. 0 drained / 0 gaps for 300 frames to the NVMe and for
   the 2700- and 1800-frame clips.
3. **Lighting and pose are frozen into the clip.** Tracking changes that matter under other
   conditions won't show up in replay. *Mitigation*: gate step 6 keeps a live sub-step for camera
   changes; re-record when the setup changes (the date is in the filename).
   *Deferred — standing caveat by design (close, 2026-12-17)*: the mitigation is in place (RULES gate
   step 6 live sub-step; README says what replay leaves out).
4. ~~**The clip is the user's face** and stays local: gitignored, never committed or uploaded.~~
   RESOLVED (T4): clips live only in `captures/` (`glass/.gitignore:2`), and no commit adds one.
5. **Ping-pong reverses motion**: velocity flips sign at the turnarounds, which is harmless for
   latency. The axis-sign check uses only the forward pass, keyed on `.cues`.
   RESOLVED (T6): `tools/replay_signs.py` keeps forward-pass packets only (`seq mod (2n−2) < n`);
   6/6 signs pass.

---

## Verification Checklist

- [x] T1: a 60-frame recording is 27 648 064 B, decodes, with 0 gaps / 0 drained; rec tests pass
- [x] T2: `glassd --no-track` on the camera: `check: ok`, ~29 Hz, same log format; glassd tests pass
- [x] T3: replay at 30/60/120 fps: rate within 1 %, `check: ok`, 0 seq gaps, `FE--` packets
- [x] T4: both clips recorded with 0 gaps/drained; sha256 + frame counts in Evidence
- [x] T5: replay vs live landmark and capture→publish p50s recorded (3 replay runs, spread)
- [x] T6: gate step 6 runs end to end with no human; README + distilled updated and re-read
- [x] All: the project gate (Rule A) passes on the final commit
- [x] All: findings harvested into `context/` (Rule D) — bytes on disk, re-read
- [x] All: plan + tracker `git mv`'d to `completed/`, `SERIES.md` marked done (Rule C)
