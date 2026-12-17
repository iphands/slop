# Plan 04 — Face, eye and 6DoF head tracking in glassd

> **Status**: done
> **Created**: 2026-12-17
> **Depends on**: Plan 01, Plan 02
> **Goal**: In camera mode, `glassd` turns every camera frame into a head pose and eye positions: find the face, track 478 landmarks (iris included), solve 6DoF head pose, place the eyes and viewpoint in the screen frame, filter them, and publish packets with `FACE | EYES` set, so `glass-window` follows a real head.
> **Agent**: implementation agent

---

> **Before writing any code, re-read `context/plans/RULES.md` in full.**
> For historical context, completed plans live in `context/plans/completed/`.

---

## TL;DR

**What**: The tracking stage of the pipeline (README *How it works* steps 2–6; GOALS G2, G3) on
the arm64 dev box, CPU inference through `ort`, wired into `glassd`'s existing single hot thread.

**Deliverables**:
1. `tools/fetch_models.sh`: downloads the face detector, the 478-point landmark model and
   MediaPipe's canonical face model into `models/` (gitignored), checked against sha256 pins.
2. `crates/glass-track` (new): the `Backend` trait with an `ort` CPU backend; the NV12 ROI
   warp; detector decode; the landmark tracker (detect only on track loss); the EPnP + LM pose
   solver; eye placement; camera→screen transform; One Euro filter + velocity.
3. `glass-probe --dump-nv12`: raw frames saved for offline tests and overlays.
4. `glassd` camera mode publishes tracked packets (`FACE`, `EYES`, `confidence`, `viewpoint`,
   `viewpoint_vel`, `head_*`, `eye_*`), with per-stage timings in its log and `--no-track` keeping
   today's untracked behaviour.
5. Measured: capture→publish latency with a face in view (G2), per-stage costs, rest jitter (G3),
   recorded with provenance. Live sign check of every `viewpoint` axis.
6. Docs + harvest: README (status, building, `[camera]`/`[filter]` config), `ort.md` TODOs
   resolved, `distilled.md` entries.

**Estimated effort**: Large (3–4 days)

---

## Scope

**In**: `crates/glass-track/` (new), `crates/glassd/`, `tools/glass-probe/`, `tools/fetch_models.sh`
(new), workspace `Cargo.toml`, `.gitignore`, `glass.example.toml`, `README.md`, `context/`.

**Out**:
- x86_64 and the NVIDIA EPs (`cuda`, `tensorrt`): they cannot be built or measured on this box
  (SERIES *Standing Constraints*). A follow-up plan on the x86 box adds the features.
- Calibration and accuracy (G3 depth ±5%, lateral < 1 cm): needs camera intrinsics and a
  tape-measure procedure. That is the *Calibration* backlog plan. Here, intrinsics come from a
  configured FOV, which is a default, not a measurement.
- Gaze angles (`gaze_yaw_pitch` stays 0); protocol changes (packet v1 is used as is).
- Building ONNX Runtime from source (e.g. for XNNPACK) — only if T9 shows the prebuilt CPU EP
  misses G2, and then as a new plan.

If a fix needs to cross these lines, **stop** and record the blocker in the tracker.

---

## Context

Plans 01–03 built everything around the tracker: the packet and socket, V4L2 capture with
drain-to-newest, and a client that already consumes `viewpoint` with prediction. In camera mode
`glassd` still publishes empty packets, so nothing moves when the user moves. This plan is the
*Tracking* row of SERIES *Backlog Rationale*. Design and algorithms: README *How it works*,
*Coordinate frames*, *Latency budget*; slop `context/algo.md` *EPnP (+ LM refine)* and *One Euro
Filter*; `context/ort.md`; `context/v4l2.md`.

### Pre-Identified Bug/Issue

Feature. Today's behaviour, camera mode with a face in front of the camera (2026-12-17):

```bash
$ target/release/glassd &          # camera mode, /dev/video1 NV12 640x480 @ 30
$ target/release/glass-cat --count 3
seq       11 ---- viewpoint (    0.0,     0.0,     0.0) mm  conf 0.00  age   109.3 us
seq       12 ---- viewpoint (    0.0,     0.0,     0.0) mm  conf 0.00  age   111.4 us
seq       13 ---- viewpoint (    0.0,     0.0,     0.0) mm  conf 0.00  age   131.5 us
$ target/release/glass-cat --count 60 --quiet --stats
packets 60  rate 29.98 Hz  seq gaps 0  cam_fps 29.99
capture->publish p50      84.2 us  p90      98.0 us  p99     126.4 us  max     126.4 us
publish->recv    p50      35.1 us  p90      53.9 us  p99      78.2 us  max      78.2 us
```

`----` = no flags. `glass-window` shows `glass (no face)` and holds the eye at `[0, 0, 0.6]`.
The hook is marked in the hot loop:

```rust
// crates/glassd/src/camera.rs:146-150
        let (t_cap, t_dq, drv_seq, drained) = (f.t_ns, f.t_dqbuf_ns, f.sequence, f.drained);
        // (Tracking will read `f.y` / `f.uv` here.)

        fps.update(t_cap);
        pkt.flags = 0;
```

### Prior Measurements

| Source | Metric | Result | Runs | Spread |
|--------|--------|--------|------|--------|
| Plan 02 tracker Evidence (`captures/glasscat_2026-12-17_camera_*`) | capture→publish p99, untracked camera mode (dark room, 15 fps) | 829 / 805 / 114 µs | 3 | wide; all < 1 ms |
| This plan's reproduction above (lit room) | capture→publish p50 / p99, untracked | 84 / 126 µs | 1 | anecdote — T9 re-measures |
| Plan 01 tracker Evidence | publish→recv p50 | 24–31 µs | 3 | p99 0.25–0.5 ms |
| User run 2026-12-17 (`glass-probe /dev/video1 --frames 300`) | delivered fps | 29.307 (interval std 0.215 ms) | 1 | glassd above saw 29.99 — open in Plan 02 |

So the tracker inherits ~0.1 ms of plumbing; the < 5 ms p50 / < 8 ms p99 budget (G2) is almost
entirely inference + geometry.

### Why pre-converted ONNX models + the prebuilt ORT CPU EP

- **Models.** MediaPipe ships TFLite. Converting ourselves (tf2onnx / tflite2onnx) needs a Python
  venv with TensorFlow or onnx; neither `onnx` nor `numpy` is installed and there may be no
  aarch64 wheels for Python 3.15 — a fragile prerequisite for every fresh checkout. Instead,
  fetch Apache-2.0 conversions that already exist and pin them by sha256:
  - **Detector:** Qualcomm AI Hub `mediapipe_face` ONNX export (BlazeFace, 256x256 input, 896
    anchors). Runs only on track loss, so its size hardly matters.
  - **Landmarks:** PINTO model zoo `410_FaceMeshV2` = MediaPipe Face Landmarker v2's
    `face_landmarks_detector` (478 points including irises, 256x256 input). Qualcomm's landmark
    model is rejected: it has 468 points, **no iris** (metadata `landmarks [1, 468, 3]`).
  - **Canonical face:** MediaPipe `canonical_face_model.obj` (468 vertices, cm), from the
    official repo.
- **Runtime.** `ort`'s prebuilt ONNX Runtime for `aarch64-unknown-linux-gnu` is CPU-only (MLAS,
  which has NEON kernels). The XNNPACK EP planned in `ort.md` is **not** in any prebuilt Linux
  build; asking for it means compiling ONNX Runtime. Start with the prebuilt CPU EP, measure
  (T1, T9), and only build from source if G2 is missed. `tract` stays possible behind the same
  `Backend` trait.

### Key Facts

| Fact | Value | How confirmed |
|---|---|---|
| Latest `ort` | `2.0.0-rc.15` (ONNX Runtime 1.31, MSRV 1.92; rustc here is 1.99). Default features include `download-binaries`, `copy-dylibs`, `ndarray`. EP features: `xnnpack`, `cuda`, `tensorrt`, `openvino`, `acl`, `webgpu`, `nnapi`; `load-dynamic` for a system lib | `cargo info ort` (+ `--verbose`), 2026-12-17 |
| Prebuilt ORT for aarch64 Linux | Two builds: `none` (CPU) and `cuda13,tensorrt,nvrtx`. No `xnnpack` build for any Linux target | `ort-sys-2.0.0-rc.15/build/download/dist.tsv:8-9`; feature → dist matching in `build/download/resolve.rs:51-60`, 2026-12-17 |
| ORT binaries are downloaded **at build time** from `cdn.pyke.io` | the first build needs network; `ORT_LIB_LOCATION` / `load-dynamic` are the offline route | `dist.tsv` URLs; build mechanics unconfirmed — confirm in T1 |
| Detector file | `mediapipe_face-onnx-float.zip` (2 605 605 B, sha256 `06ffe2fa…5210308`) → `face_detector_onnx/face_detector.onnx` (`d7828583…6c658b`) + `.data` (`b3be3dc4…56442e3`). Input `image [1,3,256,256]` RGB float 0..1; outputs `box_coords_1 [1,512,16]`, `box_coords_2 [1,384,16]`, `box_scores_1 [1,512,1]`, `box_scores_2 [1,384,1]` | downloaded from `qaihub-public-assets…/mediapipe_face/releases/v0.69.0/`, `metadata.json` read, `sha256sum`, 2026-12-17. License Apache-2.0 (HF `qualcomm/MediaPipe-Face-Detection` card) |
| Detector anchors / score activation | 512 = 16x16x2 (stride 16), 384 = 8x8x6 (stride 32); 16 values = box (4) + 6 keypoints (12). Whether scores are logits and boxes are pixel offsets | anchor split inferred from shapes; activation **unconfirmed — confirm in T4** |
| Landmark file | `410_FaceMeshV2/resources.tar.gz` (18 578 115 B, sha256 `bcbc0e7f…642e79d`) → `face_landmarks_detector_1x3x256x256.onnx` (4 955 225 B, `70fe4e14…92b4048`). Contains a `tf.math.sigmoid` output head (the face-presence score) | downloaded from `s3.ap-northeast-2.wasabisys.com/pinto-model-zoo/410_FaceMeshV2/`, `tar tzvf`, `strings`, 2026-12-17. License Apache-2.0 (repo `LICENSE`) |
| Landmark model I/O names, layout (478×3 flat?), coordinate units, value range of input | — | **unconfirmed — confirm in T1** (ort prints them) |
| Canonical face | `canonical_face_model.obj`, 468 `v` lines, centimetres (first vertex `0 -3.406 5.980`), sha256 `8bac8044…bc0c54e618`. No iris vertices | `curl` from `google-ai-edge/mediapipe/master/mediapipe/modules/face_geometry/data/`, `grep -c '^v '`, 2026-12-17 |
| Iris landmarks | indices 468–472 and 473–477 (centre first); which is the user's left | index ranges from MediaPipe docs; side **unconfirmed — confirm in T5 overlay** |
| Camera | `/dev/video1` NV12 640x480, stride 640, 30 fps; no V4L2 controls; image orientation/mirroring as delivered | `glass-probe` 2026-12-17 (user run); mirroring **unconfirmed — confirm in T2 dump** |
| Camera intrinsics | unknown; the config default horizontal FOV is a guess | **deferred — Calibration plan** (see Open Question 3) |
| `Frame` API | `y: &[u8]`, `uv: Option<&[u8]>`, `stride`, `width`, `height`, `t_ns` | `crates/glass-capture/src/frame.rs:37-53` |
| No `nalgebra` in the workspace yet | needed for SVD in EPnP | `grep nalgebra Cargo.toml` → no hit, 2026-12-17 |
| Python tooling | Python 3.15.2, pip 26.1.2; no `onnx`, no `numpy` | `python3 -c 'import onnx'` → ModuleNotFoundError, 2026-12-17 |

### Rejected Claims

- **"The camera is mirrored, so flip X."** Not known. README *Coordinate frames* defines +X as the
  user's right; whether the apple-isp image needs a flip to get there is settled by T2's dump and
  T8's live sign check — never by assumption.
- **"XNNPACK is just a cargo feature."** Not on Linux with prebuilt binaries (see Key Facts).

---

## Step-by-Step Tasks

### Wave 1 — runtime and inputs (exits when both models run under ort on this box and real NV12 frames are on disk)

### T1: `glass-track` crate, ort CPU backend, `fetch_models.sh`, inference smoke

**File**: `tools/fetch_models.sh` (new), `crates/glass-track/` (new: `Cargo.toml`, `src/lib.rs`,
`src/backend.rs`, `examples/infer.rs`), workspace `Cargo.toml`, `.gitignore` (`models/`).

**What to do**:
- `fetch_models.sh`: download the three sources in Key Facts into a temp dir, verify the sha256 of
  each archive/file, extract only the needed files into `models/` (`face_detector.onnx` + `.data`,
  `face_landmarks_detector.onnx`, `canonical_face_model.obj`), print sizes. Idempotent; refuses to
  overwrite a file whose hash differs. `set -euo pipefail`.
- `ort = { version = "=2.0.0-rc.15", default-features = false, features = [std, tracing, download-binaries, copy-dylibs, api-31] }`
  (no `ndarray`) — adjust if the build says otherwise and record why.
- `Backend` trait: `fn run(&mut self, input: &[f32], outputs: &mut [&mut [f32]]) -> Result<()>` over
  pre-sized buffers; `OrtBackend::new(path, intra_threads)` with graph optimisation level 3,
  `intra_threads` explicit, inter-op 1, spinning setting recorded. Print model I/O names + shapes at
  load (debug log).
- `examples/infer.rs`: load each model, 20 warm-up + 1000 timed runs on a constant input, print
  p50/p99/max per model, for `--threads 1` and `--threads 2`.

**Verify**:
```bash
tools/fetch_models.sh && tools/fetch_models.sh        # 2nd run: "ok (cached)" for every file, exit 0
sha256sum models/*                                     # matches the pins in the script
cargo run --release -p glass-track --example infer -- --threads 1   # I/O shapes + p50/p99 per model
cargo run --release -p glass-track --example infer -- --threads 2
cargo fmt --all --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace
```
Expected: both models load; landmark output includes 478×3 values and a presence score; timings
printed. Record I/O names/shapes in `ort.md` and the timings in Evidence (3 runs each setting).

**Expected observation**:
- **Confirms if**: landmark model p50 ≤ 3 ms at 1–2 threads (README budget 1–3 ms) and the
  detector p50 ≤ 10 ms (it runs rarely).
- **Refutes if**: landmark p50 > 5 ms — G2's p50 is then out of reach with this EP; record it and
  raise Open Question 1 before Wave 2.
- **Within noise if**: 1 vs 2 threads differ by less than the run-to-run spread.

**Commit**: `[glass][P4][T1][track] add glass-track with ort CPU backend, fetch_models.sh with sha256 pins, inference smoke`

### T2: `glass-probe --dump-nv12`

**File**: `tools/glass-probe/src/main.rs`

**What to do**: `--dump-nv12 <path>` writes the last captured frame's raw NV12 (Y then UV, rows
copied without stride padding) to `<path>`; the log prints `WxH`. Capture a set into `captures/`
named `frame_2026-MM-DD_<pose>_640x480.nv12` for poses: centre 60 cm, left, right, up, down,
near (~35 cm), far (~1 m), no face. Convert one to PNG (`magick -size 640x480 -depth 8 nv12:…`
or `ffmpeg -f rawvideo -pix_fmt nv12`) and **look at it**: note whether the image is mirrored
(raise a hand on your right side).

**Verify**:
```bash
target/release/glass-probe /dev/video1 --frames 30 --dump-nv12 captures/frame_$(date +%F)_centre_640x480.nv12
stat -c %s captures/frame_*_centre_640x480.nv12        # → 460800 (640*480*3/2)
ffmpeg -loglevel error -f rawvideo -pix_fmt nv12 -s 640x480 -i captures/frame_*_centre_640x480.nv12 -y captures/frame_centre.png   # look at it
# + gate 1–3
```
Expected: a correct colour image; mirroring recorded in the tracker (needs the human in front of
the camera for the pose set).

**Commit**: `[glass][P4][T2][tools] add glass-probe --dump-nv12 for offline tracking input`

### Wave 2 — image to landmarks (exits when 478 landmarks overlay correctly on every dumped pose and the tracker re-detects after loss)

### T3: NV12 ROI warp into the model input

**File**: `crates/glass-track/src/warp.rs` (new)

**What to do**: `Roi { cx, cy, size, angle }` (pixels, radians) → affine map from the model's
`N×N` input to the frame. `warp_nv12(frame, roi, out: &mut [f32])` samples Y and UV bilinearly,
converts to RGB (BT.601; limited vs full range from what T2's frames show — the dark room read
Y≈16, which suggests limited) and writes planar NCHW in the model's value range. Out-of-frame
samples are black. No allocation. Also `Roi::to_frame(p)` for mapping model coordinates back.

**Verify**:
```bash
cargo test -p glass-track warp       # synthetic NV12: solid colours → expected RGB ±1/255; a 90° ROI rotates a test pattern; to_frame∘from_frame = id
cargo run --release -p glass-track --example warp -- captures/frame_*_centre_640x480.nv12 --roi 320,240,300,0.3 --out captures/p4_crop.ppm   # look at it: upright-rotated crop, correct colours
# + gate 1–3
```
Expected: tests pass; the crop is the requested region, rotated as asked; warp time printed (< 0.3 ms
budget at 256x256).

**Commit**: `[glass][P4][T3][track] add NV12 rotated-ROI warp to planar RGB f32`

### T4: Face detector decode

**File**: `crates/glass-track/src/detect.rs` (new)

**What to do**: Letterbox the full frame into 256x256 (via `warp` with a zero-angle ROI), run the
detector, build the 896 anchors (stride 16 ×2, stride 32 ×6, centres at (i+0.5)/grid), decode
box + 6 keypoints, sigmoid scores if they are logits (check the raw range first and record it),
threshold 0.5, weighted NMS (IoU 0.3). Keep the highest-scoring face (GOALS: primary face). Map
back to frame pixels.

**Verify**:
```bash
cargo test -p glass-track detect     # anchors count/positions; decode of a hand-made raw vector; NMS merges overlaps
cargo run --release -p glass-track --example detect -- captures/frame_*_640x480.nv12 --out-dir captures/p4_det/   # box + 6 keypoints drawn; look at each
# + gate 1–3
```
Expected: one box on every face pose including near/far; nothing on the no-face frame; keypoints on
eyes/nose/mouth/ears.

**Commit**: `[glass][P4][T4][track] add BlazeFace anchor decode and weighted NMS`

### T5: Landmarks and the detect-on-loss tracker

**File**: `crates/glass-track/src/landmarks.rs`, `src/tracker.rs` (new)

**What to do**: ROI from a detection (rotation from the eye keypoints, square, scale 1.5 — check
MediaPipe's face-detection-to-ROI settings and record the source) and ROI from the previous
frame's landmarks (eye corners 33/263 for rotation, bounding box × 1.5). Run the landmark model,
map 478 points back to frame pixels (keep z), read the presence score. `Tracker::step(frame)` →
`Option<Landmarks>`: detector only when there is no track or presence < threshold. Count detector
runs. Identify which iris block (468–472 vs 473–477) is the user's left and name them.

**Verify**:
```bash
cargo test -p glass-track tracker    # ROI-from-landmarks round trip; loss → next step runs the detector (mock backend)
cargo run --release -p glass-track --example track -- captures/frame_*_640x480.nv12 --out-dir captures/p4_lm/   # 478 points + iris circles drawn; look at each
# + gate 1–3
```
Expected: the mesh sits on the face in every pose; iris points on the pupils; the no-face frame
reports no track; per-stage time printed (warp, landmarks, detector when run).

**Commit**: `[glass][P4][T5][track] add 478-landmark tracking with ROI carry-over and detect-on-loss`

### Wave 3 — geometry (exits when synthetic poses round-trip and the screen-frame signs are tested)

### T6: Head pose: EPnP + Levenberg–Marquardt against the canonical face

**File**: `crates/glass-track/src/pose.rs`, `src/canonical.rs` (new); workspace dep `nalgebra`.

**What to do**: Parse `canonical_face_model.obj` (cm → m). Use a stable vertex subset (no jaw, no
lips): take MediaPipe's `procrustes_landmark_basis` from
`face_geometry/data/geometry_pipeline_metadata_landmarks.pbtxt` (fetch and cite it; record the
indices and weights in the code with the source). Pinhole intrinsics from `hfov_deg` and the frame
size. EPnP (4 control points, SVD) for the initial pose, then LM on the 6 pose parameters
(reprojection error, a few iterations, early exit). Warm-start from the previous frame's pose.

**Verify**:
```bash
cargo test -p glass-track pose       # synthetic: project the canonical subset at yaw ±35°, pitch ±25°, 0.35–1.2 m with 0.5 px noise → |Δt| < 1 % of depth, |Δrot| < 1°; mutation: flip one axis sign → tests fail
# + gate 1–3
```
Expected: tests pass; solve time printed by the bench test (< 0.2 ms budget with PnP + eyes + filter).

**Commit**: `[glass][P4][T6][track] add EPnP + LM head pose against MediaPipe canonical face`

### T7: Eyes, camera→screen transform, One Euro filter and velocity

**File**: `crates/glass-track/src/eyes.rs`, `src/frames.rs`, `src/filter.rs` (new); `glass.example.toml`; `README.md` (*Configuration*)

**What to do**:
- Eyes: back-project each iris centre to a ray; intersect it with the depth of that eye's
  canonical eye-centre transformed by the head pose. `viewpoint` = midpoint.
- Camera→screen: camera frame per README (+X user's right — apply the mirror flip only if T2/T8
  showed it is needed), then translate/rotate by `[camera] offset_mm = [x, y, z]` and `tilt_deg`;
  default offset `(0, height_mm/2 + 6, 0)` from `[screen]`. `SCREEN_CAL` only when `[camera]` was
  given explicitly. glassd reads `glass.toml` with its own small serde struct (shared file format,
  separate parser — extracting a shared config crate is left to the Calibration plan; say so in the
  code comment).
- One Euro on each `viewpoint` axis (`[filter] min_cutoff`, `beta`, `d_cutoff`), velocity from the
  filtered derivative, head pose filtered the same way (quaternion: slerp toward the new value with
  the same alpha).
- README *Configuration*: mark `[camera]` and `[filter]` keys implemented with their defaults
  (Rule B6).

**Verify**:
```bash
cargo test -p glass-track eyes frames filter   # head 5 cm right in camera → viewpoint.x +0.05 in screen; tilt rotates Y/Z as documented; filter: still input → output converges, step → lag < 2 frames at default beta; velocity of a ramp = slope ±2 %
# + gate 1–3
```
**Commit**: `[glass][P4][T7][track] add eye placement, camera-to-screen transform, One Euro filter and velocity`

### Wave 4 — integrate, measure, document (exits when the plan's gate step 6 and 7 pass live)

### T8: Tracking in glassd's hot loop

**File**: `crates/glassd/src/camera.rs`, `crates/glassd/src/main.rs`, `crates/glassd/Cargo.toml`

**What to do**: Build the `Tracker` before streaming (models from `--models <dir>`, default
`models/`; a clear error naming `tools/fetch_models.sh` when missing). In the loop: `step(&f)`,
fill the packet (`FACE` when a pose was solved, `EYES` when both irises were placed,
`confidence` = presence score, `viewpoint_vel`, head/eye fields), `PREDICTED` never set here.
`--no-track` keeps today's behaviour. Add stages to the 5 s log line: warp, detect (runs/5 s),
landmarks, solve, filter. `--threads N` for intra-op. Allocation check: a debug-build counting
allocator test around `Tracker::step` on a dumped frame; if `ort` allocates per run, try
pre-bound outputs (IoBinding) and record the outcome either way (Open Question 2).

**Verify**:
```bash
# gate 1–5 (IPC step: glassd --fake still passes)
target/release/glassd & GP=$!; sleep 2
target/release/glass-cat --count 300          # human moves head: left/right/up/down/near/far — record each axis sign (README Coordinate frames)
kill $GP; wait $GP
target/release/glassd & GP=$!; target/release/glass-window --windowed   # human: the scene follows the head; HUD says "glass"
kill $GP; wait $GP
```
Expected: flags `FE` with a face, `----` after the face leaves, back within a frame or two of
returning; every axis moves with the promised sign; first log line SHA = `git rev-parse --short HEAD`.

**Commit**: `[glass][P4][T8][glassd] run face/eye/head tracking in the camera hot loop`

### T9: Measure G2 latency, stage costs and rest jitter

**File**: tracker Evidence; `captures/` (gitignored)

**What to do**: Release build, face in view, default threads then the other thread setting, 3 runs
each: `glass-cat --count 1000 --quiet --stats` (capture→publish p50/p99, fps, gaps) + the glassd
stage log. Rest jitter: head still at ~60 cm for 10 s, RMS of `viewpoint` per axis (a
`glass-cat --jitter` flag or a log parser — whichever is smaller; it is a measurement tool, keep it
in `tools/glass-cat`). Check the environment first (P1.5: load, thermal).

**Verify**: numbers recorded in Evidence with capture files; gate 1–3 if code changed.

**Expected observation**:
- **Confirms if**: capture→publish p50 < 5 ms and p99 < 8 ms (G2, M2) in all 3 runs; rest jitter
  RMS < 1 mm per axis (G3).
- **Refutes if**: p50 ≥ 5 ms or p99 ≥ 8 ms in any run — record which stage dominates, add a
  Follow-up (thread setting, XNNPACK build, smaller ROI input) rather than optimising in this task.
- **Within noise if**: the two thread settings differ by less than the run-to-run spread.

**Commit**: `[glass][P4][T9][measure] record tracked capture-to-publish latency, stage costs and rest jitter (3 runs per setting)`

### T10: Docs and harvest

**File**: `README.md`, `context/ort.md`, `context/distilled.md`, `context/pitfalls.md`, `context/v4l2.md` (if T2/T3 taught anything about the image), tracker

**What to do**: README status + *Building and running* (`tools/fetch_models.sh`, `glassd --models`,
`--threads`, `--no-track`), *Platforms* (measured latency on the M2). `ort.md`: replace the
`[TODO]`s with what T1/T8/T9 confirmed (prebuilt CPU only, I/O, threads, allocation). `distilled.md`:
model I/O, detector activation, iris sides, mirroring, measured stage costs. Pitfalls for anything
that took more than one attempt. Propose (do not write) slop-level entries
(`../../context/high_level.md` for ort / model sources) — outside the project, needs approval.

**Verify**:
```bash
grep -n "TODO" context/ort.md          # → no hit, or each remaining one names a later plan
# + gate 1–3
```
**Commit**: `[glass][P4][T10][docs] document tracking setup and harvest ort/model findings`

---

## Critical Files

| File | Change | Priority |
|------|--------|----------|
| `tools/fetch_models.sh` | *new* — model download + sha256 pins | P0 |
| `crates/glass-track/` | *new* — backend, warp, detect, landmarks, tracker, pose, eyes, frames, filter | P0 |
| `crates/glassd/src/camera.rs` | tracking in the hot loop, stage timings | P0 |
| `crates/glassd/src/main.rs` | `--models`, `--threads`, `--no-track`, config load | P0 |
| `Cargo.toml` (workspace) | members + `ort`, `nalgebra` | P0 |
| `.gitignore` | `models/` | P0 |
| `tools/glass-probe/src/main.rs` | `--dump-nv12` | P1 |
| `glass.example.toml` | `[camera]`, `[filter]` | P1 |
| `tools/glass-cat/src/main.rs` | rest-jitter measurement (T9), if chosen | P2 |
| `README.md`, `context/ort.md`, `context/distilled.md` | docs + harvest | P1 |

---

## Open Questions / Risks

1. **Is the prebuilt CPU EP fast enough for G2 (< 5 ms p50, < 8 ms p99 on the M2)?** XNNPACK is
   not available prebuilt. *How we'll settle it*: T1 times the models alone; T9 measures the whole
   pipeline. Missing it → Follow-up: build ORT with XNNPACK, or try `tract`, in a new plan.
   **T1 (2026-12-17):** landmarks alone take 7.14 ms p50 at 1 intra-op thread, 4.5 ms at 2,
   3.3 ms at 4 (spinning on; 3 runs each, tracker Evidence). So G2 p50 needs ~4 threads and leaves
   ~1.5 ms for everything else; p99 < 8 ms looks safe. Still open until T9 measures the real loop.
   Levers if T9 misses: XNNPACK build, `tract`, fp16/int8 variants, the 192x192 attention mesh.
   **T5 (2026-12-17):** T1 timed a *constant* input. Real face crops take **5.6 ms p50 at 4
   threads** (11.0 ms at 1) — content-dependent, ~1.7×; not subnormals (FTZ tested, no effect);
   PReLU (69 layers) suspected. The landmark stage alone is now over G2's 5 ms p50 with this EP.
   Add to the levers: rewrite PReLU as `max(x,0) + a·min(x,0)` in the graph. T9 measures the loop
   and records the verdict; the fix is a follow-up plan, not this one.
   **T9 (2026-12-17): ANSWERED — no.** Live, pinned, 4 threads, tuned `balanced`: p50 9.1–9.4 ms,
   p99 9.6–9.9 ms; the landmark model is ≈ 9 ms because schedutil runs the P-cluster at ~1.7 GHz
   between 30 fps frames (5.6 ms at 3.2 GHz). Follow-ups in the tracker.
2. **Can the hot loop be allocation-free with `ort`?** `session.run` may allocate output tensors.
   *How we'll settle it*: T8's counting-allocator test; IoBinding with pre-bound outputs if needed.
   If it still allocates, record the per-frame count as a deviation (GOALS engineering goal).
   **ANSWERED (T8): no** — 8 heap allocations (~1 KB) per frame, all inside `Session::run`;
   IoBinding gets it to 4, not adopted. Recorded as a deviation (tracker Notes, `ort.md`).
3. **Intrinsics are a guess**, so absolute depth is scaled wrong by the same factor as the FOV
   error. Head-coupled parallax still moves the right way, just too much or too little.
   **deferred — Calibration plan** (tape-measure depth fit / checkerboard). The default FOV is
   labelled unmeasured in `glass.example.toml`.
4. **Canonical face size vs the real user** biases depth the same way. **deferred — Calibration
   plan** (IPD / tape check).
5. **Axis signs and mirroring** are invisible to the build. *Mitigation*: unit tests in T7 for
   the transform; T2 dump for mirroring; T8 live sign check per axis (gate step 6).
   **ANSWERED (T8):** every axis has the README sign (guided live check); the camera is unmirrored
   (the user's live A/B, after an interim wrong flip — tracker Notes).
6. **The camera runs at 30 fps**, so a new pose exists every 33 ms whatever the tracker costs;
   motion-to-photon is dominated by the camera. *Mitigation*: velocity + client prediction
   (already in `glass-window`); not fixable in this plan.
7. **Third-party model conversions.** *Mitigation*: sha256 pins; every model's output is checked
   by looking at overlays (T4, T5), not trusted.
8. **The detector is the 256x256 variant, not the 128x128 short-range one.** *How we'll settle
   it*: T4 must detect the near (~35 cm) and far (~1 m) dumps.
   **ANSWERED (T4):** the 256x256 detector found one face in every pose dump, near and far, and none
   in the no-face dump (T4 checklist, tracker Evidence).
9. **Build needs network the first time** (ORT download in `ort-sys`'s build script).
   *Mitigation*: record in SERIES *Standing Constraints* in T1; `ORT_LIB_LOCATION` as the offline
   route.
10. **x86 + NVIDIA not covered.** **deferred — needs the x86 box**; a follow-up plan adds the
    `cuda`/`tensorrt` features and measures there.
11. **Human needed** for T2's pose set, T8's sign check and look, T9's face-in-view runs. Ask at
    those points; do not fake poses.

---

## Verification Checklist

- [x] T1: `tools/fetch_models.sh` twice → second run all cached, hashes match; `infer` prints both models' I/O and p50/p99 for 1 and 2 threads (3 runs each in Evidence)
- [x] T2: `--dump-nv12` file is 460 800 bytes and converts to a correct image; mirroring recorded
- [x] T3: warp tests pass; crop PPM looked at — right region, rotation and colours
- [x] T4: every face dump gets one box with sensible keypoints, the no-face dump none (overlays looked at)
- [x] T5: 478-point overlays sit on the face in all poses; iris sides named; loss → detector re-runs
- [x] T6: synthetic round trip within 1 % depth / 1°; axis-flip mutation fails the tests
- [x] T7: transform, filter and velocity tests pass; README *Configuration* updated
- [x] T8: live — flags `FE` with a face, every `viewpoint` axis has the README sign, `glass-window` follows the head (looked at) — 2026-12-17: guided axis check, all six directions correct; loss/reacquire clean; 29.30 Hz, 0 gaps
- [x] T9: G2 latency and rest jitter recorded, 3 runs per setting, verdict written against the targets — 2026-12-17: 9 runs; verdict G2 refuted (p50 9.1–9.4 ms), G3 jitter inconclusive (body sway)
- [x] T10: `ort.md` has no unresolved TODO; README documents fetch/run/config — 2026-12-17: ort.md TODO-free (legend only); README commands checked against --help
- [x] All: the project gate (Rule A) passes on the final commit — 3da494f: 1–5 (109 tests, failing-safe summary), step 6 = T9's live runs (tracking code unchanged since)
- [x] All: findings harvested into `context/` (Rule D) — bytes on disk, re-read (distilled, ort, pitfalls, v4l2; slop high_level/algo/pitfalls with approval)
- [x] All: plan + tracker `git mv`'d to `completed/`, `SERIES.md` marked done (Rule C)
