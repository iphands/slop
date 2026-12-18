# glass

**Turn your monitor into a pane of glass.**

`glass` is a low-latency, webcam-based head, face and eye tracker written in Rust. It samples a
webcam as fast as the hardware allows, solves your head pose in 6DoF plus the 3D position of
each eye, and pushes the result to any number of local programs over a Unix socket. Those
programs re-project their 3D scene through the screen as if it were a window — move your head
left and you see around the right edge of the "window frame", lean in and the world widens.

This is *head-coupled perspective* (a.k.a. fish-tank VR, popularised by Johnny Lee's 2007
Wii-remote demo), done with nothing but the camera already on your laptop or monitor.

> Status: **working end to end on the M2 (2026-12-17).** The wire protocol, the socket layer,
> `glassd --fake`, `glass-cat`, the Rust and C client libraries, V4L2 capture (`glass-probe`), the
> demo scene (`glass-window`) and **live tracking** (face detection, 478 landmarks with iris, EPnP
> head pose, eyes, One Euro filter — `glassd` in camera mode) exist. Measured on the M2:
> capture→publish **p50 3.23 ms, p99 3.74 ms** over 10 000 frames of a recorded clip, inside the
> G2 goal of 5 / 8 ms (Plan 05; see GOALS G2). Sections or items marked *(planned)* do not exist
> yet. Anything not yet measured is labelled as an estimate or a target.

---

## Contents

1. [How it works](#how-it-works)
2. [Architecture](#architecture)
3. [Latency budget](#latency-budget)
4. [Technology choices](#technology-choices)
5. [Coordinate frames](#coordinate-frames)
6. [Wire protocol](#wire-protocol)
7. [Writing a client](#writing-a-client)
8. [The off-axis projection](#the-off-axis-projection)
9. [Configuration](#configuration)
10. [Platforms and acceleration](#platforms-and-acceleration)
11. [Repository layout](#repository-layout)
12. [Building and running](#building-and-running)
13. [Roadmap](#roadmap)
14. [References](#references)

---

## How it works

```
 webcam ──► capture ──► face ROI ──► 478 landmarks ──► 6DoF head pose ──► filter ──► socket ──► clients
  (V4L2)   (raw Y/UV,   (detector     (incl. iris)      (EPnP + LM vs     (One Euro  (SEQPACKET  (off-axis
            no decode)   only on                         canonical face)   + predict) push, 128B) projection)
                         track loss)
```

1. **Capture.** Open the camera through V4L2 directly (memory-mapped buffers, no copies). Pick
   the *fastest* mode at a small resolution (e.g. 320x240 or 640x480 at the highest frame
   rate the sensor offers; with tracking on, at least 640x480). YUYV frames are converted to NV12
   for the tracker (~0.11 ms at 640x480); NV12 frames are read in place. Lock exposure so auto-exposure cannot quietly halve the frame rate in
   a dim room. Always process the *newest* frame; stale queued frames are dropped.
2. **Find the face.** A tiny face detector (BlazeFace, 128x128 input) runs only when we have no
   track. While tracking, the region of interest for the next frame comes from the previous
   frame's landmarks, so the detector is skipped almost always.
3. **Landmarks.** The face crop is warped (rotation-normalised) into the landmark model's input,
   which outputs 478 3D landmarks including 10 iris points. RGB is synthesised only inside that
   small crop, straight from the camera's Y and UV planes; the full frame is never converted.
4. **Head pose.** A rigid 3D face template (MediaPipe's canonical face model, restricted to
   stable vertices — no jaw, no lips) is fitted to the 2D landmarks with EPnP, then refined
   with Levenberg–Marquardt. The result is rotation + translation of the head in camera space.
5. **Eyes.** Iris centres are back-projected to the head's depth, giving each eye's 3D position.
   The **viewpoint** — the midpoint between the eyes — is what a head-coupled renderer needs.
   Per-eye positions are there for stereo clients.
6. **Correct, filter and predict.** Turning your head swings your eyes sideways; glassd removes part
   of that ([corrections](#corrections)), so every client gets the better eye without doing anything.
   A One Euro filter removes jitter at rest without adding lag when you move. A constant-velocity model lets clients extrapolate the pose to the moment their frame
   will actually be displayed, hiding the pipeline latency.
7. **Publish.** One fixed-size 128-byte binary packet per processed frame is pushed to every
   connected client; a client that asks gets the uncorrected data with it. Clients that fall behind miss packets; they never slow the tracker down.

---

## Architecture

```
┌───────────────────────────────── glassd ─────────────────────────────────┐
│                                                                          │
│  hot thread (one, optionally pinned / SCHED_FIFO)                        │
│  ┌────────────────────────────────────────────────────────────────────┐  │
│  │ poll ─► DQBUF ─► drain to newest ─► ROI warp (Y/UV→RGB, f32) ─►    │  │
│  │ QBUF ─► [detect?] ─► landmarks ─► PnP ─► eyes ─► 1€ ─► encode ─►   │  │
│  │ send(MSG_DONTWAIT) to each client                                  │  │
│  └────────────────────────────────────────────────────────────────────┘  │
│                                                                          │
│  accept thread: accept() new clients, hand fds to the hot thread         │
│                                                                          │
└──────────────────────────────┬───────────────────────────────────────────┘
                               │ $XDG_RUNTIME_DIR/glass/track.sock  (AF_UNIX, SOCK_SEQPACKET)
            ┌──────────────────┼─────────────────────┬────────────────────────┐
            ▼                  ▼                     ▼                        ▼
     examples/window      tools/glass-cat      clients/c (libglass)     future: N64 emulator,
     (wgpu scene)         (debug / stats)      for C/C++ hosts          injected 3D apps
```

**Why one hot thread?** At 60–120 fps a frame arrives every 8–16 ms; the whole per-frame
pipeline is expected to take a few milliseconds. Handing the frame between threads would add
wake-up latency (tens to hundreds of microseconds, worse under load) and buy nothing, since
there is never more than one frame worth processing. The camera buffer is re-queued as soon as
the ROI has been copied out, so the driver always has buffers to fill.

**Why drain to newest?** If processing ever hiccups, the V4L2 queue holds older frames.
Processing them in order would add a full frame of latency per queued buffer. Instead we
dequeue everything available and keep only the last.

**Why push, not poll?** The daemon knows exactly when a new pose exists. Clients that want
"latest pose at render time" read non-blockingly and keep the most recent packet; clients that
want every sample just block on `recv`.

**Zero allocation in the hot loop.** All tensors, crop buffers and packet buffers are allocated
once at start-up. Debug builds use a counting allocator to assert this.

---

## Latency budget

End-to-end latency is what makes the illusion work or fail: when the scene lags your head,
the "window" turns into a "screen showing a video of a window".

| Stage | Budget (target) | Notes |
|---|---|---|
| Exposure + sensor readout | ½ frame + readout | Physics; set by frame rate. 120 fps ≈ 4 ms, 60 fps ≈ 8 ms |
| Driver → DQBUF | < 0.5 ms | V4L2 buffer timestamp marks the start of the pipeline |
| ROI warp + normalise | < 0.3 ms | Small crop only, SIMD-friendly |
| Detector | ~0 ms (amortised) | Runs only on track loss |
| Landmark model | 1–3 ms (estimate) | **Measured on the M2 (ORT CPU EP, 4 threads): p50 2.81–2.84 ms in glassd** (every 5 s window of a 10 000-frame replay, Plan 05 T9). It was 8.8–9.0 ms before Plan 05: a clock floor (`--uclamp-min`) took it to 5.7, and rewriting PRelu at load to 2.8. MLAS or TensorRT on x86 |
| PnP + eyes + filter | < 0.2 ms | ~100 points, a few LM iterations |
| Encode + send | < 0.05 ms | 128-byte packet per client |
| **Capture → publish** | **< 8 ms p99 (M2), < 5 ms p99 (x86 + NVIDIA)** | Measured from the V4L2 timestamp to the socket send. **M2 today: p50 3.23 ms, p99 3.74 ms** over 10 000 frames (replay at 29.29 fps, glassd defaults, tuned `balanced` — Plan 05 T9); p50 9.1–9.4 ms before Plan 05 (Plan 04 T9) |
| Client render + present | 1 frame of the display | Use Mailbox/Immediate present plus prediction. glass-window on the M2 (2559x1599, Mailbox): CPU 0.09 ms/frame, steady 60 Hz present, p99 17.2 ms (measured 2026-12-17) |

Every packet carries `t_capture_ns` (the V4L2 timestamp, `CLOCK_MONOTONIC`) and
`t_publish_ns`, so any client can measure the tracker's latency and its own.
`glass-cat --stats` prints p50/p99 and the sample rate.

---

## Technology choices

| Concern | Choice | Why this, over the alternatives |
|---|---|---|
| Language | Rust | Predictable latency (no GC), zero-cost abstractions, good SIMD, one toolchain on x86_64 and arm64 |
| Capture | `v4l` crate (V4L2, MMAP streaming) | Direct control of mode, frame interval, exposure and buffer count. Higher-level crates (`nokhwa`, GStreamer) hide those knobs and add copies |
| Pixel formats | GREY / NV12 / YUYV preferred; MJPEG only as a last resort | Raw formats give free grayscale (the Y plane) and no decode cost. MJPEG would put a JPEG decode on the hot path |
| Inference | ONNX Runtime via `ort`, behind a `Backend` trait | Fastest practical runtime for tiny CNNs on both architectures; execution providers for XNNPACK (arm64), CUDA and TensorRT (NVIDIA), OpenVINO and ROCm later. A pure-Rust `tract` backend exists behind the `tract` feature (off): exact, but 1.6–2.4× slower than ORT on the M2 (Plan 05 T7) |
| Models | MediaPipe BlazeFace (short range) + Face Landmarker (478 pts with iris) | Apache-2.0, designed for real-time use on phones, iris included, and the canonical 3D face model that pairs with the landmarks is public |
| Pose solver | Own EPnP + Levenberg–Marquardt with `nalgebra` | Avoids an OpenCV dependency for one function; small enough to own and optimise |
| Filter | One Euro filter + constant-velocity prediction | The standard low-lag jitter filter for interactive tracking; two intuitive parameters |
| IPC | AF_UNIX `SOCK_SEQPACKET` (via `rustix`) | Connection-oriented (the server knows its clients), message boundaries preserved (one `recv` = one packet), reliable, local-only, trivial from C |
| Client rendering | `wgpu` + `winit` | Vulkan on Asahi (Honeykrisp) and on x86; low-latency present modes; little boilerplate |
| Math | `glam` (rendering, SIMD f32), `nalgebra` (SVD in the solver) | Each where it is strongest |
| Config / CLI / logs | `serde` + `toml`, `clap`, `tracing` | Boring and standard |

**Why the CPU by default for inference?** The models are tiny (around a million parameters,
inputs of 128–256 pixels). At that size, uploading the tensor, launching kernels and syncing
back to the host can cost more than the arithmetic. XNNPACK on NEON, or MLAS on AVX2/AVX-512,
is expected to win on latency. GPU execution providers are available behind cargo features and
will be benchmarked rather than assumed. See [GOALS.md](GOALS.md).

---

## Coordinate frames

All distances are **metres**, all angles are **radians**, all frames are **right-handed**.

**Camera frame** (raw, as solved):
- origin at the camera's optical centre
- +X to the right *as seen by the user* (image x negated: the camera delivers its own, unmirrored
  view, so the user's right is on image-left; `[camera] mirrored = true` for a camera that mirrors)
- +Y up
- +Z out of the camera, **toward the user**

**Screen frame** (what clients normally use):
- origin at the **centre of the visible display area**
- +X right, +Y up, along the screen surface
- +Z out of the screen, toward the viewer
- so a user sitting centred 60 cm away has `viewpoint ≈ (0, 0, 0.60)`

The daemon converts camera to screen frame using the camera's position and tilt relative to the
screen centre, set in `glass.toml`. Typical laptop: the camera sits on the top bezel, centred,
`half_screen_height + bezel` above the origin.

**Head orientation** is a unit quaternion `(x, y, z, w)` that rotates head-local axes into
the screen frame. Head-local axes: +X toward the user's right ear, +Y up through the top of the
head, +Z out of the **back** of the head, so the nose points along −Z (as an OpenGL camera looks
down −Z). Identity means "upright, looking straight at the screen".

---

## Wire protocol

**Transport:** AF_UNIX, `SOCK_SEQPACKET`, path `$XDG_RUNTIME_DIR/glass/track.sock` (override with
`GLASS_SOCKET`). Connect and read: the server pushes one message per processed camera frame. Each
`recv` returns exactly one whole message.

**A client chooses what it gets:**

| Mode | How | What arrives | For |
|---|---|---|---|
| **Corrected only** | connect; send nothing | the 128-byte packet | almost every client: `viewpoint` is the eye to render from, and improvements to glassd arrive by themselves |
| **Corrected + raw** | after connecting, send the *raw on* message (`request_raw`, `glass_want_raw`) | the same packet, followed by a 192-byte raw block | a client that wants to filter, correct or analyse for itself |

Both describe the same frame, in one message, so they are never out of step.

**Packet (version 2):** 128 bytes, little-endian, naturally aligned, no padding holes.

| Offset | Type | Field | Meaning |
|---:|---|---|---|
| 0 | `u8[4]` | `magic` | `"GLS1"` |
| 4 | `u16` | `version` | `2` |
| 6 | `u16` | `flags` | bit 0 `FACE` (head pose valid), bit 1 `EYES` (eye fields valid), bit 2 `PREDICTED` (extrapolated: no fresh measurement), bit 3 `SCREEN_CAL` (screen transform came from config, not defaults) |
| 8 | `u64` | `seq` | Increments per published packet; gaps mean this client missed packets |
| 16 | `u64` | `t_capture_ns` | V4L2 buffer timestamp, `CLOCK_MONOTONIC` |
| 24 | `u64` | `t_publish_ns` | `CLOCK_MONOTONIC` just before send |
| 32 | `f32[3]` | `head_pos` | Head centre, screen frame (m) |
| 44 | `f32[4]` | `head_quat` | Head orientation `x,y,z,w`, screen frame |
| 60 | `f32[3]` | `eye_l` | User's left eye centre, screen frame (m), corrected |
| 72 | `f32[3]` | `eye_r` | User's right eye centre, screen frame (m), corrected |
| 84 | `f32[3]` | `viewpoint` | Midpoint of the eyes, screen frame (m), smoothed and corrected — **render from this** |
| 96 | `f32[3]` | `viewpoint_vel` | d(viewpoint)/dt (m/s), for client-side prediction |
| 108 | `f32[2]` | `gaze_yaw_pitch` | Combined gaze direction relative to the head (rad); 0,0 = straight ahead; +yaw = looking toward the user's **left**, +pitch = looking **up** (right-handed about the head's +Y / +X) *(low accuracy; see GOALS)* |
| 116 | `f32` | `confidence` | 0..1 |
| 120 | `u32` | `cam_fps_milli` | Actual camera rate × 1000, for clients' info |
| 124 | `u32` | `reserved` | 0 |

**Raw block:** 192 bytes, directly after the packet, only for clients that asked.

| Offset | Type | Field | Meaning |
|---:|---|---|---|
| 0 | `u8[4]` | `magic` | `"GLR1"` |
| 4 | `u16` | `version` | `1` |
| 6 | `u16` | `len` | Bytes in this block (192). It may grow at the end: skip what you do not know |
| 8 | `u32` | `flags` | bit 0 `DETECTED`: the face detector ran on this frame |
| 12 | `f32` | `fit_rms_px` | How well the head pose fits the landmarks (px) |
| 16, 28, 40 | `f32[3]` | `raw_viewpoint`, `raw_eye_l`, `raw_eye_r` | Measured on this frame alone: no smoothing, no correction (m) |
| 52, 64 | `f32[3]`, `f32[4]` | `raw_head_pos`, `raw_head_quat` | The same for the head |
| 80, 92 | `f32[3]` | `smooth_viewpoint`, `smooth_viewpoint_vel` | Smoothed, no correction: what `viewpoint` was in version 1 |
| 104, 116 | `f32[3]` | `smooth_eye_l`, `smooth_eye_r` | The same for the eyes |
| 128, 132 | `f32`, `f32[3]` | `turn_gain`, `turn_pivot` | Settings in force (pivot in m, head axes) |
| 144, 148 | `f32` | `z_gain`, `z_ref` | Settings in force (`z_ref` in m) |
| 152–172 | `u32` × 6 | `t_deliver_ns`, `t_detect_ns`, `t_warp_ns`, `t_landmarks_ns`, `t_solve_ns`, `t_filter_ns` | Camera timestamp → frame received, then each stage; 0 = did not run |
| 176 | `u32[4]` | `reserved` | 0 |

The pose fields are valid when the packet has `FACE`; the settings always are. No setting changes
the `raw_*` and `smooth_*` fields, so a client with its own correction cannot be upset by another
client's. The head needs no second copy: the packet's `head_pos` / `head_quat` are smoothed and
never corrected.

**Control message** (client → glassd, optional): 16 bytes — `"GLC1"`, `u16` version `1`, `u16` op,
`f32` value, `u32` 0.

| Op | Effect | For |
|---:|---|---|
| 1 | raw block on (value ≠ 0) / off (0) | this connection |
| 2 | `turn_gain` = value, 0–1 | **every client** |
| 3 | `z_gain` = value, 0–2 | **every client** |
| 4 | `z_ref` = value in metres, 0.1–3 | **every client** |
| 5 | `z_ref` = the user's distance now | **every client** |

glassd clamps values to those ranges and ignores (and counts) anything malformed. It reads the
messages after publishing a frame, so they cost no latency. A setting lasts until glassd restarts;
`glass.toml` sets where it starts. The raw block reports what is in force.

The source of truth is [`crates/glass-proto/src/lib.rs`](crates/glass-proto/src/lib.rs) and its C
mirror [`include/glass.h`](include/glass.h); both assert the size and every offset above at compile
time.

**Compatibility rules.** `magic` changes only for an incompatible layout. `version` increments
when a field is added or changes meaning; clients accept any version ≥ 1. Version 2 (Plan 14) has
version 1's layout, with the corrections applied to the eye fields, so a version 1 client inherits
them without a rebuild. Clients must check `magic` and the packet length (receive into a buffer
larger than the message, so an over-long one is detected, not truncated) and must ignore unknown
flag bits.

**Back-pressure.** The daemon never waits for a client. A client whose socket buffer is full
misses packets (it sees a `seq` gap) while every other client is unaffected; a client that
disconnects is dropped. Measured on the dev box: a client that never reads absorbs 278 packets
(~2.3 s at 120 Hz) before it starts missing them.

**Prediction.** To render at display time `t_disp` (a `CLOCK_MONOTONIC` estimate):

```
dt = clamp((t_disp - t_capture_ns) * 1e-9, 0, 0.05)
eye = viewpoint + viewpoint_vel * dt
```

---

## Writing a client

### Rust (`crates/glass-client`)

```rust
use glass_client::{Subscriber, flags, now_monotonic_ns};

let mut sub = Subscriber::connect_default()?;
loop {
    // Non-blocking: drains whatever queued since the last call, returns the newest packet.
    if let Some(p) = sub.latest()? {
        if p.has(flags::FACE) {
            let eye = p.predict_viewpoint(now_monotonic_ns() + frame_time_ns);
            camera.set_eye(eye);
        }
    }
    render();
}
```

### C (`include/glass.h` + `clients/c/glass_client.c`)

```c
#include "glass.h"

glass_client *gc = glass_connect(NULL);     /* NULL = default socket path */
glass_pose p;
for (;;) {
    if (glass_latest(gc, &p) > 0 && (p.flags & GLASS_FLAG_FACE)) {
        /* p.viewpoint[0..2] in metres, screen frame */
    }
    render();
}
glass_close(gc);
```

### More than the corrected eye

Ask once per connection, then read both. Rust:

```rust
sub.request_raw(true)?;
if let Some((p, Some(raw))) = sub.latest_full()? {
    // p.viewpoint: corrected. raw.smooth_viewpoint: not corrected. raw.raw_viewpoint: not smoothed either.
}
```

C:

```c
glass_raw raw;
glass_want_raw(gc, 1);
if (glass_latest_full(gc, &p, &raw) == 2) { /* both p and raw are from the same frame */ }
```

`raw` is missing for the first frame or so after asking, and with a glassd from before version 2.

`glass_latest` returns 1 (new packet), 0 (nothing new) or `-errno`; `glass_recv` blocks;
`glass_fd` exposes the socket for a host's own `poll` loop. `clients/c/example.c` is a complete
program. The header also compiles as C++.

Integrating into an existing 3D program (an emulator, a game) usually means three things:

1. read `viewpoint` once per rendered frame;
2. replace the program's projection with an **off-axis frustum** built from the eye position and
   the physical screen rectangle ([below](#the-off-axis-projection));
3. translate the view by `-viewpoint` (scaled into the program's world units).

When an asymmetric frustum cannot be injected, a cheap fallback is to rotate or translate the
game camera proportionally to `viewpoint.xy`; it gives parallax but not the true window effect.

---

## The off-axis projection

The screen is a fixed rectangle in the world; the eye moves. The projection is therefore an
asymmetric frustum whose near-plane edges pass through the screen corners, as seen from the eye
(Kooima, *Generalized Perspective Projection*). In the screen frame, with the screen half-size
`(w/2, h/2)` and eye `e = (ex, ey, ez)`, `ez > 0`:

```
left   = (-w/2 - ex) * near / ez
right  = ( w/2 - ex) * near / ez
bottom = (-h/2 - ey) * near / ez
top    = ( h/2 - ey) * near / ez
P = frustum(left, right, bottom, top, near, far)
V = translate(-e)              // screen plane is the z = 0 plane of the world
```

Objects with `z < 0` appear *behind* the glass; objects with `z > 0` float in front of it. The
physical screen size must be right — a wrong size makes the world feel like it swims as you move.

---

## Configuration

`glass.toml` (looked up as `--config <path>`, then `./glass.toml`, then
`$XDG_CONFIG_HOME/glass/glass.toml`; example in `glass.example.toml`). **Implemented today:
`[screen] width_mm` / `height_mm`**, read by `glass-window`; **`[camera] hfov_deg` / `offset_mm` /
`tilt_deg`, `[filter]` and `[viewpoint]`**, parsed by `glass-track` (`config.rs`) and applied by
glassd's tracker. Everything else below is *(planned)*.

```toml
[camera]
device = "auto"          # or "/dev/video1"
max_width = 640          # smallest mode at or above 320x240 with the highest fps wins
prefer_fps = "max"
exposure = "locked"      # "auto" | "locked" | microseconds
hfov_deg = 70.0          # (implemented) used until a checkerboard calibration exists
offset_mm = [0.0, 96.7, 0.0]  # (implemented) optical centre rel. screen centre, screen frame;
                         # default (0, height_mm/2 + 6, 0); setting it marks packets SCREEN_CAL
tilt_deg = 0.0           # (implemented) about screen X; positive tips the optical axis down
mirrored = false         # (implemented) true only for a camera that mirrors its frames;
                         # glassd --mirrored overrides. apple-isp: false (checked live)
idle_close_s = 30        # (implemented) close the camera after this long without a client

[screen]
width_mm = 290.3         # visible area (implemented). Check: glass-window --debug-grid + a ruler
height_mm = 181.4        # (implemented)

[filter]                 # One Euro on viewpoint + head pose, metres/seconds (implemented)
min_cutoff = 0.5         # Hz at rest: lower = less jitter when still
beta = 50.0              # Hz per m/s: higher = less lag when moving
d_cutoff = 1.0           # Hz, low-pass of the speed estimate

[viewpoint]              # corrections every client inherits (implemented); gain 1 = none
turn_gain = 0.5          # share of the eye motion kept when the head turns or nods, 0-1
turn_pivot_mm = [0.0, 70.0, -118.0]  # neck pivot -> eyes: right, up, back
z_gain = 0.7             # scale of distance changes around z_ref_mm, 0-2
z_ref_mm = 600

[output]
socket = "auto"          # $XDG_RUNTIME_DIR/glass/track.sock
```

Without a `[screen]` section (or `--screen-mm W H`) `glass-window` warns **UNCALIBRATED** and uses
the M2 Air 13.6" spec size (290.3 x 181.4 mm, from 2560x1600 px at 224 ppi; ruler-checked on an M2 Air
with `--debug-grid`, 2026-12-17). The window effect is
only right at the true size — a wrong one makes the world swim against your head — so measure the
visible area and check it with `--debug-grid`: its 1 cm cells (yellow every 5 cm, red every 10 cm)
must match a ruler held to the screen.

---

## Platforms and acceleration

| | x86_64 | arm64 |
|---|---|---|
| OS | Linux | Linux (dev machine: Apple M2 under Asahi) |
| Capture | V4L2 (UVC webcams; tested: Logitech C615 on cosmo, YUYV/MJPG only, 30 fps max, tracked from YUYV 640x480; 2026-12-17) | V4L2 (`apple-isp` built-in camera: raw NV12, 30 fps nominal — **measured 29.29 fps in a lit room, 15 fps in a dark one**, unmirrored, no controls; 2026-12-17; or UVC) |
| Inference default | ONNX Runtime CPU (MLAS, AVX2/AVX-512) | ONNX Runtime CPU (MLAS, NEON) — XNNPACK has no prebuilt Linux ORT build |
| Inference optional | `--features cuda`, `--features tensorrt` (NVIDIA, first-class); `openvino`, `rocm` (later) | — |
| Client GPU | Vulkan (wgpu) | Vulkan (wgpu on Mesa Honeykrisp) |

Other latency knobs the daemon will expose:
- pin the hot thread to a performance core (`--cpu N`, implemented). On the M2, a reader left to
  the scheduler wakes on an efficiency core: DQBUF p99 ~0.5 ms vs 70–80 µs with `taskset -c 4-7`
  (Plan 02 T5), and tracked capture→publish doubles: p50 17.4 ms vs 9.3 ms pinned (Plan 04 T9).
  Superseded by `--pin-threads` (below), which glassd does by default; `--cpu` turns it off.
- one P-core per landmark-run thread (`--pin-threads true|false`, implemented, **default true**):
  the hot thread on the first P-core, each ORT intra-op worker on the next (ORT's
  `session.intra_op_thread_affinities`; the accept thread is left free). ORT runs every parallel op
  over the calling thread plus its workers, and threads that sleep between 30 fps frames get
  re-placed at each wake-up: when two land on one core, the landmark model runs ~2.2× slower
  (12.4 ms) for seconds at a time. Pinned: 0 of 90 slow 5 s windows on replay vs 5 of 90, p99
  6.6 ms vs 12.9 ms over 10 000 frames (Plan 05 T4, T12). With fewer P-cores than `--threads`
  it warns and does not pin.
- PRelu rewritten at model load (`--prelu-rewrite true|false`, implemented, **default true**):
  `glass_track::onnx_rewrite` turns each `PRelu(x, s)` into `Mul + Max` (slopes ≤ 1), `Mul + Min`
  (slopes ≥ 1) or `Relu + Min + Mul + Add`, on the protobuf bytes, and ORT loads the result from
  memory; the model file on disk is untouched. Exact (each element is still `x` or `s·x`): parity
  < 0.00005 px over every frame of both recorded clips. ORT 1.31's CPU PRelu was ~64 % of the
  landmark model; rewritten, the model runs in 2.8 ms instead of 5.7 (Plan 05 T5, T8). Models
  without PRelu (the detector) load from the file as before.
- a clock floor for the tracking threads (`--uclamp-min N`, implemented, **default 1024**, `0` =
  none): `sched_setattr` sets `uclamp.min` before the model sessions load, so ORT's pool threads
  inherit it. No root needed. Under schedutil, the P-cluster otherwise drops to ~1.7 GHz between
  30 fps frames, and the landmark model starts each frame at that clock: 9.2 ms instead of 5.7 ms
  (Plan 05 T1). 768 gives 7.0 ms; 512 gives nothing. The accept thread resets its own clamp to 0.
  The cost is power: the P-cluster stays near 3.2 GHz through most idle gaps.
- `SCHED_FIFO` when permitted (`--rt`)
- V4L2 buffer count (default 3: one with the driver filling, one in flight, one spare)
- exposure lock and, on UVC cameras, `exposure_dynamic_framerate=0` so the camera cannot lower
  its own frame rate

---

## Repository layout

```
glass/
  README.md  GOALS.md  Cargo.toml (workspace)  glass.example.toml
  crates/glass-proto     packet definition, constants, encode/decode; depends only on bytemuck
  crates/glass-capture   V4L2 mode probe/select, own MMAP ring with drain-to-newest, exposure control
  crates/glass-track     Backend trait + ort CPU backend; detector, landmarker, ROI warp, PnP, eyes, One Euro
  crates/glass-client    Rust subscriber library
  crates/glassd          the daemon (+ --fake synthetic head path for client development)
  tools/glass-probe      list cameras/modes/controls; measure delivered fps, jitter, gaps, latency
  tools/glass-cat        print packets; --stats for latency histograms
  tools/fetch_models.sh  download the tracking models into models/, verify sha256 (never committed)
  include/glass.h        C ABI for the packet + client helpers
  clients/c/             tiny C client library + example
  examples/window        glass-window: wgpu "window into a lit box room" demo client + world (debug) view / PiP
  context/               project knowledge base and plans
```

---

## Building and running

Works today:

```bash
cargo build --release
target/release/glassd --fake                  # synthetic head path at 120 Hz (--rate N), no camera
target/release/glass-cat                      # one line per packet
target/release/glass-cat --count 1200 --check --stats   # validate + rate/latency percentiles
target/release/glass-cat --raw                # with the uncorrected eye, the settings and the stage times
cc -std=c11 -Wall -Wextra -Werror -Iinclude clients/c/*.c -o target/glass_c_example
target/glass_c_example 60                     # the C client reading the same stream
glassd --version                              # shows the git SHA the binary was built from
```

`glassd` stops cleanly on Ctrl-C / SIGTERM and removes its socket; a socket left by a crashed
daemon is detected as stale and replaced.

**`glassd` works only while a client is connected** (Plan 15; measured on the M2 with its built-in camera):

| State | Camera | CPU | A client that connects gets its first packet after |
|---|---|---|---|
| A client is connected | on | ~89 % of a core | — |
| The last one left < 30 s ago | on, frames dropped untracked | 0.1 % | ~30 ms |
| No client for 30 s, or just started | **off** | 0.0 % | ~1.2 s, nearly all of it the driver starting the camera; the first 3 or so frames are too dark to track |

- The 30 s are `[camera] idle_close_s` / `--idle-close-s` (0 = close at once). A client needs to do nothing: it is
  connected and silent until the first packet. Any connection counts, also from a hidden or paused program, and
  also `glass-cat --set`, which needs a packet to confirm the change.
- While the camera is off, other programs can use it. If one still has it when a client connects, glassd warns once
  and retries every second. A camera that is missing at start, or that fails in any other way, still ends glassd.
- Settings sent by clients survive the camera closing. A replay pauses without clients; `--fake` always publishes.

Camera (no tracking yet — packets carry the frame's capture time, `flags` 0):

```bash
target/release/glass-probe --list             # video nodes, modes, the auto-selected mode
target/release/glass-probe /dev/video1 --frames 300 --snapshot captures/probe.pgm
                                              # delivered fps / jitter / gaps / latency; exit 1 if fps is >2% off
target/release/glassd                         # camera mode (--device auto|/dev/videoN, --mode WxH@fps[:NV12|YUYV], --cpu N)
```

The demo client:

```bash
target/release/glassd --fake &                # or the camera daemon; without either, the mouse drives the eye
target/release/glass-window                   # fullscreen; --windowed, --mouse, --no-predict
target/release/glass-window --debug-grid --screen-mm 290.3 181.4   # check the screen size with a ruler
target/release/glass-window --bench 20        # frame-time / present-interval stats, then exit
target/release/glass-window --view pip-swapped   # world view main, real view in the inset (keys 1/2/P/Tab)
```

glass-window runs on Wayland whenever a compositor answers, even from a shell that lacks
`WAYLAND_DISPLAY` (an old tmux pane: it finds the socket in `$XDG_RUNTIME_DIR` and says so). It falls
back to X11 (XWayland) only when no compositor answers, with a warning naming the reason; `--x11`
forces X11. The start-up log always names the backend.

| Key / input | Action |
|---|---|
| mouse | eye x/y over ±15 cm (mouse source) |
| wheel | eye distance 0.3–1.2 m (mouse source) |
| `M` | toggle mouse ↔ auto (tracker when `glassd` runs, reconnecting every 2 s) |
| `R` | recenter: the current eye position becomes straight ahead (here only), and its distance glassd's `z_gain` reference (for every client) |
| `C` | world view: webcam FOV cone on/off (off by default; `--webcam-cone` starts with it on) |
| `[` / `]` | glassd's [`z_gain`](#corrections) −/+ 0.1 (0–2), for every client; glassd logs the line to keep |
| `,` / `.` | glassd's [`turn_gain`](#corrections) −/+ 0.1 (0–1), for every client; glassd logs the line to keep |
| `F` | toggle borderless fullscreen |
| `H` | key help in the on-screen console (`--show-keys` starts with it open) |
| `S` | stats line on/off (`--no-stats` starts with it hidden) |
| `1` / `2` | real (window) view / world view fullscreen. World view = a fixed third-person look at a dummy user (head at the tracked pose; neck/torso untracked, grey) and a dummy laptop showing the live real view, with the projection frustum (yellow); the webcam's FOV cone (cyan) only with `C` / `--webcam-cone` |
| `P` | picture-in-picture on (real main, world inset top-right) / off |
| `Tab` | swap main ↔ inset while PiP is on |
| `Esc` | quit |

The title bar is the HUD: `fps | CPU frame ms | pose age | source | view`. `--view
real|world|pip|pip-swapped` picks the starting layout. `--msaa 1` and `--no-shadows`
are the cheaper rendering variants; `--eye X Y Z` fixes the eye (metres) and `--capture f.ppm`
reads a rendered frame back to a file.

**On-screen console** (Plan 10): a small panel in the lower-left corner. Each key echoes the state
it changed, e.g. `z gain 0.4`, `view: pip`, `webcam cone: on`. A repeated key updates
its line in place instead of adding new ones. Lines fade after 4 s (+1 s fade); `H` keeps the key
list open until pressed again. It draws over every layout (and into `--capture`), as one instanced
pass with the 8x8 `font8x8` bitmap font at an integer scale (3x on a 1600-px panel); with nothing
to show the pass is skipped. At start-up it shows `H: keys` for a few seconds.

**Stats line** (Plan 10 T4): one always-on line in the upper-left corner, refreshed every 250 ms
with means over that window, e.g.
`60fps 16.7/16.8ms acq 0.0 draw 0.21 | cam 24.0fps cap>pub 46.4 pub>rd 5.0 rd 1us age 63.8ms | glass real`:

| Field | Meaning |
|---|---|
| `60fps 16.7/16.8ms` | glass-window frame rate; present-to-present interval mean/max |
| `acq` / `draw` | ms waiting for the surface image (vsync back-pressure) / acquire → present returned |
| `cam` | glassd's camera rate (from the packet) |
| `cap>pub` | glassd's whole pipeline per packet: capture timestamp → publish (driver delay included) |
| `pub>rd` | how long a packet waited in the socket before glass-window read it (~half a frame) |
| `rd` | µs glass-window spent draining + decoding the socket per frame |
| `age` | render time − capture time of the pose drawn (end to end, before display) |

Without glassd only the window part and the eye source show; connected but silent shows
`glassd: no packets`. It stays left of a PiP inset and drops to a smaller integer scale to fit. glassd's per-stage
times are in its log and in the raw block (`glass-cat --raw`).

### Corrections

glassd applies these to the eye before publishing it, so **every client inherits them**; the raw
block has the eye without them. Set them in three ways: `[viewpoint]` in `glass.toml`, options of
`glassd` (`--turn-gain G`, `--z-gain G`, `--z-ref-mm MM`), or live from any client, for all clients
at once: `glass-window`'s keys, or

```bash
target/release/glass-cat --set turn-gain=0.5   # also z-gain=…, z-ref-mm=600, z-ref-mm=here
```

glassd logs the `glass.toml` line that keeps a live change. A `glass-window` built before Plan 14
corrects a second time on its own: rebuild it together with glassd.

**`z_gain`**: the eye distance becomes `z_ref + G·(z − z_ref)`. G = 1
is the true Kooima window. Leaning in then shrinks distant scenery on the panel
(on-screen size ∝ z / (z + depth)), as a real window does, but without stereo the eye reads it as
the picture zooming out. G < 1 damps that; the default is 0.7, picked live. The cost: the screen plane is no longer exactly pinned,
so it slides slightly as you lean. x/y and side-to-side parallax are unchanged. The title bar
shows `z gain G @ z_ref` whenever G ≠ 1. In the world view, the yellow frustum starts at the
damped render eye, so it leaves the dummy's eyes when you lean.

**`turn_gain`** (Plans 13 and 14): the eyes sit ~12 cm in front of the neck's pivot, so turning the head 25–30° carries them ~5 cm
sideways, and the true window (G = 1) slides the scene for it. The default is 0.5, picked live: half of
that slide remains (~2.5 cm of eye travel). The measured eye becomes
`eye − (1 − G)·(q·o − o)`, with q = the measured head orientation and o = the pivot → eyes offset
(`turn_pivot_mm`), and is then smoothed, so `viewpoint_vel` is right too. G = 0 leaves only real
head movement. The cost: the perspective is slightly off while the head is turned. To measure o for
another person, record `--prompts turns`, then run the `pose_log` example and `tools/turn_fit.py`.

**World view** (Plan 07) — what the tracker believes, seen from a fixed camera behind your left
shoulder (so your right is still on the right). **Tracked:** the head's position and orientation
(drawn anchored on the raw block's uncorrected eyes + `head_quat`), the eyeballs, and the yellow **projection
frustum** from the render eye through the screen corners into the virtual room (dimmer where the
lid hides it). **From config:** the dummy laptop's screen is the configured `[screen]` size and shows
the live real view; the webcam dot and its cyan **FOV cone** (hidden unless `C` / `--webcam-cone`) use `[camera] offset_mm / tilt_deg /
hfov_deg` exactly as glassd assumes them (4:3 capture aspect). **Cosmetic only:** the grey neck +
torso, the 20° lid recline, the base, desk and bezels. With no fresh face the dummy freezes (`no
face` / `stale`); with the mouse or `--eye` it sits at the render eye, facing the screen. The PiP
inset is a scaled copy of the full view, rendered at the inset's own size; the real-only layout
renders straight to the surface as before. Cost on the M2 (fullscreen, MSAA 4, AC; Plan 07 T8): CPU
frame p50 ≈ 0.09 ms real (unchanged), ≈ 0.13 ms world, ≈ 0.14–0.16 ms pip; 60 Hz held in every layout
(present p99 ≤ 17.5 ms).

Live tracking (Plan 04):

```bash
tools/fetch_models.sh                         # once: detector, 478-point landmarks, canonical face → models/
target/release/glassd                         # camera + tracking; pins itself to the P-cores (M2: cpu4-7)
target/release/glassd --pin-threads false     # leave thread placement to the kernel (default true)
target/release/glassd --prelu-rewrite false   # load the landmark model file as it is (default: rewrite PRelu, exact, ~2x faster)
target/release/glassd --threads 2             # intra-op threads per model (default 4)
target/release/glassd --uclamp-min 0          # no clock floor (default 1024: full clock at 30 fps)
target/release/glassd --models /path/to/dir   # models elsewhere (default ./models)
target/release/glassd --mirrored true         # only for a camera that mirrors its frames (default false)
target/release/glassd --exposure locked       # UVC cameras whose auto exposure drops the frame rate in dim light (C615: 24 → 30 fps)
target/release/glassd --no-track              # camera without tracking: capture-timestamped packets only
target/release/glass-cat                      # FE-- = face + eyes; ---- = no face
cargo run --release -p glass-track --example lm_timing -- <frame.nv12> --gap-ms 25   # landmark timing at a 30 fps duty cycle
```

Recorded clips (Plan 08): track a recording instead of a live face, so latency and tracking checks
need nobody at the camera.

```bash
target/release/glass-probe --record captures/rec_<date>_still_90s.glassrec --frames 2700 --prompts still
target/release/glass-probe --record captures/rec_<date>_moves_60s.glassrec --frames 1800 --prompts moves  # + .cues
target/release/glass-probe --record captures/rec_<date>_turns.glassrec --prompts turns   # + .cues; run it in a terminal, see below
target/release/glassd --replay captures/rec_<date>_still_90s.glassrec --replay-fps 30   # or 60, 120
target/release/glassd --replay <clip> --replay-frames 300                              # first 300 frames only
```

`--prompts turns` (Plan 13: head turns, nods, glances) is paced by the person, because they look away
from the screen: each action is read aloud, waits for **Enter**, and ends with a beep (`aplay`). The
voice is Piper, rendered once into `models/voice/` (`tools/make_voice.py` has the commands); without
those files it falls back to the robotic `espeak-ng`. Only the actions are recorded, not the waiting, so the clip jumps in time between takes.
In `.cues`, `move` starts a take, then the action's name (the hold), then `return`.

`.glassrec` = a 64-byte header (`GLASSREC`, v1, NV12, width, height, fps, frame count) + packed NV12
frames (`crates/glass-capture/src/rec.rs`). glassd loads the whole clip into RAM, then plays it
forward and back (no pose jump at the seam) on absolute-deadline ticks, through the same per-frame
path as the camera. `t_capture_ns` is each frame's due time, so `glass-cat --stats` measures due →
publish, and the `dqbuf` stage in the log is the wake-up lag. On an overrun it skips to the newest
due frame (`drained`), like the camera. Replay leaves out sensor readout, the ISP, driver delivery
and the camera's timing jitter. Clips are of a real face: they stay in the gitignored `captures/`.
Measured against live (Plan 08 T5): replay capture→publish p50 6.11–6.20 ms vs 6.05 ms live.

Axis-sign check without a person (gate step 6): replay the moves clip for one full ping-pong cycle
and compare each cue segment with the centre segments around it:

```bash
GLASS_SOCKET=/tmp/p.sock target/release/glassd --replay captures/rec_<date>_moves_60s.glassrec --replay-fps 120 &
GLASS_SOCKET=/tmp/p.sock target/release/glass-cat --count 3700 > out.txt; kill %1
python3 -I tools/replay_signs.py out.txt captures/rec_<date>_moves_60s.glassrec.cues 1800   # → signs: ok
```

The first build of `glass-track` downloads a prebuilt ONNX Runtime (CPU, statically linked) into
`~/.cache/ort.pyke.io`, so it needs network once.

*(planned)*:

```bash
cargo build --release -p glassd --features tensorrt   # x86 + NVIDIA
```

---

## Roadmap

1. Workspace, protocol, `glassd --fake`, `glass-cat`, Rust and C clients
2. V4L2 capture and `glass-probe`
3. Tracking pipeline: detector, landmarks with iris, PnP, filter, latency instrumentation
4. `examples/window`: the box-room demo; its third-person world view + PiP for checking the tracker (Plan 07)
5. Calibration: screen geometry, camera FOV / checkerboard intrinsics, IPD depth sanity check
6. Later:
   - shared-memory seqlock transport (zero syscalls per read, easiest to inject into other processes)
   - N64 emulator integration (mupen64plus plugin or a fork's video path)
   - injection into existing 3D programs (LD_PRELOAD on GL/Vulkan, or an OpenXR API layer)
   - stereo / per-eye output for 3D displays
   - multi-camera fusion

---

## References

- R. Kooima, *Generalized Perspective Projection*, 2008 — the off-axis frustum
- J. C. Lee, *Head Tracking for Desktop VR Displays using the Wii Remote*, 2007
- G. Casiez, N. Roussel, D. Vogel, *1€ Filter: A Simple Speed-based Low-pass Filter for Noisy
  Input in Interactive Systems*, CHI 2012
- V. Lepetit, F. Moreno-Noguer, P. Fua, *EPnP: An Accurate O(n) Solution to the PnP Problem*, IJCV 2009
- V. Bazarevsky et al., *BlazeFace: Sub-millisecond Neural Face Detection on Mobile GPUs*, 2019
- Y. Kartynnik et al., *Real-time Facial Surface Geometry from Monocular Video on Mobile GPUs*, 2019
- A. Ablavatski et al., *Real-time Pupil Tracking from Monocular Video for Digital Puppetry*, 2020
- Linux V4L2 API: *Video for Linux API*, kernel documentation (`VIDIOC_DQBUF`, `VIDIOC_S_PARM`,
  `VIDIOC_ENUM_FRAMEINTERVALS`)
