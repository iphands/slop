# Distilled — confirmed facts for glass

Compact, confirmed learnings: formats, protocols, tool/library behavior, measured limits. Read
before new work; add an entry whenever something is confirmed — **above the `## Open Questions`
section**, which always stays last. Keep it dense.

**Provenance discipline:** every entry carries a tag — `[SOURCE]` (upstream code, cite
`path:line`), `[DOC]` (documentation), `[REPO]` (this repo's own code/config), `[LIVE YYYY-MM-DD]`
(observed on a running system). **Do not upgrade a tag without doing the work.**

<!-- Entry shape:

## <Topic — the rule in one line> [TAG][TAG]

- The fact, stated so it can be checked.
- The evidence: command + verbatim output, or `path:line`.
- What it means for this project.
-->

## AF_UNIX SEQPACKET fan-out: a stalled reader absorbs 278 v1 packets, then the sender gets EAGAIN [LIVE 2026-12-16][REPO]

- With default socket buffers on the dev box (M2 Air, Asahi kernel), a client that never reads takes
  **278** 128-byte packets before `send(MSG_DONTWAIT)` returns `EAGAIN` — identical in 3/3 runs of
  `cargo test -p glassd --test ipc stalled -- --nocapture`. At 120 Hz that is ~2.3 s of buffering.
  (Likely set by per-skb truesize against the default `wmem`, not by 278×128 bytes — an inference,
  not measured.)
- A send to a peer that closed fails immediately (`EPIPE`); `MSG_NOSIGNAL` keeps it from raising
  SIGPIPE. Test: `disconnected_client_is_removed_without_sigpipe`.
- Single `Server::publish` with one stalled + one live client: max 34–233 µs (debug build, 3 runs)
  — never blocks. The live client got 20 000/20 000.
- Meaning: a stuck client costs nothing but its own freshness; but a client that stops reading for
  >2 s and then resumes reads **stale** packets first — `Subscriber::latest()` drains to the newest
  for exactly this reason.

## Local socket latency baseline: publish→recv p50 ~25–30 µs, p99 0.25–0.5 ms [LIVE 2026-12-16]

- Release `glassd --fake` (120 Hz) → `glass-cat --count 1200 --stats`, 3 runs:
  p50 23.8 / 30.5 / 30.1 µs, p99 247.9 / 490.4 / 444.7 µs, max 3.6–4.5 ms
  (Plan 01 tracker Evidence; `captures/glasscat_2026-12-16_fake120_*.txt`, gitignored).
- The tail is the *client's* wake-up under desktop load (unpinned, non-RT); it is not on the
  tracker's hot path because sends never block. Compare against this before blaming the socket.

## Cargo build scripts run with cwd = the package directory [LIVE 2026-12-16][REPO]

- `crates/glassd/build.rs` running `git status -- ..` saw only `crates/`, not `glass/`; the SHA
  banner missed `-dirty` for edits elsewhere. Name paths from `env!("CARGO_MANIFEST_DIR")`.
- [LIVE 2026-12-17] After a commit (`refs/heads/main` mtime moved; `build.rs` watches it), a
  `cargo build` still printed the pre-commit banner `a018160-dirty` instead of `815c7fb`; cause
  not found. `touch crates/glassd/build.rs` forces the rerun. Check `glassd --version` = HEAD
  before every measurement (Rule A.3).

---

## glass-window on the M2: Vulkan/Honeykrisp, Mailbox available, frame latency 1 [LIVE 2026-12-17]

- wgpu picks **Apple M2 (G14G B0), Vulkan, driver Honeykrisp, Mesa 26.2.8**, `IntegratedGpu`
  (not llvmpipe) with `Backends::VULKAN` + `HighPerformance`. Surface present modes
  **[Mailbox, Fifo, Immediate]** → Mailbox; format `Bgra8UnormSrgb`; `desired_maximum_frame_latency = 1`
  accepted. Source: `glass-window` start-up log (`captures/window_2026-12-17_t1.log`).
- The sRGB path is exact: clearing to linear (0.05, 0.09, 0.16) reads back as sRGB (63, 85, 111),
  1 unique colour over 2559x1599 (`--capture`, Plan 03 T1).
- Visible panel size [LIVE 2026-12-17]: the spec 290.3 x 181.4 mm (2560x1600 at 224 ppi) is right —
  `--debug-grid` 10 cm lines measure 10 cm against a ruler (user check, Plan 03 T6).
- Frame time, fullscreen 2559x1599, Mailbox, `glassd --fake` input [LIVE 2026-12-17] (Plan 03 T7, 3 runs ×
  3 variants, `captures/window_2026-12-17_*`): present interval p50 16.666 ms, p99 17.0–17.2 ms (60 Hz
  panel, no missed frames in any variant); CPU frame (acquire → present returned) p50 0.088 ms default,
  0.074 ms with `--no-shadows` or `--msaa 1`, p99 ≤ 0.16 ms. GPU time is hidden by vsync (unmeasured).

## A locked Wayland session renders one frame and screenshots show the lock colour [LIVE 2026-12-17]

- Under `swaylock -c 220033` (spawned by `swayidle` after 300 s idle) `grim` returns (34, 0, 51)
  everywhere, i.e. the lock surface, whatever the app draws; winit delivers no further
  `RedrawRequested` (no frame callbacks), so the app renders exactly one frame.
- Meaning: on-display checks (gate step 7 "look at it") and frame-time benches need an unlocked,
  visible session. `glass-window --capture f.ppm --capture-at 0` (copy of the presented swapchain
  image) is the way to look at render output while locked — it verifies pixels, not presentation.
- Details: `context/wgpu.md` § winit 0.30 on Wayland.

## NV12 rotated-ROI warp on the M2: 281 µs for 256² with fixed point + nearest chroma [LIVE 2026-12-17][REPO]

- `glass-track::warp::warp_nv12`, 640x480 NV12 → 256x256 planar RGB f32, 3 runs: p50 281.5–281.8 µs
  on a P-core (`captures/warp_2026-12-17_fixedpoint.txt`). The float version with bilinear luma
  *and* chroma took 927 µs; bilinear chroma alone doubled the cost (Plan 04 tracker Notes).
- The same single-threaded loop on an E-core (cpus 0–3, capacity 571 vs 1024) takes ~2.0 ms — 7×.
  Unpinned runs landed on P-cores here, but the hot thread's placement matters.
- apple-isp luma spans 17–237 in lit frames (limited range) → BT.601 limited conversion.


## FaceMeshV2 on ORT CPU (M2): real input costs ~1.7× a constant input — benchmark with real crops [LIVE 2026-12-17][REPO]

- `examples/lm_timing`, 4 intra-op threads, 300 runs × 3: constant 0/0.5 → 3.2–3.4 ms p50; real face
  crop 5.6–5.8; wall crop 4.7–4.8; noise 5.9–6.0. One thread: 7.1 vs 11.0 ms.
- Ruled out: subnormals (FTZ on ORT's pool + FPCR.FZ on the caller, verified), warp gaps, the
  detector's idle pool. Suspected: a branchy PReLU kernel (69 PReLU ops).
- Landmark indices (Face Landmarker v2 via PINTO 410): iris 468–472 = the **image-left** eye — the
  person's right in an unmirrored image such as apple-isp's (checked live 2026-12-17) —
  473–477 the image-right one; 33/263 = outer eye corners, image
  left/right (Plan 04 T5 overlays, `captures/p4_lm/`).

## BlazeFace 256 detector (Qualcomm export): logit scores, offsets in 256-px units, input 0..1 [LIVE 2026-12-17][REPO]

- 896 anchors, fixed size (16²×2 + 8²×6); scores are **logits → sigmoid**; box and 6 keypoints are
  offsets in 256-px model units from the anchor centres (`crates/glass-track/src/detect.rs`).
- Input range **0..1** (wider face/no-face margin than −1..1; matches the Qualcomm metadata).
  Model I/O names and shapes: `context/ort.md`. Runs only on track loss in glassd.

## MediaPipe canonical face + stable basis; EPnP+LM head pose costs ~15 µs cold, ~4 µs warm [LIVE 2026-12-17][REPO]

- `canonical_face_model.obj`: 468 `v` lines in **cm**; axes +x = person's **left** (vertex 33, outer
  corner of the person's right eye, at x −4.45), +y up (chin 152 at y −9.4), +z out of the face (nose
  tip 1 at z +7.48). Facing an OpenCV camera (x right, y down, z forward) = 180° about x.
- Stable fit set = `procrustes_landmark_basis` in
  `mediapipe/modules/face_geometry/data/geometry_pipeline_metadata_landmarks.pbtxt`: 33 ids (eyes,
  nose, cheekbones, forehead; no lips/jaw), 15 symmetric pairs + 3 midline, weights 0.005–0.12.
  Copied into `glass-track/src/canonical.rs`.
- `glass-track/src/pose.rs`: weighted EPnP (PCA control points, 12x12 null vector, scale from control
  distances, Kabsch) → LM on (ω, t), left-multiplied rotation update, Cholesky on 6x6. Release on M2:
  cold 14–20 µs, warm 3.8–5.1 µs (4 iters). Real dumps fit to 0.7–3.7 px RMS (near frames worst).
- nalgebra pitfall: `Rotation3::euler_angles()` returns rotations about **(x, y, z)** — in a camera
  frame that is (pitch, yaw, roll), not (roll, pitch, yaw) as the names suggest.

## One Euro in metres: beta must be ~10³× the pixel-unit values; take the derivative from the raw sample [REPO 2026-12-17]

- With positions in m and speeds ~0.1–1 m/s, `beta = 0.02` barely moves the cutoff: a 5 cm step at
  60 Hz lags ≥ 2 frames. glass defaults: `min_cutoff 0.5 Hz, beta 50 /(m/s), d_cutoff 1 Hz` → step
  half-way in 1 frame, 2 mm RMS white jitter → 0.6 mm (`glass-track/src/filter.rs` tests). For
  comparison, MediaPipe's face landmark smoother: `min_cutoff 0.05, beta 80, derivate_cutoff 1.0`
  (`tasks/cc/vision/face_landmarker/face_landmarks_detector_graph.cc`, fetched 2026-12-17) — on its
  landmark coordinates, not metres (its value scaling was not checked).
- The paper's reference code differentiates against the *filtered* previous value; on a ramp that
  biases the derivative by lag·rate. Differentiate against the *raw* previous sample and the filtered
  derivative is an unbiased velocity (ramp within 2 %) — usable as `viewpoint_vel`.
- Vector form: low-pass each axis but drive the cutoff from the speed norm → one alpha for all
  axes, which a quaternion slerp can share.
- Mirrored feed: solve on the image as delivered, then (R, t) → (M·R·M_c, M·t) with M = diag(−1,1,1)
  in camera and M_c = diag(−1,1,1) in face axes (an involution; valid because the face is symmetric),
  swap the eyes, negate gaze yaw. Keep the as-seen pose for the warm start. (`[camera] mirrored`;
  off by default — apple-isp is unmirrored.)
- Frames: OpenCV camera → "user's right = +X, up = +Y, toward user = +Z" for an **unmirrored**
  camera is `(−x, −y, z)` (180° about z). Head-local right-handed with nose forward must be
  +X right ear, +Y up, **+Z out of the back** (OpenGL camera); canonical face → head-local = 180° about y.

## v4l 0.14 `mmap::Stream` cannot drain to the newest frame — glass-capture owns its MMAP ring [SOURCE][REPO]

- `Stream::next()` re-queues the previous buffer, then blocks on one `DQBUF`
  (`v4l-0.14.0/src/io/mmap/stream.rs:190–202`): no non-blocking poll, no "skip to newest".
- Its buffer arena cannot be reused from outside: `pub(crate) mod arena` (`src/io/mmap/mod.rs:1`).
- So `glass-capture/src/ring.rs` does REQBUFS/mmap/QBUF/DQBUF itself (via `v4l::v4l_sys` +
  `v4l::v4l2::vidioc`) and drains with non-blocking DQBUF until EAGAIN, keeping the newest.

## apple-isp (M2 FaceTime camera on Asahi): 29.29 fps lit, 15 dark, unmirrored, no controls [LIVE 2026-12-17]

- Modes: NV12 only, 1/30 only at every size; `G_PARM` returns the interval as 256/7680 (normalise
  before comparing). Buffer timestamps: MONOTONIC, EOF. No V4L2 controls at all (ENOTTY).
- Delivered rate depends on light: dark room (luma ~16) 15 fps after ~11 frames; lit room (luma ~99)
  29.29–29.31 fps, 34.14 ms frames, std ~0.13 ms, 0 gaps (Plan 02 T5, 7 runs) — G1 (±2 %) fails.
- DQBUF − buffer timestamp: p50 66–98 µs; p99 0.45–0.61 ms floating vs 70–80 µs on P-cores.
- Frames are **not mirrored** (Plan 04 T2 stills; confirmed by the user's live A/B, 2026-12-17 — an
  interim 'mirrored' conclusion that day was wrong and is withdrawn).

## Logitech C615 (UVC, cosmo): YUYV/MJPG only, 30 fps max; capture→DQBUF ≈ one frame period [LIVE 2026-12-17]

- Modes (`v4l2-ctl --list-formats-ext`): **YUYV** 160x120 … 640x480 / 640x360 / 432x240 at 30 fps,
  864x480+ ≤ 24 fps; **MJPG** 160x120 … 1920x1080, all ≤ 30 fps. **No NV12, no mode above 30 fps.**
  glassd converts YUYV → NV12 (Plan 11).
- Controls: `auto_exposure` (default 3 = aperture priority), `exposure_time_absolute` (100 µs
  units, 3–2047), `exposure_dynamic_framerate` (default 0, but read **1** on first look — state left
  by some earlier program; UVC controls persist across opens).
- With auto exposure + dynamic framerate in a dim room: 16.6–24.0 fps, DQBUF − buffer timestamp
  p50 40–60 ms. `glassd --exposure locked` (dynamic framerate 0, manual 33.3 ms): **29.9 fps**,
  DQBUF − timestamp p50 **32.0 ms** / p99 36.1 ms, 0 gaps, publish−capture p50 36.3 ms (glass-cat,
  300 pkts). The ~1-frame delay before DQBUF is consistent with uvcvideo stamping the frame's
  start and the 614 KB uncompressed frame taking the whole interval to cross USB (unconfirmed;
  an MJPG or smaller mode would test it).
- Tracking compute on the 5950X (ORT CPU, 4 threads, no pinning, no uclamp): build (convert +
  track) p50 4.1 ms / p99 ~5.8 ms; landmarks p50 3.5–3.6 ms, warp 0.4 ms, detector 2.6–2.9 ms when it
  runs.

## Tracked latency on the M2: ~9.3 ms p50 pinned, ~17.4 unpinned — the landmark model at schedutil clocks [LIVE 2026-12-17]

*Superseded 2026-12-17 (Plan 05): with glassd's defaults the M2 now runs p50 3.23 / p99 3.74 ms —
see "PRelu … rewriting it at load" below. The numbers here are the pre-Plan-05 baseline.*

- glassd tracking, 640x480 NV12 @ 29.3 fps, face in view, tuned `balanced` (schedutil), Plan 04 T9
  (3 runs × 1000 packets per setting, `captures/t9_2026-12-17/`): `taskset -c 4-7 --threads 4`
  capture→publish p50 9.1–9.4 / p99 9.6–9.9 ms; `--threads 2` 12.0 / 12.4; unpinned 17.4 / 18.7–19.3.
- Stage p50 (pinned, 4 threads): warp 0.30 ms, landmarks 8.75–9.03, solve 12 µs, filter 0.1 µs; the
  detector runs only on loss (0× per 5 s while tracked).
- **Why landmarks are 9 ms live but 5.6 ms in a back-to-back benchmark:** schedutil lowers the
  P-cluster (cpu4–7, one policy) to ~1704 MHz in the ~25 ms idle gaps between 30 fps frames; it sits
  at 3204 MHz when busy. `examples/lm_timing --gap-ms 25` reproduces 8.6–8.9 ms. A frequency sampler
  that is not pinned to an E-core keeps the cluster busy and hides the effect.
- Rest jitter: frame-to-frame 0.02–0.13 mm (RMS/√2); 10 s SD 0.1–3.7 mm, dominated by body sway.

## `uclamp.min` = 1024 gives the landmark model full-clock speed at 30 fps, unprivileged; 768 does not [LIVE 2026-12-17][REPO]

- `lm_timing` real crop, `--threads 4 --gap-ms 25`, tuned `balanced`, AC, 3 runs per cell, Plan 05 T1
  (`captures/p05_t1_2026-12-17/`). p50 mean (range):
  no clamp pinned 9.18 (9.01–9.28) / unpinned **22.40** (22.26–22.65) ms; `uclamp.min` 768: 6.98 /
  6.99 ms; 1024: **5.67 / 5.66 ms** (range ≤ 0.02 ms), vs the back-to-back reference 5.59 ms pinned.
  p99 with 1024: 5.86–6.20 ms.
- Set with `sched_setattr(KEEP_POLICY|KEEP_PARAMS|UTIL_CLAMP_MIN)` on the thread **before** ORT
  creates its pool: pool threads inherit it (`/proc/<pid>/task/*/sched` shows `uclamp.min` and
  `effective uclamp.min`). No root; no cgroup level from `user.slice` to the tmux scope caps it.
- **EAS places clamped threads on the P-cores by itself:** unpinned + 1024 = pinned + 1024, so
  affinity is unnecessary. Without a clamp, unpinned work lands on E-cores (22 ms).
- **768 maps to the 2568 MHz OPP** (P-cluster median 2568 vs 3204 MHz for 1024), +1.3 ms, ~23 % slower:
  not "close enough". 512 was no better than nothing (pre-plan probe).
- **Power cost is larger than the duty cycle suggests:** with 1024 the P-cluster read ≥ 2.9 GHz in
  57–70 % of 2 ms samples (sampler pinned to cpu0), though the model is busy ~18 % of the time. The
  cluster stays up through most of the 25 ms gaps.
- `libc` 0.2.191's `sched_attr` is the 48-byte VER0 layout, without `sched_util_min/max`. Use a
  56-byte VER1 `#[repr(C)]` struct (`crates/glass-track/src/sched.rs`). rustix 1.1 has no `sched_setattr`.
- **Not every kernel has it:** cosmo's (x86_64, `7.3.9-gentoo`, built without `CONFIG_UCLAMP_TASK`)
  answers `sched_setattr(UTIL_CLAMP_MIN)` with `EOPNOTSUPP` (os error 95) [LIVE 2026-12-17]. glassd's
  clock floor then logs a warning and runs on; `sched_uclamp_round_trip` skips.

## Replay (`glassd --replay`) matches live at p50; both show an intermittent 12.4 ms landmark mode [LIVE 2026-12-17][REPO]

- `.glassrec` v1 = 64-byte header (`GLASSREC`, v1, NV12, w, h, fps×1000, frame_bytes, frames; LE) +
  packed NV12 frames (`crates/glass-capture/src/rec.rs`). 90 s at 640×480 ≈ 1.24 GB; glassd loads
  it fully into RAM (RSS ≈ clip + ~50 MB), so the timed loop never reads the disk.
- Replay ticks on absolute `CLOCK_MONOTONIC` deadlines, plays ping-pong (no seam jump), sets
  `t_capture_ns` = the due time, and drains to the newest due frame on overrun. Its `dqbuf` stage
  is the wake-up lag: p50 53–73 µs (unpinned, uclamp 1024).
- Parity (Plan 08 T5, still clip, uclamp 1024, unpinned, `balanced`, AC): capture→publish p50
  6.05 ms live (1 × 1000) vs 6.11–6.20 ms replay at 29.29 fps (3 × 1000); landmarks 5.69 vs
  5.69–5.80 ms in normal windows. Replay leaves out sensor readout, ISP, driver delivery and camera
  jitter.
- **Intermittent slow mode:** whole 5 s windows run the landmark model at ~12.4 ms
  (≈ 2.2×) on the same input, in 1/7 live windows and 6/21 replay windows, at start-up and mid-run.
  It sets p90/p99 (13–16 ms). *Updated 2026-12-17:* cause found and fixed in Plan 05 T4/T12; see
  the next entry (two run threads on one P-core; fixed by `--pin-threads`, now the default).
- The moves clip passes the axis-sign check (`tools/replay_signs.py`): left −129, right +179 mm (x),
  up +109, down −94 mm (y), near −352, far +362 mm (z), relative to the neighbouring centre segments.

## ORT's caller + workers sharing a P-core run the landmark model 2.2× slower; pin one per core [LIVE 2026-12-17][REPO]

- ORT runs each parallel op over the calling thread plus its `intra_threads − 1` pool workers. At
  30 fps they sleep between frames and the kernel re-places them at every wake-up (preferring each
  one's previous CPU, so a bad placement sticks for seconds). With 4 run threads on the M2's 4
  P-cores, a shared core does two shards in a row → landmarks ~12.4 ms instead of ~5.7 ms.
- Evidence (Plan 05 T4, replay 29.29 fps, unpinned): main shared a CPU with a landmark worker in
  4 of 4 sampled slow windows vs 1 of 94 fast; 0 of 5887 thread samples on E-cores, and the
  *requested* clock was higher in slow windows (achieved clock unmeasured: `cpuinfo_cur_freq` is
  root-only). `lm_timing --gap-ms 25` reproduces it without camera or detector; back to back
  (workers stay hot) it never happens.
- Fix (T12): main thread `sched_setaffinity` → first P-core, workers via
  `session.intra_op_thread_affinities` → one P-core each. `lm_timing --clip --gap-ms 25`: runs
  > 9 ms 263–834 → 1–3 of 2700, p99 13.4–23.2 → 5.83–6.02 ms. glassd replay 3 × 1000 + 10 000:
  slow windows 5/90 → 0/90, p99 6.52–16.20 → 6.58–6.68 ms, p50 unchanged (6.07–6.19 ms).
- `taskset -c 4-7` alone does not prevent it (T11's pinned-to-cluster runs show it).

## PRelu is ~64 % of FaceMeshV2 on ORT's CPU EP; rewriting it at load halves the model and meets G2 [LIVE 2026-12-17][REPO]

- Per-op profile (Plan 05 T5, `lm_timing --profile` + `tools/ort_profile_summary.py`): 69 PRelu
  nodes = 63.6–65.8 % of node time, the convs ~34 %. Not the expected conv-bound model.
- Rewrite (T8): `PRelu(x,s)` → `Mul+Max` (all slopes ≤ 1), `Mul+Min` (all ≥ 1), else
  `Relu(x) + Mul(Min(x,0), s)`. Exact: parity < 0.00005 px on every frame of both clips (4 500).
  Landmark model p50 5.62–5.76 → 2.80–2.97 ms (`lm_timing --clip`, 3 interleaved rounds).
- Adopted at load (T9, `glass_track::onnx_rewrite`, `--prelu-rewrite`, default on): it edits the
  ONNX protobuf on the wire (fields not rewritten are copied byte for byte), then ORT loads it from
  memory. Replay 10 000 frames: **capture→publish p50 3.23 / p99 3.74 ms** (G2: < 5 / < 8), in
  glassd landmarks p50 2.81–2.84 ms in all 69 windows; rewrite off in the same session p50
  6.06–6.15 ms. 120 fps: p99 4.08–4.15 ms, 1 drained frame in 3000.
- Rejected levers: `tract` 1.6–2.4× slower (T7); the PINTO archive has no other ONNX variant
  (fp16/int8 are TFLite only, T8a); XNNPACK (T6) not built — not needed for G2.
- Raw: `captures/p05_t5_2026-12-17/`, `p05_t8_2026-12-17/`, `p05_t9_2026-12-17/`.

---

## Packet `head_pos` is the canonical-face origin, not the head's centre [REPO][LIVE 2026-12-17]

- Real tracker: `head_pos` = EPnP `pose.t` mapped to screen (`glass-track/src/pipeline.rs:171`) = the
  MediaPipe canonical face's origin. Its eye centres (mean of corner vertices 33/133 and 263/362,
  `models/canonical_face_model.obj`) sit at (±3.15, +2.62, +3.47) cm canonical → **eye midpoint =
  head_pos + q·(0, +0.026, −0.035) m** head-local (−Z = toward the nose). The origin is ~3.5 cm
  behind the eyes, ~2.6 cm below them — inside the face, not the skull's centre (~9–10 cm back).
- `glassd --fake` uses a different convention: `head_pos` = eye midpoint + 9 cm z, same height
  (`glassd/src/fake.rs:36`; live log, Plan 07 T2).
- Clients that draw a head (glass-window world view) anchor it on `eye_l`/`eye_r` + `head_quat`, not
  on `head_pos`, so both conventions render alike.

## Tape check, uncalibrated glassd (hfov 70°): range within ±6.5 %, lateral angle within 3° [LIVE 2026-12-17]

Baseline for **Plan 06**: one sitting per spot, so not P1-grade (N ≥ 3). Treat it as a hypothesis,
not a G3 verdict.

- **Rig:** M2 Air, `glassd 0.1.0 (e91c265)` pinned `taskset -c 4-7`, no `glass.toml` (hfov 70°,
  camera centred on the top bezel, tilt 0, unmirrored), 640×480 NV12 at 30 fps.
- **Method:**
  - **r** is a tape from a mark at the screen centre to the bridge of the nose. **x** is a desk
    tape along the laptop's front edge, 0 under the centre, read by eye straight down from the
    nose. **y was not taped.**
  - The user lowered the tape, then held still looking at the mark.
  - Each spot averages 90 FACE+EYES packets of `glass-cat -n 90`.
  - Raw data: `captures/tape_2026-12-17_stations.tsv` and the averaging script
    `captures/tape_2026-12-17_station.sh` (both gitignored).
- **Results** (mm; per-axis std over the 90 packets ≤ 2.6 mm):

  | Spot | Tape r, x | glassd x, y, z | \|r\| error | Lateral angle true → glassd |
  |---|---|---|---|---|
  | 1 | 400, 0 | −8.6, 70.2, 419.6 | +6.4 % | 0.0° → −1.2° |
  | 2 | 550, 0 | −14.8, 55.9, 513.4 | −6.1 % | 0.0° → −1.7° |
  | 3 | 700, 0 | −22.1, 39.0, 662.8 | −5.1 % | 0.0° → −1.9° |
  | 4 | 550, −150 | −134.1, 75.7, 536.0 | +1.4 % | −16.0° → −14.0° |
  | 5 | 550, −250 | −232.3, 63.8, 502.2 | +1.3 % | −27.2° → −24.8° |
  | 6 | 550, +150 | 150.1, 41.4, 515.1 | −2.2 % | +15.9° → +16.2° |
  | 7 | 550, +250 | 216.3, 54.7, 478.9 | −3.9 % | +27.2° → +24.3° |

  True angle = `atan2(x, √(r² − x² − y²))`, using glassd's y as a stand-in for the untaped y.
  glassd's angle = `atan2(x, z)`.
- **Range:** the five spots at r = 550 average −1.9 % (−6.1 to +1.4 %).
  - The depth sweep is **ambiguous**. From 40 to 55 cm, glassd's |r| moved 0.61× the tape's; from
    55 to 70 cm it moved 0.98×.
  - So either near-range depth is compressed, or spot 1 (or 2) was misread by about 2 cm.
    A plain fx / face-scale error would show the same percentage at every distance, which spots 2
    and 3 do (about −5.5 %).
- **Lateral:**
  - At |x| = 25 cm, glassd under-reads x on both sides (−7 % left, −13.5 % right) and the angle by
    2.4–2.9°.
  - At |x| = 15 cm the results disagree: −10.6 % left, 0 % right.
  - Edge under-reading would fit uncalibrated lens distortion (pinhole model, no distortion terms;
    `crates/glass-track/src/pose.rs`), but tape-by-eye error is ±1–2 cm, so this is unconfirmed.
- **Off-centre drift:** centred x drifts left with distance (−8.6 → −22.1 mm), a steady −1.2° to −1.9° angle offset.
  It could be the camera's yaw or principal point, or where the user sat. Unconfirmed.
- **What it means:**
  - For head-coupled rendering, these angle errors change the shape of a sphere at the screen centre
    by at most `cos(true)/cos(glassd) − 1` = −2.4 % (narrower, never wider).
  - So glassd does not cause the "spheres stretch at far left/right" seen in benilla-plus `--glass`.
    That stretch is benilla's lateral mapping, 2.74× the real obliqueness
    (`~/prog/wow/benilla-plus/recommendation.md`).
  - In `glass-window` (true Kooima), any residual shape change is mostly the perceptual effect of
    viewing a slanted flat screen with both eyes.
- **For Plan 06:**
  - Repeat with ≥ 3 sittings per spot, a taped y, and a rigid target (head-rest or mannequin) to
    take tape and posture error out.
  - Fit hfov (and face scale) against the r sweep, and add distortion terms if the edge
    under-reading survives.

## Open Questions

<!-- Things we believe but have not confirmed. Check here before trusting a related assumption;
     move an item up (with its tag) once it is confirmed, or into pitfalls.md if it bit. -->

- **Is glassd's depth compressed at near range, or was a tape reading off?** [TODO] In the
  2026-12-17 tape check, |r| moved 0.61× the tape's from 40 to 55 cm and 0.98× from 55 to 70 cm.
  Settle it in Plan 06 with ≥ 3 sittings per distance on a rigid target.
- **Does glassd under-read lateral position toward the camera's edges?** [TODO] At |x| = 25 cm it
  read −7 % and −13.5 % (angle −2.4° / −2.9°); at 15 cm the two sides disagree. That would fit
  uncorrected lens distortion, but it lies within tape-by-eye error. Plan 06.

---

## Turning the head moves the viewpoint ~50 mm: neck-pivot geometry, removable [LIVE 2026-12-18]

- The eyes ride on a pivot: `viewpoint = c + q·o`, with **o ≈ (0, +70, −118) mm** in head axes (right,
  up, back) from the neck pivot to the eye midpoint. Subtract `swing(q) = q·o − o` to cancel it.
- One person, one sitting, uncalibrated camera (`captures/rec_2026-12-18_turns.glassrec`,
  `pose_log` + `tools/turn_fit.py`; Plan 13 tracker). **Provisional.** Turns of 24.5° / −29.9° moved x
  by −49 / +53 mm, and by +2 / −1 mm with the swing removed. Continuous ±32° shaking: 51 → 4.6 mm RMS.
- **glassd** removes half of the swing by default (`turn_gain` 0.5, the user's live pick; 0.4 earlier the same
  day): a 25–30° turn then moves the published eye ~25 mm. `z_gain` defaults to 0.7 (0.5 for part of 2026-12-18). *(Corrected 2026-12-18, Plan 14: Plan 13 had put this in
  `glass-window` only, on the reasoning that `viewpoint` must stay the true eye midpoint. The user's
  contract is the opposite: the default stream is corrected for every client, and the true midpoint is in
  the raw block, `smooth_viewpoint`.)*
- **Remove the swing before the One Euro filter, measured eye with measured orientation.** Both then belong
  to the same instant, and the filter's velocity needs no correction of its own. `glass-window` had to keep a
  separate low-passed swing velocity to stop prediction from bringing the turn back; that code is gone.
- Nods are cancelled less well (y: +52 → +6 mm, −53 → −12 mm): the neck bends at more than one joint.
- A ~40° glance with the head still moves the (iris-based) viewpoint by ~8 mm.
- The filtered orientation lags the raw one by ~32 ms, the filtered viewpoint by ~20 ms, at 30 fps.

## Protocol v2: what made it safe, and two socket details [LIVE 2026-12-18]

- Same 128-byte layout, new meaning of the eye fields, `version` 2. Every reader accepts version ≥ 1, so a
  benilla-plus binary built the day before, against its vendored v1 client, got the correction (Plan 14 tracker).
- The raw block travels **in the same message** as the packet: a second message could be dropped alone when a
  client's buffer is full, and the halves would pair up wrong.
- **A peer that closes with unread messages leaves `ECONNRESET`, once, ahead of what it sent.** Reading the error
  clears it; the messages queued before the close can still be read (`glassd` `server.rs` `recv_control`, tested).
  The same error is how a client sees glassd exit with its control message unread.
- A control message sent to a glassd that never reads just queues, then gives `EAGAIN`: send with `DONTWAIT`.

## Idle without clients: only a streaming camera is worth keeping warm [LIVE 2026-12-18][REPO]

- `glassd` with no client used ~99 % of a core (three ORT workers at ~27 % each, hot thread ~10 %). Now: 0.12 % while
  it dequeues and drops frames, 0.00 % with the camera closed (Plan 15 T2/T3).
- **What a pause costs on return:** the models nothing (stay loaded, ~65 MB), the tracker one detector run (~3 ms),
  the camera ~1.17 s (`STREAMON`, see `v4l2.md`). Hence two states plus one timer; a "track every 10th frame"
  tier would keep nothing warm that needs it.
- After a pause, reset the ROI, the filters, the frame-rate average and the driver-sequence counter: the driver
  starts `sequence` at 0 again, which reads as a gap of billions otherwise. `seq` in the packet must go on.
- `seq` counts published packets, not camera frames, so a replay must pause with it: `tools/replay_signs.py` maps
  `seq` to the clip frame.
- A liveness probe (connect, then hang up) is a client for a moment: `glassd` waits 20 ms and drops peers with
  `POLLHUP` before it opens the camera.
