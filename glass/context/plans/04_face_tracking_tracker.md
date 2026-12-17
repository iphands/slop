# Plan 04 — Face, eye and 6DoF head tracking in glassd — Tracker

## Overview

- Status: 60% complete (6/10 tasks)
- Start date: 2026-12-17
- Plan: `context/plans/04_face_tracking.md`
- Evidence: `captures/` (gitignored): `frame_<date>_<pose>_640x480.nv12` dumps, `p4_*` overlays,
  `glasscat_<date>_tracked_*` / `glassd_<date>_tracked_*` logs. Environment: M2 Air, Asahi,
  `/dev/video1` apple-isp NV12 640x480 @ 30, release builds, lit room, a face in view.

## Resume Instructions

1. Read `../CLAUDE.md` (slop git discipline), `CLAUDE.md`, `context/plans/RULES.md` (in full),
   then `04_face_tracking.md`; skim `context/ort.md`, `context/v4l2.md`, `context/distilled.md`,
   slop `context/algo.md` (*EPnP*, *One Euro*).
2. Environment: `tools/fetch_models.sh` once (after T1) — models live in `models/`, never committed.
   The first build after adding `ort` needs network (ORT binaries are downloaded by `ort-sys`).
   The room must be lit and the session unlocked for T2, T5, T8, T9 (a human in front of the camera).
3. Ordering: waves in order. T2 can run before T1 (independent). T3 → T4 → T5 strictly; T6 and T7
   need only T5's landmark type and may be built against synthetic data. T8 needs T5–T7. T9 after T8.
4. Restore the system state after the session (P2.4): stop every `glassd` you started (by pid),
   no camera controls exist to restore, leave `models/` in place.
5. Commit per task as `[glass][P4][T<n>][<topic>] <summary>`, with **this tracker's row in the same
   commit**. Never push.

## Open Unknowns

- ~~Landmark model I/O names, flat layout, coordinate units, input value range (T1).~~ RESOLVED (T1): input `input_12 [1,3,256,256]`; outputs `Identity [1,1,1,1434]` (478×3), `Identity_1 [1,1,1,1]` presence logit, `Identity_2 [1,1]` (1.0, unknown). Coordinate units and input range: T5 (needs a real face).
- ~~Detector score activation and box units (T4).~~ RESOLVED (T4): scores are logits → sigmoid; box/keypoint raw values are offsets in 256-px model units from fixed-size anchor centres; input range 0..1 (wider face/no-face margin than −1..1; matches Qualcomm metadata).
- ~~Which iris block is the user's left (T5); whether the camera image is mirrored (T2, T8).~~ RESOLVED (T2, T5): the camera image is **not mirrored** — the camera's own view (T2; T7 negates image x for README's +X = user's right, T8 confirms live). Iris 468–472 is on the image-left eye = the **person's right**, 473–477 the person's left (T5 overlays, all poses).
- Whether `ort`'s run allocates per frame (T8).

## Progress

| # | Task | File / Module | Status | Notes |
|---|------|---------------|--------|-------|
| 1 | T1: glass-track crate, ort CPU backend, fetch_models.sh, inference smoke | `crates/glass-track/`, `tools/fetch_models.sh` | done | fetch_models.sh: 4 files fetched, 2nd run all cached, hashes = pins; a wrong existing file → exit 1, untouched. ort rc.15 builds with tls-rustls (tls-native needs OpenSSL headers, absent), ORT 1.31 CPU static-linked from ~/.cache/ort.pyke.io. I/O recorded in ort.md. Landmarks p50 7.14 ms @1 thread, 4.5 @2, 3.35 @4 (spin) → expected ≤3 ms **refuted** at 1 thread; G2 p50 still plausible at 4 threads (OQ1 updated). |
| 2 | T2: glass-probe --dump-nv12 + pose set | `tools/glass-probe/src/main.rs` | done | `--dump-nv12`: tight NV12 (unit test), 460 800 B. Pose set captured by the user (`captures/frame_2026-12-17_{centre,left,right,up,down,near,far,righthand,noface}_640x480.nv12`), all 460 800 B, contact sheet looked at: every pose as asked; noface has only a shoulder. **Not mirrored**: the user's left → image right, raised right hand → image left; up → image up (no vertical flip). |
| 3 | T3: NV12 rotated-ROI warp | `crates/glass-track/src/warp.rs` | done | `warp.rs`: Roi (to/from frame), Nv12 view, BT.601 limited YCbCr→RGB, `warp_nv12` into planar NCHW: 16.16 fixed-point interior (bilinear luma, **nearest chroma**), clamped float edge path, black outside. 5 tests (solid colours, 90° rotation turns a ramp, ROI round trip, outside = black, fixed-point vs float sampler < 3/255 — a half-pixel mutation fails it). Crops looked at (`captures/p4_crop_*.ppm`): right region, rotation sense, colours, black corners. 256² warp p50 281.5–281.8 µs (budget 0.3 ms). |
| 4 | T4: detector decode + NMS | `crates/glass-track/src/detect.rs` | done | `detect.rs`: 896 anchors (16²×2 + 8²×6, fixed size), decode (256-px offsets + anchor), sigmoid(logits), threshold 0.5, best weighted-NMS cluster (IoU 0.3), letterboxed full frame → frame pixels. 3 tests (anchor layout, decode, weighted NMS). On the 9 pose dumps: every face pose detected (score 0.83–0.94, near 294 px box, far 67 px), noface none (max 0.255). Overlays looked at (`captures/p4_det/`): boxes on faces, eye/nose/mouth/ear keypoints in place. Input 0..1 chosen over −1..1 (noface 0.47 vs 0.255 — worse margin). ~2.8 ms at 4 threads warm. |
| 5 | T5: landmarks + detect-on-loss tracker | `crates/glass-track/src/{landmarks,tracker}.rs` | done | `landmarks.rs` (ROI from detection / from landmarks per MediaPipe's graphs: scale 1.5, square long side, rotation kp0→kp1 / 33→263; 478 points to frame px; presence sigmoid) + `tracker.rs` (detector only without a ROI or on loss, same-frame re-detect; StepTimes). 4 new tests incl. a mock-backend detect-on-loss sequence. On the 9 dumps: every face pose tracked (presence 1.000, tracked step too), noface none. Overlays looked at (`captures/p4_lm/`): mesh on the face, iris 468 on the image-left pupil = **person's right**, 473 = person's left. ROI converges in ~4 steps on a still frame. Tracked step: warp 282 µs, landmarks **5.57 ms** p50 (4 threads) — real input, see Notes. |
| 6 | T6: EPnP + LM head pose | `crates/glass-track/src/{pose,canonical}.rs` | done | `canonical.rs` (OBJ parse cm→m; MediaPipe `procrustes_landmark_basis` 33 ids + weights, fetched and cited, sha256 55ca7c4c…) + `pose.rs` (EPnP: PCA control points, weighted 12x12 null vector, distance-ratio scale, Kabsch; LM on (ω, t) with left-multiplied rotation, Cholesky, early exit; warm start, EPnP fallback above 6 px RMS). Tests: 27 poses over yaw ±35°, pitch ±25°, 0.35–1.2 m with 0.5 px noise on the real canonical subset → all within |Δt| < 1 % z and |Δrot| < 1°; two sign-flip mutations (EPnP row, LM Jacobian) each fail them. Solve: cold 14–20 µs, warm 3.8–5.1 µs p50 (6 runs). Real dumps (`examples/pose`): translation signs and depths right (left +0.19 m x, near 0.28 m, far 1.02 m); see Notes for pitch. |
| 7 | T7: eyes, camera→screen, One Euro, velocity | `crates/glass-track/src/{eyes,frames,filter}.rs` | pending | |
| 8 | T8: tracking in glassd's hot loop | `crates/glassd/src/{camera,main}.rs` | pending | needs a human for the sign check + look |
| 9 | T9: measure G2 latency, stage costs, rest jitter | tracker Evidence | pending | needs a human in view |
| 10 | T10: docs + harvest | `README.md`, `context/` | pending | |

**Status values**: `pending` | `in-progress` | `done` | `blocked` | `skipped` | `invalid` —
the last three always carry a reason in the row's Notes cell.

## Evidence

| Date | What ran (command / build / input) | Result | Runs | Spread / notes |
|------|------------------------------------|--------|------|----------------|
| 2026-12-17 | Planning baseline: `glassd` camera mode (untracked) + `glass-cat --count 60 --quiet --stats` | 29.98 Hz, 0 gaps, capture→publish p50 84.2 µs / p99 126.4 µs, flags none | 1 | anecdote; T9 re-measures with tracking |
| 2026-12-17 | `examples/infer --threads 1` (unpinned + `taskset -c 4-7`), release @ T1 tree, constant 0.5 input, 20 warm-up + 1000 runs; `captures/infer_2026-12-17_{u1,p1}_*.txt` | detector p50 7.35 ms / p99 7.39–7.46; landmarks p50 7.14 / p99 7.19–7.45 | 3+3 | pinning: no difference (within noise) |
| 2026-12-17 | same, `--threads 2` (`u2`, `p2`) | detector p50 4.02–4.08 / p99 4.07–4.14; landmarks p50 4.51–4.56 / p99 4.56–4.66 | 3+3 | pinning: within noise |
| 2026-12-17 | same, `--threads 4` (`p4` pinned, `u4` unpinned) | detector p50 2.59–2.85 / p99 2.64–3.00; landmarks p50 3.25–3.56 / p99 3.29–3.61 | 3+3 | back-to-back runs keep spinning workers hot; T9 measures the 30 fps loop |
| 2026-12-17 | same, `--threads 4 --no-spin` (`u4nospin`) | detector p50 2.55–2.56 / p99 2.9–7.7; landmarks p50 3.46–4.25 / p99 4.9–5.5 | 3 | spinning off: p50 similar, tail clearly worse |
| 2026-12-17 | `glass-probe /dev/video1 --frames 30 --dump-nv12 captures/frame_2026-12-17_test_640x480.nv12` | 460 800 B; G1 fps check PASS (30 fps) in this run; dqbuf lat p50 82.5 / p99 97.8 µs | 1 | Plan 02 note: the user's earlier run read 29.307 fps (FAIL) |
| 2026-12-17 | `examples/warp captures/frame_2026-12-17_centre_640x480.nv12 --roi …` 256x256, 1000 runs after 20 warm-up, release; `captures/warp_2026-12-17_fixedpoint.txt` | face crop (230 px, angle 0 / 0.5) p50 281.5–281.8 µs, p99 303–426 µs; full-frame letterbox p50 209.5–209.8 µs | 3 | first version (float, bilinear chroma) 927 µs p50 (1 run each, superseded) |
| 2026-12-17 | `examples/detect captures/frame_2026-12-17_*_640x480.nv12 --out-dir captures/p4_det` (4 threads, input 0..1) and `--norm signed` (`captures/p4_det_signed`) | 0..1: faces 0.827–0.940, noface max 0.255; −1..1: faces 0.858–0.947, noface max 0.470. Per-frame 2.75–2.96 ms warm (first two frames 6–7 ms) | 1 per pose (9 frames) | 0..1 has the wider face/no-face margin (0.57 vs 0.39) |
| 2026-12-17 | `examples/track captures/frame_2026-12-17_*_640x480.nv12 --out-dir captures/p4_lm` (4 threads, 0..1 input); 199 tracked steps on centre | all 8 face poses tracked, presence 1.000; noface no track. Tracked step warp p50 282 / p99 284 µs, landmarks p50 5571 / p99 5611 µs; detector 4.6–6.8 ms when it runs | 1 per pose; 199 steps | −1..1 input also 1.000 presence (not discriminative; 0..1 kept, matches the detector) |
| 2026-12-17 | `examples/lm_timing captures/frame_2026-12-17_centre_640x480.nv12 --threads 4` (300 runs per input); `captures/lm_timing_2026-12-17_t{4,1}.txt` | landmarks p50 by input: constant 0 / 0.5 → 3.22–3.42 ms; real face crop 5.59–5.76 ms; real wall crop 4.68–4.84; uniform noise 5.85–6.03. 1 thread: 7.1 vs 11.0 ms (face) | 3 (4 thr), 1 (1 thr) | **content-dependent ~1.7×**; T1's constant-input numbers understate real cost |
| 2026-12-17 | `cargo test --release -p glass-track pose_timing -- --nocapture` ×3 unpinned, ×3 `taskset -c 4-7`; `captures/pose_timing_2026-12-17.txt` | cold (EPnP+LM) p50 14.0–20.3 µs, p99 15.8–23.4; warm (LM, 4 iters) p50 3.8–5.1 µs | 6 | one earlier 31.6 µs run overlapped a build; not counted |
| 2026-12-17 | `examples/pose captures/frame_2026-12-17_*_640x480.nv12` (hfov 70° default, uncalibrated); `captures/pose_2026-12-17_hfov70.txt` | t (OpenCV cam, m): centre (+0.01,+0.03,0.59), left (+0.19,+0.03,0.57), right (−0.19,+0.04,0.57), up (−0.01,−0.12,0.61), down (+0.01,+0.08,0.48), near z 0.28, far z 1.02; yaw left +26.8° / right −21.1°; pitch −7.3…−13.5° in every pose, far −32.9°; RMS 0.72–3.66 px; warm re-solve 1 iter | 1 per pose | stills: no angle ground truth |

## Notes / Deviations
- **T1 expected observation refuted at 1 thread (2026-12-17):** the landmark model takes 7.14 ms p50 on one P-core with the prebuilt CPU EP (README budget 1–3 ms, plan threshold 5 ms). It scales to 4.5 ms (2 threads) and 3.3 ms (4 threads, spinning). G2's p50 < 5 ms is therefore reachable only with ~4 intra-op threads and little headroom; Open Question 1 updated. Not a stop: Wave 2 proceeds, T9 decides with the real loop.
- **Deviations in T1:** `models/` was already in `.gitignore` (no edit). `ort` needs a TLS feature for `download-binaries`; the plan's feature list omitted it → `tls-rustls` (OpenSSL headers absent for `tls-native`). ONNX Runtime allows one environment per process → shared `OnceLock` env. No unit test for the backend: the only meaningful check needs the models (the `infer` example is the verification; a model-gated test would silently pass on a fresh checkout).
- **Mirroring settled (T2, 2026-12-17):** apple-isp delivers the camera's own view, not a selfie mirror. T7's camera-frame conversion must negate image x to get README's +X = user's right; T8's live sign check confirms it end to end.
- **T3 deviation — nearest chroma, fixed point (2026-12-17):** the plan said "samples Y and UV bilinearly". Measured on a P-core (1 run per step, face crop): float bilinear everything 927 µs → interior fast path without bounds checks 724 → multiplies instead of /255 620 → chroma removed entirely (experiment) 296 → nearest chroma 433 → 16.16 fixed-point stepping + nearest chroma **281 µs**. Bilinear chroma costs ~2× for detail a half-resolution plane does not have at face-crop scale. The same single-thread loop on an E-core (cpus 0–3) takes ~2.0 ms — the hot thread must stay on a P-core (T8: consider `--cpu`).
- **T5 finding — landmark cost depends on input content (2026-12-17):** constant inputs (T1's benchmark) run in 3.3 ms at 4 threads, real crops in 5.6 ms (noise 5.9, a wall 4.7); 1 thread 7.1 vs 11.0 ms. Not the warp gap, not the detector's thread pool (4/1 threads, spin on/off: 5.6 ms throughout), **not subnormals** (ORT `with_flush_to_zero` on the pool + FPCR.FZ on the calling thread, verified to flush: no change — the option and its asm were removed again). ORT's per-op profiler was inconclusive (its overhead inverted the totals); PReLU (69 layers) took +1.2 ms on real input there. Suspect: a data-dependent (branchy) PReLU kernel. **T1's expected observation therefore holds as refuted on real input too: landmarks alone exceed G2's 5 ms p50.** Per the plan, optimisation waits for T9's real-loop measurement; Open Question 1 updated.
- **Misread during T5, no bug:** the `track` example's "detector runs 11" first looked like 10 lost tracks on a still frame; it is the cumulative counter over all poses (8 faces × 1 + noface × 2 + bench 1). A 40-step ROI log on one frame showed no loss and convergence in ~4 steps.
- **T6 (2026-12-17):** solver works in the **OpenCV camera frame** (x image-right, y down, z forward), `X_cam = R·p_model + t`; T7 converts to README's frames. Weights normalised to mean 1. The canonical model's axes are +x = person's **left**, +y up, +z out of the face, so facing the camera is a 180° turn about x. Added `examples/pose` (not in the plan's file list) for the real-dump check. **Unverified:** pitch reads −7…−13° in every still and −33° in the far one; the camera looks up from below the face (ceiling in frame) and the user's gaze is unknown, so stills can't say whether that offset is real. T8's live sign check (nod up/down) settles the sign; G3 accuracy stays with the calibration follow-up.

## Follow-ups

| Follow-up | Why | Lands in |
|-----------|-----|----------|
| `cuda` / `tensorrt` features + measurement on the x86 + NVIDIA box | cannot build or measure here | a later plan on the x86 box |
| Intrinsics, canonical-face scale, depth/lateral accuracy (G3) | out of scope (Open Questions 3, 4) | Calibration plan |
