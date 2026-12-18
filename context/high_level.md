# High Level Dependencies Overview

## Graphics & Rendering

### Vulkan Bindings
- **ash** - Low-level Vulkan bindings for Rust
  - Used in: `rt-rs`, `ascii-rt-glm5`
  - Pros: Direct Vulkan API access, minimal overhead, type-safe wrappers, supports all Vulkan features
  - Cons: Verbose, requires manual memory/resource management, steep learning curve
  - Alternatives: `vulkano` (higher-level, safer but more restrictive), `wgpu` (cross-platform abstraction)

### Math Libraries
- **glam** - Fast SIMD-optimized math library
  - Used in: `rt-rs`
  - Pros: Excellent performance (SIMD), minimal dependencies, simple API, small binary size
  - Cons: Less features than nalgebra, f32-focused

- **nalgebra** - Comprehensive linear algebra library
  - Used in: `ascii-rt-glm5`
  - Pros: Feature-rich, generic over scalar types, supports complex operations (decompositions, etc.)
  - Cons: Slower than glam for simple operations, larger compile times
  - Note: Choose `glam` for real-time graphics, `nalgebra` for scientific/general-purpose math

## Windowing & Terminal

### Window Management
- **winit** - Cross-platform window creation and event handling
  - Used in: `rt-rs`
  - Pros: Mature, widely used, good OS integration, supports all major platforms
  - Alternatives: `sdl2`, `glutin`

- **ash-window** - Helper for creating Vulkan surfaces from winit windows
  - Used in: `rt-rs`
  - Integrates winit windows with ash/Vulkan

### Terminal Control
- **crossterm** - Cross-platform terminal manipulation
  - Used in: `ascii-rt-glm5`
  - Pros: Pure Rust, works on Windows/Unix/macOS, async support, feature-rich
  - Alternatives: `termion` (Unix-only), `console` (similar features)

### TUI Widgets
- **ratatui** - Immediate-mode TUI widgets (Chart, Table, Layout) on top of crossterm
  - Used in: `immich` (jobrate)
  - Pros: `ratatui::init()/restore()` handle raw mode + panic hook; re-exports crossterm (`ratatui::crossterm`) so no version skew; Braille `Chart` gives smooth line graphs
  - Cons: Immediate mode = you redraw everything each frame (cheap in practice)
  - Alternatives: `cursive` (retained mode, callback style), raw crossterm (DIY)

## Memory & Performance

### GPU Memory Management
- **gpu-allocator** - Vulkan/DX12/Metal memory allocator
  - Used in: `ascii-rt-glm5`
  - Pros: Handles complex GPU memory allocation strategies, reduces fragmentation
  - Based on AMD's Vulkan Memory Allocator (VMA)

### Data Casting
- **bytemuck** - Safe, zero-cost casting between data types
  - Used in: `rt-rs`
  - Pros: No runtime overhead, compile-time safety checks, works with GPU buffers
  - Essential for uploading data to GPU (vertices, uniforms, etc.)

### Parallel Processing
- **rayon** - Data parallelism library
  - Used in: `ascii-rt-glm5`, `qbots/world` (nav graph generation)
  - Pros: Easy parallel iterators, work-stealing scheduler, excellent CPU utilization
  - Use for: CPU-based ray tracing, image processing, batch operations
  - qbots note (Plan 18): parallelizes `NavGraph::generate`'s per-column floor probes and
    per-node adjacency checks via `par_iter`. Collect into sorted `Vec` first for deterministic
    node IDs, then build the spatial index sequentially. `generate-map-cache --jobs N` uses
    `std::thread::scope` (not rayon) for the N-maps-at-once outer parallelism — rayon is
    reserved for within-one-map work so the work-stealing scheduler isn't fighting the outer pool.
    Result: 2.4× wall-clock speedup (8 q2dm maps: 22.9s → 9.5s at --jobs 4).

## Media / Remote Transcoding

### Remote ffmpeg (GPU on another box)
| | ffmpeg-over-ip (v5) | rffmpeg |
|---|---|---|
| Transport | own TCP proto, HMAC-signed argv | SSH |
| Files | **tunneled back to client** (no NFS, no path mapping) | needs shared FS with identical paths |
| ffmpeg on server | bundled patched jellyfin-ffmpeg 7.1 (NVENC/NVDEC/tonemap_cuda/VAAPI/QSV) | whatever is installed |
| Fallback | `fallbackToLocal` on connect failure | local fallback host |
| Cons | 3rd-party binary sees every file ffmpeg opens; I/O latency on seek-heavy jobs | SSH key/FS plumbing, built for Jellyfin |
- ffmpeg-over-ip used in: `immich` (noir's immich_server → cosmo NVENC)

## Vision / Inference / Capture

### Neural inference runtimes
| | ort (ONNX Runtime) | tract | burn (+wgpu) |
|---|---|---|---|
| Impl | C++ runtime, Rust bindings | pure Rust | pure Rust |
| Speed (tiny CNNs, CPU) | fastest (MLAS, XNNPACK) | 1.6–2.4× slower (measured, glass 2026-12-17) | GPU dispatch overhead dominates small models |
| Accel | CUDA, TensorRT, OpenVINO, ROCm, XNNPACK EPs | NEON/AVX kernels | Vulkan/Metal via wgpu |
| Cons | native lib to ship/link | fewer ops, slower | young, model import limits |
- ort chosen for: `glass` (behind a Backend trait so tract can be swapped in)
- ort facts from glass (2026-12-17): prebuilt binaries are fetched at build time (`download-binaries`,
  ORT 1.31, static `libonnxruntime.a`); XNNPACK has **no prebuilt Linux build** (CPU EP = MLAS/NEON on
  arm64; CUDA/TensorRT builds exist for x86_64 and aarch64). M2: FaceMeshV2 landmarks 5.6 ms at full
  clock (4 threads, real crops; constant inputs run ~1.7× faster — benchmark with real data), ~9 ms at
  a 30 fps duty cycle under schedutil. Safe `Session::run` allocates (~8 per call).
  *Update 2026-12-17 (glass Plan 05):* 2.8 ms after rewriting PRelu at load (exact; ORT's CPU PRelu
  was ~64 % of the model — see `algo.md` "PRelu rewrite"), so G2 is met without XNNPACK.
- tract measured (glass Plan 05 T7, M2, same FaceMeshV2 model, tract-onnx 0.23.11): output equal to
  ORT within 0.0001 px; 2.0–2.4× slower single-threaded, 1.6–1.7× with its 4-thread
  `multithread-mm` matmul pool (process-wide executor). A crate rebuild costs ~130 s. Keep it as
  a no-native-library fallback, not a speed option.
- Face models used by glass (fetched by `glass/tools/fetch_models.sh`, sha256-pinned, never committed):
  PINTO_model_zoo 410 FaceMeshV2 (478 points incl. iris, 256², Apache-2.0), Qualcomm AI Hub
  MediaPipe-Face BlazeFace export (256², logit scores), MediaPipe canonical face mesh (468 vertices, cm).

### Webcam capture
| | v4l (V4L2 direct) | nokhwa | GStreamer |
|---|---|---|---|
| Control | full: fmt, S_PARM interval, controls, buffer count | abstracts away knobs | pipelines, plugins |
| Latency | MMAP, zero-copy, kernel timestamps | extra layer/copies | queue/latency tuning needed |
| Platform | Linux only | cross-platform | cross-platform |
- v4l chosen for: `glass` (Linux-only, latency-first)

### Rendering for small demos
- **wgpu** — safe cross-API GPU layer (Vulkan on Linux incl. Asahi Honeykrisp). Far less code than
  raw ash; present modes Mailbox/Immediate available for low latency. Used in: `glass` example client.

### On-screen debug text on wgpu
| Option | Pros | Cons |
|---|---|---|
| **font8x8** + own instanced-quad pass | MIT, zero deps, ASCII 8x8 bitmaps; one R8 atlas, `textureLoad`, integer scale = crisp; no per-frame alloc | pixel-font look, ASCII only, you write ~150 lines of pass |
| glyphon (cosmic-text) | real fonts, shaping, any script | pins a wgpu major (we are on 31); glyph cache + extra deps |
| wgpu_text (ab_glyph) | simpler than glyphon, TTF | also pins wgpu; needs a font file |
- font8x8 chosen for: `glass` (glass-window console, Plan 10).
