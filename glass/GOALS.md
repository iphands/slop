# glass — goals

What "done" means for glass, and what is deliberately out of scope. Each target is measurable.
A target counts as met only when it has been measured with the method given and the result is
recorded in a plan tracker. Until then it is a target, not a claim.

## North star

With an ordinary webcam, a person moving their head in front of the screen sees a 3D scene
through it as if through a window. The motion-to-photon lag is low enough that the scene seems
fixed in space rather than following them.

## Primary goals

### G1 — Capture as fast as the hardware allows
- Enumerate every mode and frame interval through V4L2, then pick the highest frame rate at the
  smallest usable resolution (at least 320x240).
- Prefer raw formats (GREY, NV12, YUYV) over MJPEG, so the hot path never decodes.
- Lock exposure where the driver allows it, so the frame rate does not drop in low light.
- **Measure:** `glass-probe` reports the delivered fps and the inter-frame jitter.
- **Target:** delivered fps is within 2% of the selected mode's nominal rate.
- **Measured 2026-12-17 (Plan 02 T5), built-in `apple-isp` camera: fails.** 29.29–29.31 fps in a
  lit room (−2.4 %, steady 34.14 ms frames), 15 fps in a dark one; the driver exposes no exposure
  control, so the only lever is light. Not yet measured on a UVC webcam.

### G2 — Low-latency face, head and eye tracking
- Face detection runs only on loss of track; otherwise the ROI is taken from the previous frame.
- 478 landmarks, including the iris.
- **Measure:** `t_publish_ns - t_capture_ns`, collected by `glass-cat --stats` over 10 000
  frames, with a face in view.
- **Targets:**

| Platform | p50 | p99 |
|---|---|---|
| Apple M2 (Asahi), CPU + XNNPACK | < 5 ms | < 8 ms |
| x86_64 + NVIDIA | < 3 ms | < 5 ms |

- **Throughput:** the tracker processes every frame at the camera's full rate whenever the camera
  delivers 60 fps or more. Count dropped frames from V4L2 sequence numbers.
- **Measured 2026-12-17 (Plan 04 T9), M2, ORT CPU EP, tuned `balanced`: fails.** Pinned to the
  P-cores, 4 threads: p50 9.1–9.4 ms, p99 9.6–9.9 ms (3 × 1000 frames; unpinned 17.4 ms). The
  landmark model is ~9 ms of it because schedutil clocks the cores down between 30 fps frames
  (5.6 ms at full clock, so ~6 ms p50 at best). Every frame processed (29.3 fps camera, 0 gaps).
- **Measured 2026-12-17 (Plan 05 T9), M2, ORT CPU EP (MLAS; no XNNPACK needed), tuned `balanced`,
  glassd defaults: met.** Replay of the recorded still clip at 29.29 fps, 10 000 frames:
  **p50 3.23 ms, p99 3.74 ms** (4 frames above 8 ms, max 17.1 ms); 3 × 1000: p50 3.18–3.19,
  p99 3.69–3.71 ms. 0 seq gaps, 0 drained. At 60 fps p99 3.31–3.37 ms; at 120 fps p99 4.08–4.15 ms
  with 1 drained frame in 3000. Three changes got it here: a clock floor (`uclamp.min` 1024, T1/T2),
  one P-core per landmark thread (T12; removes a 2.2× slow mode) and PRelu rewritten at model
  load (T8/T9; the landmark model drops from 5.7 to 2.8 ms, exactly). Replay leaves out sensor
  readout, the ISP and driver delivery; Plan 08 T5 measured replay within +0.06 to +0.15 ms of
  live at p50 (same build), so the live p50 should be about 3.3–3.4 ms. Not re-measured live: the
  tests run without a person at the camera.

### G3 — 6DoF head pose and 3D eye positions
- Head rotation and translation, and the left eye, right eye and viewpoint (eye midpoint) in
  metres, in the screen frame.
- **Jitter target:** viewpoint RMS jitter under 1 mm after filtering, with the head still at
  60 cm (measured over 10 s).
  **Measured 2026-12-17 (Plan 04 T9): inconclusive.** Frame-to-frame noise is 0.02–0.13 mm, but a
  person "holding still" sways: 7 of 27 ten-second windows were under 1 mm on all axes (depth worst,
  0.3–3.7 mm). Separating tracker drift from body sway needs a static target.
- **Accuracy target:** viewpoint depth within ±5% at 40, 60 and 90 cm, checked with a tape measure.
  Lateral error under 1 cm at 60 cm.
- **Range target:** tracking holds through ±35° yaw, ±25° pitch and 35–120 cm distance.

### G4 — Stable local streaming protocol
- AF_UNIX `SOCK_SEQPACKET` delivers one fixed 128-byte packet per frame to any number of clients.
- **Two forms of data, the client's choice.** By default only the corrected data: the simplest
  correct facts. On request the same packet plus a raw block (unfiltered and uncorrected positions,
  settings, timings), for a client that wants to handle more itself.
- A slow or stalled client never delays the tracker or the other clients. **Test:** a client
  that never reads must leave the latency of the others unchanged.
- The C header and the Rust crate describe the same layout, enforced by static asserts in both.
- The layout is versioned. A field changes meaning only with a version bump. (v2, Plan 14: the eye
  fields are the corrected eye; same 128 bytes, so v1 readers keep working.)

### G5 — Example client: the window
- A wgpu + winit scene, a box room with targets at several depths, rendered with a Kooima
  off-axis projection from `viewpoint`.
- Uses the lowest-latency present mode available, plus client-side prediction to display time.
- **Acceptance:** a person moving their head sees correct "around the corner" parallax. Objects
  behind the screen plane appear fixed in space. Confirmed by looking at it, not by reading code.

### G6 — Easy to adopt in other programs
- The Rust and C client libraries need about five lines to get the latest pose.
- **Tracking improvements land in `glassd`**, so every client inherits them without a change.
- The README documents how to inject an off-axis frustum into an existing renderer, and the
  cheap fallback when that is not possible.
- `glassd --fake` produces a synthetic head path, so clients can be developed without a camera.

### G7 — Quiet when unused
- With no client connected, `glassd` tracks nothing, and after a grace period the camera is closed (its light
  off, free for other programs). It can then be left running all day.
- **Measure:** `/proc/<pid>/stat` over ≥ 3 × 8 s and `/proc/<pid>/fd`, with no client, on the real camera.
- **Targets:** < 0.5 % of a core asleep, < 3 % in the grace period; a client's first packet within 2 s.
- **Measured 2026-12-18 (Plan 15 T3), M2: met.** Asleep 0.00 %, grace 0.12 % (it was ~99 % before); first packet
  1192–1232 ms from asleep and 27–33 ms in the grace period (5 + 5 connects).

## Engineering goals

- **Rust everywhere** except the small C client and header for C/C++ hosts.
- **Hyper-optimised hot loop:** a single thread, zero allocations after start-up (asserted in
  debug with a counting allocator), SIMD-friendly preprocessing, and optional core pinning and
  `SCHED_FIFO`.
- **Acceleration where it pays:**
  - XNNPACK (NEON) on arm64.
  - MLAS (AVX2/AVX-512) on x86_64.
  - CUDA and TensorRT behind cargo features for NVIDIA.
  - GPU execution providers are adopted only where a benchmark shows they beat the CPU for these
    tiny models. Benchmark results are recorded, not assumed.
- **Platforms:** Linux on x86_64 and arm64. Both architectures build, and both pass clippy and
  the tests.
- **Every latency number is traceable** to a V4L2 timestamp and a `CLOCK_MONOTONIC` publish time.
- **No OpenCV.** Pose solving, warping and filtering are small enough to own.

## Non-goals (for now)

- Windows and macOS.
- Accurate gaze tracking, meaning "which pixel are you looking at". Gaze angles are published as
  a low-accuracy extra, but head-coupled perspective needs only eye *position*.
- Facial expression, blendshapes or avatar animation.
- Multiple faces. The daemon tracks the primary face (the largest or nearest one).
- Network streaming. The socket is local only.
- Depth cameras or IR trackers. One ordinary RGB webcam is the point.
- Committing model weights to the repository.

## Stretch goals

- A shared-memory seqlock transport, for zero-syscall reads from injected code.
- An N64 emulator integration with camera movement driven by head pose.
- Hooks for existing 3D programs: LD_PRELOAD on GL/Vulkan, or an OpenXR API layer.
- Per-eye stereo output for 3D displays.
- A checkerboard calibration tool for camera intrinsics and an automatic screen-geometry helper.
- Higher frame rates through sensor binning or cropping modes where the camera exposes them.
