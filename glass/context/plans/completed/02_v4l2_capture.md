# Plan 02 — V4L2 webcam capture (fastest mode, drain-to-newest)

> **Status**: done
> **Created**: 2026-12-16
> **Depends on**: Plan 01
> **Goal**: `glass-capture` opens any V4L2 webcam in its fastest small raw mode and hands the hot loop the newest frame's Y/UV planes with its kernel timestamp. `glass-probe` measures what the camera really delivers, and `glassd` (camera mode) publishes one packet per captured frame, so capture→publish latency is measured end to end before any tracking exists.
> **Agent**: implementation agent

---

> **Before writing any code, re-read `context/plans/RULES.md` in full.**
> For historical context, completed plans live in `context/plans/completed/`.

---

## TL;DR

**What**: The webcam reader. Mode selection (GOALS G1), our own MMAP ring with non-blocking
drain-to-newest, exposure locking where the driver allows it, monotonic timestamps, a probe tool,
and `glassd` wired to the camera (packets with `FACE` cleared until tracking lands).

**Deliverables**:
1. `crates/glass-capture`: device discovery, mode enumeration + selection, `Capture` with an MMAP
   ring (3 buffers), `next_newest()` returning a borrowed `Frame` (Y plane, UV plane, strides,
   size, `t_ns` CLOCK_MONOTONIC, `sequence`, `drained`), exposure control best-effort.
2. `tools/glass-probe`: list devices/modes; stream N frames; report delivered fps, inter-frame
   jitter, sequence gaps, DQBUF latency; `--snapshot` writes the Y plane as PGM to `captures/`.
3. `glassd --device <path|auto>`: hot loop `next_newest → publish` (flags 0, `t_capture_ns` = buffer
   timestamp, `cam_fps_milli` set); optional `--cpu N` pinning.
4. Measured numbers (P1, ≥ 3 runs) for the built-in `apple-isp` camera in the tracker Evidence.
5. `context/v4l2.md` + `distilled.md` + README updated with what was confirmed.

**Estimated effort**: Medium–Large (1–2 days)

---

## Scope

**In**: `crates/glass-capture`, `tools/glass-probe`, camera mode in `crates/glassd`, README capture
sections, `context/`.
**Out**: face detection/landmarks/pose (tracking plan), ROI warp / NV12→RGB (tracking plan — this
plan only exposes planes), MJPEG decode (excluded unless no raw format exists; then: stop, record),
multi-planar (`VIDEO_CAPTURE_MPLANE`) devices — detect and refuse with a clear error, follow-up row.

---

## Context

GOALS G1: capture as fast as the hardware allows, raw formats, exposure locked, delivered fps within
2% of nominal. README *Architecture*: one hot thread, drain-to-newest, buffer timestamps start the
latency clock. `context/v4l2.md` holds the streaming recipe and exposure-vs-fps notes `[DOC]`.

### Pre-Identified Bug/Issue

Feature work. Today's camera facts, from a read-only ioctl probe (scratch script, not in the tree):

```bash
$ python3 -I fi.py /dev/video1      # VIDIOC_ENUM_FRAMEINTERVALS for NV12 at each size
640 480 ['30.00fps(1/30)']
1280 720 ['30.00fps(1/30)']
1280 960 ['30.00fps(1/30)']
1920 1080 ['30.00fps(1/30)']
1920 1440 ['30.00fps(1/30)']
$ python3 -I cap.py /dev/video1     # VIDIOC_QUERYCAP
apple-isp FaceTime HD Camera platform:22a000000.isp 0x4200001 ['VIDEO_CAPTURE', 'STREAMING']
```

### Prior Measurements

| Source | Metric | Result | Runs | Spread |
|--------|--------|--------|------|--------|
| Plan 01 tracker Evidence | fake-source recv−publish latency | (filled by Plan 01) | ≥ 3 | — |
| ENUM_FRAMEINTERVALS probe above | advertised max fps, `apple-isp` | 30 fps at every NV12 size | 1 (enumeration, deterministic) | — |

### Why our own MMAP ring on top of `v4l`

Rejected: **`v4l::io::mmap::Stream` as-is** — `CaptureStream::next()` re-queues the previous buffer
and then blocks for exactly one more, `v4l-0.14.0/src/io/mmap/stream.rs:190-209`; the buffer arena
is `pub(crate)` (`io/mmap/mod.rs:1`), so a caller cannot dequeue several buffers and read the newest
— drain-to-newest is impossible through it. **`nokhwa`/GStreamer** — hide buffer count, frame
interval and controls, add copies (README *Technology choices*). **Raw libc only** — re-implements
enumeration/controls that `v4l` does well.
Chosen: `v4l::Device` + `video::Capture` traits for caps/formats/sizes/intervals/params/controls
(`video/traits.rs:46-74`, `device.rs:81-242`), and a ~200-line ring of our own using the public raw
layer `v4l::v4l2::{ioctl, mmap, munmap}` (`v4l2/api.rs:19,33,53`) with `vidioc::VIDIOC_{REQBUFS,
QUERYBUF,QBUF,DQBUF,STREAMON}` (`v4l2/vidioc.rs:84-92`) and `v4l::v4l_sys` structs.

### Key Facts

| Fact | Value | How confirmed |
|---|---|---|
| Built-in camera node | `/dev/video1` = `apple-isp`, single-planar `VIDEO_CAPTURE` + `STREAMING` | QUERYCAP probe above, 2026-12-16 |
| Formats on `apple-isp` | NV12 only; sizes 640x480 … 1920x1440 (+ portrait) | `ffmpeg -f v4l2 -list_formats all -i /dev/video1`, 2026-12-16 (`context/v4l2.md`) |
| Max advertised fps on `apple-isp` | **30** at every size → G1's "≥ 60 fps" path cannot be exercised on this box | ENUM_FRAMEINTERVALS probe above, 2026-12-16 |
| `/dev/video0` | `apple-msr`, not a capture device (ffmpeg: "Not a video capture device") | ffmpeg 2026-12-16 |
| No ≥ 60 fps USB webcam available now | fast-path verification is a Follow-up | user answer, 2026-12-16 |
| `v4l` 0.14.0 exposes `Metadata { flags, timestamp, sequence }` and `Flags::TIMESTAMP_MONOTONIC = 0x2000` | usable to check the clock | `v4l-0.14.0/src/buffer.rs:64,103-113` |
| `apple-isp` buffers carry `TIMESTAMP_MONOTONIC` | unconfirmed | confirm in T2 (log the flags of the first DQBUF) |
| `apple-isp` exposes exposure/AE controls | unconfirmed | confirm in T3 (`query_controls` dump) |
| Whether `apple-isp` drops below 30 fps in dim light | unconfirmed | T5 measures in normal and dim light |
| NV12 in a single-planar buffer = Y plane (`bytesperline × height`) then interleaved UV (`bytesperline × height/2`) | layout | V4L2 pixfmt-nv12 docs `[DOC]`; confirm `bytesperline`/`sizeimage` from G_FMT in T2 |
| `v4l2-ctl` not installed | use `glass-probe` / ffmpeg | `command -v v4l2-ctl` 2026-12-16; SERIES constraint |

---

## Step-by-Step Tasks

### Wave 1 — capture library (exits when `glass-probe` streams the built-in camera)

### T1: Device discovery + mode selection

**File**: `crates/glass-capture/{Cargo.toml,src/lib.rs,src/mode.rs}` (new); add `v4l = "0.14"` to workspace deps

**What to do**: Start the plan (Status/SERIES/tracker start date, RULES *Tracker Format*).
`list_devices()`: `/dev/video*` that report `VIDEO_CAPTURE` + `STREAMING` (skip metadata/m2m/
MPLANE-only nodes; MPLANE-only → listed as "unsupported (MPLANE)"). `auto` = first capture device.
`enumerate_modes(&Device) -> Vec<Mode { fourcc, w, h, interval: Fraction }>` covering discrete
and stepwise sizes/intervals (stepwise → evaluate the min size ≥ 320x240 and max size).
`select_mode(&[Mode], &Prefs) -> Option<Mode>`, a **pure function**: highest fps first; among those,
format rank GREY > NV12 > YUYV (MJPEG only if `prefs.allow_mjpeg`); then smallest area with
`w ≥ 320 && h ≥ 240`; tie → landscape. Unit tests with synthetic mode tables: (a) the `apple-isp`
table above → NV12 640x480 @30; (b) a typical UVC table (YUYV 640x480@30, 320x240@60, MJPEG
1280x720@60, 640x480@120 MJPEG-only) → YUYV 320x240@60 without MJPEG, 640x480@120 with
`allow_mjpeg`; (c) an empty table → `None`.

**Verify**:
```bash
cargo test -p glass-capture mode:: 2>&1 | grep 'test result'    # → ok, ≥ 3 tests
cargo fmt --all --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace
```

**Commit**: `[glass][P2][T1][capture] add device discovery and pure fastest-small-raw mode selection with tests`

### T2: MMAP ring with non-blocking drain-to-newest

**File**: `crates/glass-capture/src/ring.rs`, `src/frame.rs`, `examples/smoke.rs` (new)

**What to do**: `Capture::open(path, &Mode, n_bufs = 3)`: open `O_RDWR | O_NONBLOCK`; `set_format`
then `set_params` with the mode interval; **read back** `format()`/`params()` and record the actual
size, `bytesperline`, `sizeimage`, interval (driver may adjust — log any difference at `warn`).
REQBUFS(MMAP, n) → QUERYBUF + `mmap` each → QBUF all → STREAMON. `next_newest(&mut self,
timeout) -> Result<Frame<'_>>`:
1. if a frame is still held from the previous call, QBUF it;
2. `poll(POLLIN, timeout)`; DQBUF (non-blocking fd) → `newest`;
3. loop DQBUF until `EAGAIN`: each success QBUFs the previous `newest` immediately and replaces it;
   count `drained`;
4. return `Frame { y: &[u8], uv: Option<&[u8]>, stride, w, h, fourcc, t_ns, sequence, drained }`
   (YUYV: `y` = the packed buffer with `stride`, plane split documented).
`t_ns` from the buffer timestamp; if `TIMESTAMP_MONOTONIC` is absent, log once at `warn` and stamp
`clock_gettime(MONOTONIC)` at DQBUF instead (flagged in `Frame`). `Drop`: STREAMOFF, munmap,
REQBUFS(0). No allocation after `open`. Unit-test what is testable without hardware (plane offset
math for NV12/YUYV/GREY from `bytesperline`/`sizeimage`).

**Verify**:
```bash
cargo test -p glass-capture 2>&1 | grep 'test result'      # → ok
cargo run -q -p glass-capture --example smoke -- /dev/video1 90   # tiny example: 90 frames, prints seq, t_ns delta, drained, first buffer flags
# → ~30 fps deltas (≈33.3 ms), sequence increments by 1, flags show TIMESTAMP_MONOTONIC (or the warn line) — record which
cargo fmt --all --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace
```

**Expected observation**:
- **Confirms if**: deltas ≈ 33.3 ms ±2%, no sequence gaps with an idle consumer, `drained == 0` normally.
- **Refutes if**: deltas ≈ 66 ms (driver ignored S_PARM or AE halved fps), or gaps with an idle consumer (ring too small / QBUF path wrong).
- **Within noise if**: isolated ±1 ms delta jitter.

**Commit**: `[glass][P2][T2][capture] add own MMAP ring with non-blocking drain-to-newest and monotonic frame timestamps`

### T3: Exposure control (best-effort, per driver)

**File**: `crates/glass-capture/src/controls.rs` (new)

**What to do**: Dump `query_controls()` (name, id, type, min/max/default/current) at `debug`, and
in `glass-probe --controls`. `Exposure::{Auto, Locked, Manual(us)}`: for UVC-style ids
(`V4L2_CID_EXPOSURE_AUTO` → `V4L2_EXPOSURE_MANUAL`, `V4L2_CID_EXPOSURE_ABSOLUTE` (100 µs units)
clamped ≤ frame interval, `V4L2_CID_EXPOSURE_AUTO_PRIORITY` = 0 — the control known as
`exposure_dynamic_framerate`). `Locked` = read current absolute exposure then switch to manual
with that value. A missing control → `info` "exposure control not supported by <driver>", never an
error. Record the `apple-isp` control list verbatim in `context/v4l2.md`.

**Verify**:
```bash
cargo run -q -p glass-probe -- --controls /dev/video1    # → full control table (record in v4l2.md, even if empty)
cargo fmt --all --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace
```

**Commit**: `[glass][P2][T3][capture] add best-effort exposure lock/manual control with driver capability dump`

### Wave 2 — tools + daemon (exits when glassd publishes camera-timestamped packets)

### T4: `glass-probe` tool

**File**: `tools/glass-probe/{Cargo.toml,src/main.rs}` (new)

**What to do**: clap: `[device]` (default auto), `--list`, `--controls`, `--frames N` (default 300),
`--mode WxH@fps[:FOURCC]` override, `--exposure auto|locked|<us>`, `--snapshot <path.pgm>`.
Streams N frames via `next_newest` and prints: selected vs actual mode, delivered fps (from first/last
`t_ns`), inter-frame interval mean/std/p99/max, sequence gaps, `drained` total, DQBUF latency
(`now − t_ns` at return) p50/p99. `--snapshot` writes the newest Y plane as binary PGM (P5).
Exit 1 if fps deviates > 2% from the selected mode's nominal (G1 pass condition, mechanical).

**Verify**:
```bash
cargo run -q --release -p glass-probe -- --list
cargo run -q --release -p glass-probe -- /dev/video1 --frames 300 --snapshot captures/probe_$(date +%F)_apple-isp_640x480.pgm; echo "exit=$?"
# → mode NV12 640x480@30, fps 29.4–30.6, exit=0; then LOOK at the PGM (gate step 7: a recognisable grayscale image of the room/face, not noise/green)
cargo fmt --all --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace
```

**Commit**: `[glass][P2][T4][tools] add glass-probe: modes, controls, fps/jitter/gap/latency report and PGM snapshot`

### T5: Measure the built-in camera (P1)

**File**: `context/plans/completed/02_v4l2_capture_tracker.md` (Evidence), `captures/` (gitignored), `context/v4l2.md`

**What to do**: Environment check first (P1.5: AC power, no heavy background load). Run
`glass-probe --frames 900` ×3 in normal room light with `--exposure auto`, ×3 with `locked` (if the
control exists), ×3 in dim light with `auto`. Save stdout to `captures/probe_<date>_<variant>_<run>.txt`.
Record fps, interval std/p99, gaps, DQBUF latency p50/p99 with spread.

**Verify**:
```bash
ls captures/probe_$(date +%F)_*.txt | wc -l     # → ≥ 6 (9 if exposure lock exists)
```

**Expected observation**:
- **Confirms if**: ~30.0 fps ±2% in normal light with no gaps; DQBUF latency p99 ≤ 2 ms.
- **Refutes if**: < 29.4 fps in normal light (G1 fails on this camera — record; do not tune the pass condition).
- **Within noise if**: fps differences between auto/locked under 0.3 fps across runs.
- Dim light with `auto` dropping to ~15–20 fps would confirm the exposure-vs-fps hazard (`context/v4l2.md`) — record either way.

**Commit**: `[glass][P2][T5][capture] record apple-isp fps/jitter/latency measurements (3 runs per variant)`

### T6: `glassd` camera mode

**File**: `crates/glassd/src/main.rs`, `crates/glassd/src/camera.rs` (new), `crates/glassd/Cargo.toml`

**What to do**: `--device <path|auto>` (mutually exclusive with `--fake`; default when neither:
`auto`), `--exposure`, `--mode`, `--cpu N` (`sched_setaffinity` of the hot thread; log success or
EPERM). Hot loop on the main thread: `next_newest(100 ms)` → build packet (flags 0, `t_capture_ns =
frame.t_ns`, `cam_fps_milli` from the measured EMA of frame deltas, `seq` += 1) → `t_publish_ns` →
`server.publish`. Track per-stage timings (dqbuf-return, build, publish) in pre-allocated rings;
log p50/p99 every 5 s at `info`. Timeout with no frame → `warn` and keep looping; device vanished
(`ENODEV`) → error exit with a clear message. Zero allocations in the loop (verify by inspection
now; the counting allocator lands with the tracking plan — Follow-up row).

**Verify**:
```bash
cargo build -q --release -p glassd -p glass-cat
target/release/glassd --device /dev/video1 & GP=$!; sleep 2; target/release/glass-cat --count 300 --check --stats; echo "exit=$?"; kill $GP
# → SHA banner == git rev-parse --short HEAD; rate ≈ 30 Hz; flags 0; publish−capture p50/p99 reported (record 3 runs, P1)
cargo fmt --all --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace
# + gate step 5 (--fake still works) and step 6 (live numbers into Evidence)
```

**Expected observation**:
- **Confirms if**: publish−capture p99 < 3 ms (capture path overhead only; budget README *Latency budget* "Driver → DQBUF < 0.5 ms" + build/send).
- **Refutes if**: p99 > 5 ms — the driver timestamp is taken early (SOE vs EOF) or the loop stalls; investigate and record which.
- **Within noise if**: run-to-run p99 spread < 0.5 ms.

**Commit**: `[glass][P2][T6][glassd] add camera mode: newest-frame loop publishing capture-timestamped packets with stage timings`

### T7: Docs and knowledge harvest

**File**: `README.md`, `GOALS.md` (only if a target must be annotated), `context/v4l2.md`, `context/distilled.md`, `context/pitfalls.md`

**What to do**: README *Building and running*: real `glass-probe`/`glassd --device` commands;
*Platforms*: built-in M2 camera = 30 fps NV12 (measured, with date). `v4l2.md`: replace `[TODO]`
items now confirmed (timestamps flag, controls list, actual frame intervals) with `[LIVE <date>]`.
`distilled.md`: v4l crate stream limitation (`stream.rs:190`, arena `pub(crate)`) `[SOURCE]` and the
measured camera numbers. Any multi-attempt bug → `pitfalls.md` (and slop `context/pitfalls.md` if
generic).

**Verify**:
```bash
grep -n 'TODO' context/v4l2.md     # → only items still genuinely unconfirmed, each named in tracker Follow-ups
cargo fmt --all --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace
```

**Commit**: `[glass][P2][T7][docs] document capture commands and measured apple-isp behaviour; harvest v4l2 findings`

---

## Critical Files

| File | Change | Priority |
|------|--------|----------|
| `crates/glass-capture/src/ring.rs` | *new* — MMAP ring, drain-to-newest | P0 |
| `crates/glass-capture/src/mode.rs` | *new* — mode enumeration + pure selection | P0 |
| `crates/glass-capture/src/frame.rs` | *new* — borrowed frame + plane layout | P0 |
| `crates/glassd/src/camera.rs`, `main.rs` | *new*/update — camera hot loop | P0 |
| `tools/glass-probe/src/main.rs` | *new* — measurement tool (G1 pass condition) | P0 |
| `crates/glass-capture/src/controls.rs` | *new* — exposure | P1 |
| `Cargo.toml` | add `v4l` to workspace deps | P1 |
| `context/v4l2.md`, `distilled.md`, `README.md` | update | P1 |

---

## Open Questions / Risks

1. **Is the effect above noise?** — ANSWERED (T5): fps spread 0.016 across runs, DQBUF p99 spread 155 µs floating / 10 µs pinned. Baseline plan; record 3-run spread for fps and latency so the
   tracking plan's added cost is measurable against it.
2. **Does it survive a restart?** — DEFERRED: every probe run re-opened the camera with identical fps (29.29–29.31 over 7 runs, 2 sessions ~7 h apart); a reboot was not tested. Re-run T5's normal-light variant after a reboot or camera
   re-open; one-session camera numbers are provisional.
3. **Risk: G1's ≥ 60 fps path is unverifiable on this box** — still open, carried by the Follow-ups row. (camera max 30 fps). *Mitigation*: pure
   `select_mode` tests cover the selection logic with a synthetic 60/120 fps table; a Follow-up row
   carries live verification to a USB webcam / the x86 box.
4. **Risk: `apple-isp` timestamps are not CLOCK_MONOTONIC or are start-of-exposure.** *Mitigation*:
   T2 logs the flags; fallback stamping at DQBUF; README latency definitions note which is used.
5. **Risk: the driver ignores S_PARM or adjusts the format.** *Mitigation*: read back G_FMT/G_PARM,
   warn on difference, `glass-probe` exit code enforces the nominal fps.
6. **Question: is 3 buffers right?** *How we'll settle it*: T5 records gaps; if gaps appear with an
   idle consumer, try 4 and record both (one change at a time, P1.4).
7. **Risk: MPLANE-only webcams (some newer ISPs)**. *Mitigation*: detected and refused with a clear
   message; support — deferred — no such device in hand.

---

## Verification Checklist

- [x] T1: `select_mode` tests pass: apple-isp table → NV12 640x480@30; UVC table → YUYV 320x240@60 (MJPEG excluded)
- [x] T2: smoke example: ~33.3 ms deltas, no gaps idle, timestamp flag recorded — **deltas as written INVALID** (dark room: 66.6 ms = 15 fps after 11 frames, AE; T2 row); no gaps + flag recorded hold
- [x] T3: `apple-isp` control table recorded verbatim in `context/v4l2.md` (even if no exposure control)
- [x] T4: `glass-probe` exit 0 at ~30 fps; PGM snapshot looked at and recognisable — **as written INVALID (2026-12-17)**: exit 1 at 29.30 fps (G1 −2.3 %, the camera at this light level, measured in T5); the PGM part holds (recognisable room + face)
- [x] T5: ≥ 6 capture files; Evidence rows with mean + spread per variant — 2026-12-17: 10 probe files; lit 29.29–29.31 fps (G1 refuted on this camera, recorded), P-core DQBUF p99 70–80 µs
- [x] T6: `glassd --device` → `glass-cat --check --stats` exit 0 at ~30 Hz; publish−capture p50/p99 recorded (3 runs) — **'~30 Hz' as written INVALID**: the 3 runs were in a dark room at 15 Hz (T6 row); exit 0 + p50/p99 recorded hold
- [x] T7: `[TODO]`s in `v4l2.md` resolved or listed in Follow-ups; README commands run as written
- [x] All: the project gate (Rule A) passes on the final commit (steps 1–6) — 1–5 on 732166d; 6 via the user's running glassd ×3 (tracker Evidence)
- [x] All: findings harvested into `context/` (Rule D) — bytes on disk, re-read (T7: distilled.md ×2, pitfalls.md, v4l2.md; close: slop pitfalls.md)
- [x] All: plan + tracker `git mv`'d to `completed/`, `SERIES.md` marked done (Rule C)
