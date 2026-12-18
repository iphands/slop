# ONNX Runtime via `ort` (glass)

Tags: [DOC] docs/README, [SOURCE] crate source, [LIVE date] measured here, [TODO] verify before
relying on it. Version in use: **`ort = "=2.0.0-rc.15"`** (ONNX Runtime 1.31) — Plan 04 T1.

## Why
Fastest practical runtime for tiny CNNs (BlazeFace, FaceMesh) on both x86_64 and arm64, with
pluggable execution providers (EPs). Kept behind glass-track's `Backend` trait so `tract` (pure
Rust) can be swapped in.

## EP plan
| Target | EP | cargo feature (ort) | Notes |
|---|---|---|---|
| arm64 (dev box) | CPU (MLAS, NEON) | default | **Prebuilt, in use.** See measured timings below |
| arm64 | XNNPACK | `xnnpack` | **No prebuilt Linux build** [SOURCE] — enabling the feature finds no matching `dist.tsv` row; needs ORT built from source. Only if the CPU EP misses G2 — *2026-12-17: it no longer does (Plan 05 T9, PRelu rewrite); the source build (`tools/build_ort_xnnpack.sh`) was not run* |
| x86_64 | CPU (MLAS) | default | AVX2/AVX-512 |
| x86_64 NVIDIA | CUDA, TensorRT | `cuda`, `tensorrt` | Prebuilt `cuda13,tensorrt,nvrtx` build exists for x86_64 and aarch64 Linux. TensorRT builds an engine on first run: cache it or the first frames stall |
| later | OpenVINO, ROCm | `openvino`, `rocm` | stubs |

## Binaries [SOURCE][LIVE 2026-12-17]
- `download-binaries` fetches a prebuilt build **at build time** (ort-sys build script) from
  `cdn.pyke.io`, matched on target + EP feature set (`ort-sys/build/download/dist.tsv`,
  `resolve.rs:51-60`). Linux builds: aarch64 `none`, `cuda13,tensorrt,nvrtx`; x86_64 `none`,
  `openvino`, `webgpu`, `nvrtx`, `migraphx`, `cuda13,tensorrt,nvrtx`.
- The CPU build is **`libonnxruntime.a`, linked statically** (`cargo:rustc-link-lib=static=onnxruntime`
  + `stdc++`), cached in `~/.cache/ort.pyke.io/dfbin/<target>/<sha256>/` (114 MB on aarch64). No
  `.so` ships next to our binaries. Offline: `ORT_LIB_LOCATION`, or `load-dynamic`.
- `download-binaries` needs **exactly one TLS feature**; with `default-features = false` the build
  fails ("a TLS feature must be configured"). `tls-native` needs OpenSSL headers (openssl-sys) —
  not installed on the dev box — so glass uses **`tls-rustls`**.
- Features in use: `std, tracing, download-binaries, tls-rustls, copy-dylibs, api-31` (no
  `ndarray`). MSRV of ort rc.15 is 1.92 (glass-track sets `rust-version = "1.92"`).

## API facts (2.0.0-rc.15) [SOURCE][LIVE 2026-12-17]
- **One environment per process**: a second `ort::init().build()` fails with "only one environment
  is allowed per process" → create it once (glass-track `backend::environment()`, a `OnceLock`)
  and pass `&env` to every `Session::builder(&env)`.
- Builder methods return `Result<SessionBuilder, Error<SessionBuilder>>` (not `ort::Error`) —
  map them for `anyhow`. `GraphOptimizationLevel::All` = `ORT_ENABLE_ALL`; `Level3` is only
  `ORT_ENABLE_LAYOUT`.
- `with_intra_threads(n)`, `with_inter_threads(1)`, `with_intra_op_spinning(bool)` (default on).
  Sessions get per-session thread pools unless a global pool is configured.
- Input without a copy: `TensorRef::from_array_view((shape_vec_i64, &buf[..]))` in
  `ort::inputs![name => view]`. Outputs: `out[name].try_extract_tensor::<f32>() -> (&Shape, &[f32])`.
- `Session::run` and `run_binding` both build a `SessionOutputs` (a `Vec` collect) per call —
  per-run heap allocation on our side of the FFI (Plan 04 Open Question 2). `IoBinding::bind_output`
  accepts only tensors made with `Tensor::new` (pre-allocated); `bind_input` of an owned tensor may
  clone it.
- `ort` logs every graph transform at INFO through `tracing` → filter `ort=warn`.
- Per-session worker pinning: `builder.with_config_entry("session.intra_op_thread_affinities",
  "6;7;8")` — one `;`-separated entry per pool worker (`intra_threads − 1`; the caller is not
  pinned by ORT), logical processors numbered **from 1** on Linux too (`6;7;8` → CPUs 5, 6, 7,
  checked in `/proc/<pid>/task/*/status`, Plan 05 T12) [LIVE 2026-12-17]. `commit_from_file` takes
  `&mut self` in rc.15. The `Environment` method `with_intra_affinity` is for the *global* pool only.
- External weights (`model.onnx` + `model.data`) load when the `.data` file sits next to the model.

## Models in use (Plan 04) [LIVE 2026-12-17]
| File | Input | Outputs |
|---|---|---|
| `face_detector.onnx` (+ `.data`; Qualcomm AI Hub BlazeFace export) | `image [1,3,256,256]` | `box_coords_1 [1,512,16]`, `box_coords_2 [1,384,16]`, `box_scores_1 [1,512,1]`, `box_scores_2 [1,384,1]` — scores are **logits** (−843…−2 on a flat 0.5 input), coords look like 256-px offsets (−69…131) |
| `face_landmarks_detector.onnx` (PINTO 410 FaceMeshV2, 1x3x256x256) | `input_12 [1,3,256,256]` | `Identity [1,1,1,1434]` (= 478×3), `Identity_1 [1,1,1,1]` (presence **logit**, −14.2 on a flat input), `Identity_2 [1,1]` (1.0 on a flat input — meaning unknown) |
Detector (Plan 04 T4, real faces): sigmoid the logits; coords are offsets in 256-px model units from fixed-size anchor centres (16²×2 then 8²×6); input **0..1** (face 0.83–0.94 vs no-face 0.255; −1..1 gives no-face 0.47). Landmark input range: T5.

## Measured: CPU EP on the M2 (Asahi) [LIVE 2026-12-17]
`examples/infer` (constant input, 20 warm-up + 1000 back-to-back runs), 3 runs each, p50 (p99) ms:

| intra threads | detector | landmarks |
|---|---|---|
| 1 | 7.35 (7.43) | 7.14 (7.21–7.45) |
| 2 | 4.02–4.08 (4.07–4.14) | 4.51–4.56 (4.56–4.66) |
| 4 | 2.59–2.85 (2.64–3.00) | 3.25–3.56 (3.29–3.61) |
| 4, spinning off | 2.55–2.56 (2.9–7.7) | 3.46–4.25 (4.9–5.5) |

- Pinning to the P-cores (`taskset -c 4-7`; cores 0–3 are E-cores, capacity 571 vs 1024) changes
  nothing at 1 or 2 threads **in a back-to-back benchmark**. *Corrected 2026-12-17 (Plan 04 T8/T9):
  that does not carry over to glassd — its hot thread, idle between frames, wakes on an E-core;
  unpinned tracked latency is 17.4 ms vs 9.3 ms pinned.*
- Back-to-back runs keep the cores busy and at full clock; at 30 fps there are ~25 ms idle gaps and
  schedutil (tuned `balanced`) drops the P-cluster to ~1.7 GHz. Measured (Plan 04 T9) [LIVE
  2026-12-17]: real-crop landmarks 5.6 ms back to back vs 8.6–8.9 ms with `lm_timing --gap-ms 25`,
  8.75–9.03 ms live in glassd. Raw: `captures/infer_2026-12-17_*.txt`, `captures/t9_2026-12-17/`.

**Content-dependent cost (Plan 04 T5) [LIVE 2026-12-17]:** the table above used a *constant*
input. Real crops are ~1.7× slower — landmarks at 4 threads: constant 3.22–3.42 ms, real face
5.59–5.76, real wall 4.68–4.84, noise 5.85–6.03 ms p50 (3 runs, `examples/lm_timing`); 1 thread
7.1 vs 11.0 ms. Not subnormals: `SessionBuilder::with_flush_to_zero()` (config
`session.set_denormal_as_zero`) plus FPCR.FZ on the calling thread (verified to flush) changed
nothing. Suspect PReLU (69 of the model's ops) — *confirmed 2026-12-17, see the profile below.*
**Benchmark with real crops.**

## Per-op profile: FaceMeshV2 on ORT 1.31 CPU EP (M2) [LIVE 2026-12-17]
- `lm_timing --profile <prefix>` + `tools/ort_profile_summary.py` (Plan 05 T5). 186 nodes/run:
  Conv 71, PRelu 69, FusedConv 35, MaxPool 6, Pad 3, Reshape 2.
- **PRelu = 63.6–65.8 % of node time** (~3.9 ms of ~6.0 ms profiled), Conv 21 %, FusedConv 12–14 %,
  the rest < 2 % (6 profiles, 4 threads pinned, uclamp 1024, 30 fps pacing). PRelu costs
  0.45–2.8 ns/element on large maps and up to 16 ns on 2×2 maps: per-call overhead, not bandwidth.
  ORT does not fuse PRelu into Conv (FusedConv takes Relu/LeakyRelu-style activations only).
- **Fix: rewrite PRelu before ORT sees it** (Plan 05 T8/T9) [LIVE 2026-12-17]. `PRelu(x, s)` =
  `Max(x, s·x)` if every slope ≤ 1, `Min(x, s·x)` if every slope ≥ 1, else
  `Relu(x) + s·Min(x, 0)` — exact (each element is `x` or `s·x`). This model's slopes span
  [−5.36, 19.8]: 26 nodes take `Mul+Max`, 43 the 4-op form. Landmark model p50 5.62–5.76 →
  2.80–2.97 ms (`lm_timing --clip`, 3 rounds), parity < 0.00005 px over 4 500 frames. Profile of
  the all-4-op variant (one 300-run profile): Conv family 54 % of node time, Min/Add/Mul/Relu
  10–13 % each. Done at load on the protobuf
  bytes (`glass_track::onnx_rewrite`, `Session::builder().commit_from_memory`); a model with
  external data must stay on `commit_from_file` (the detector has no PRelu, so it does).
  Why ORT's PRelu is slow was not checked in its source.
- The profiler adds ~4 µs per node (+0.78 ms/run here): compare profiled runs with profiled runs.
- The JSON is written by `Session::end_profiling()`; the path given is a prefix (ORT appends
  `_<date>_<time>_<ms>.json`). Node events: `cat == "Node"`, name `…_kernel_time`,
  `args.op_name`, `args.output_type_shape`; runs: `name == "model_run"`.

## Idle and spinning [LIVE 2026-12-18]

- With `allow_spinning` on, the pool's workers spin only for a while after each `Run`: with no runs, glassd (4
  threads) uses 0.0–0.1 % of a core. No session needs unloading to be quiet (Plan 15 T2).
- At 29 fps the three workers show ~27 % of a core each for a ~2.8 ms model (~8 %). The rest is probably that
  spinning (inferred, not profiled). `session.force_spinning_stop` exists in our ORT build; untried.

## Latency rules
- Create the session and the input/output buffers once; write the input in place (glass-track
  `Backend::input_mut`). Zero allocation is not reachable through the safe API: `run` makes 8 heap
  allocations (~1 KB) per call, `run_binding` 4 — both build a `SessionOutputs` (Plan 04 T8,
  `examples/alloc_check`) [LIVE 2026-12-17]. glass keeps plain `run`; IoBinding was not adopted.
- Graph optimisation level All; fixed batch 1, static shapes (the backend rejects dynamic dims).
- Pin thread counts explicitly (4 beats 2 by ~2.6 ms live on the M2); spinning on for the tail.
- Pin **each run thread to its own** performance core (caller + every worker), not just the
  process to the cluster: two on one core = 2.2× for seconds (Plan 05 T12, `distilled.md`).
  Benchmark at the real duty cycle (`--gap-ms`): back to back hides this.
- Run 10+ warm-up inferences before reporting latency.
- Profile per op before choosing a lever (`--profile`): the expensive op may be a cheap-looking
  element-wise one (PRelu here, not the convs), and graph surgery can beat a new EP.
- `tract` (pure Rust, 0.23.11, feature `tract`) is 2.0–2.4× slower single-threaded and 1.6–1.7×
  with a 4-thread `multithread-mm` pool than ORT's CPU EP on this model (Plan 05 T7) [LIVE
  2026-12-17]; `Executor` is set process-wide (`tract_linalg::multithread::set_default_executor`).
