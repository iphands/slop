# ONNX Runtime via `ort` (glass)

Tags: [DOC] docs/README, [TODO] verify before relying on it.

## Why
Fastest practical runtime for tiny CNNs (BlazeFace, FaceMesh) on both x86_64 and arm64, with
pluggable execution providers (EPs). Keep it behind glass-track's `Backend` trait so `tract`
(pure Rust) can be swapped in.

## EP plan
| Target | EP | cargo feature (ort) | Notes |
|---|---|---|---|
| arm64 | XNNPACK | `xnnpack` | NEON; set intra-op threads small (1–2) for latency [TODO: bench] |
| x86_64 | CPU (MLAS) | default | AVX2/AVX-512 |
| x86_64 NVIDIA | CUDA, TensorRT | `cuda`, `tensorrt` | TensorRT builds an engine on first run: cache it (engine cache path) or first frames stall |
| later | OpenVINO, ROCm | `openvino`, `rocm` | stubs |

## Latency rules
- Create session + allocate input/output tensors once; reuse via IoBinding / pre-allocated
  tensors (no per-frame Vec) [TODO: confirm ort 2.x API names].
- Graph optimisation level: all; freeze shapes (fixed batch 1) so no dynamic-shape planning.
- Pin thread counts explicitly; default thread pools spin and fight the hot thread.
- Run 10+ warm-up inferences before reporting latency.

## Binaries [TODO]
- `ort` `download-binaries` feature fetches prebuilt libonnxruntime; confirm aarch64-linux
  availability. Fallback: system lib via `ORT_LIB_LOCATION` / `load-dynamic` (Fedora: not
  packaged on the dev box as of 2026-12-16).

## Models (MediaPipe, Apache-2.0) [TODO: pick exact files + sha256]
- Face detector short range (BlazeFace), 128x128 RGB input, anchors + regressors → decode +
  weighted NMS on our side.
- Face landmarks with attention / face_landmarker: 478 points (468 mesh + 10 iris). Input
  192x192 or 256x256 depending on variant. Output x,y in crop pixels, z relative.
- Source: TFLite → ONNX via tf2onnx, or PINTO_model_zoo conversions. Never commit weights.
