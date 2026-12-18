# Plan 11 — Track from YUYV webcams (cosmo + Logitech C615)

> **Status**: done
> **Created**: 2026-12-17
> **Depends on**: Plan 02, Plan 04
> **Goal**: `glassd` with no flags tracks a face on a YUYV-only UVC webcam (cosmo's Logitech C615) by converting each frame to NV12 into a pre-allocated buffer.
> **Agent**: implementation agent

> **Before writing any code, re-read `context/plans/RULES.md` in full.**
> For historical context, completed plans live in `context/plans/completed/`.

## TL;DR

**What:** a YUYV 4:2:2 → NV12 4:2:0 converter in `glass-capture`, used by `glassd`'s camera loop when
the negotiated format is YUYV, plus a tracking-aware default mode (≥ 640x480) so auto-selection does
not pick 320x240.

**Deliverables:**
1. `glass_capture::convert::yuyv_to_nv12` — allocation-free, stride-aware, unit-tested against a
   hand-computed pattern; timed at 640x480 by `examples/yuyv_conv`.
2. `glassd`: accepts YUYV (and NV12) for tracking; converts into a buffer allocated once before the
   loop; with no `--mode`, tracking selects with a 640x480 minimum. README updated.
3. Live check on cosmo: `glass-cat --check` ok at ~30 Hz, faces tracked with the user at the camera.

**Estimated effort:** 2–3 hours.

## Scope

In: the converter, glassd's mode check / default mode / camera loop, README, SERIES constraints for
cosmo. Out: MJPEG decode, `glass-probe --record` from YUYV cameras (follow-up), calibration of the
C615 (Plan 06), the CUDA/TensorRT EPs. Anything beyond: a tracker blocker, not scope growth.

## Context

New dev machine **cosmo** (2026-12-17): x86_64 Ryzen 9 5950X, NVIDIA GPUs, Logitech HD Webcam C615 on
`/dev/video0` (uvcvideo). It offers only `YUYV` and `MJPG`; glassd's tracker only reads NV12
(`warp_nv12`), because the M2's apple-isp is NV12-only.

### Pre-Identified Bug/Issue

```bash
./target/release/glassd
```
```text
2026-12-18T03:51:47.751610Z  INFO glassd: glassd 0.1.0 (86034a2a8) socket=/run/user/1000/glass/track.sock
2026-12-18T03:51:47.751720Z  INFO glassd: camera selected device=/dev/video0 mode=YUYV 320x240 @ 30.00 fps (1/30)
Error: tracking needs an NV12 mode, got YUYV 320x240 @ 30.00 fps (1/30) (pass --mode WxH@fps:NV12, or --no-track)
```

Two problems: no NV12 mode exists on this camera, and the default pick (320x240, the smallest ≥ the
320x240 minimum) is a smaller frame than tracking has ever been measured at (always 640x480).

### Why convert to NV12 in glassd

Rejected: **teach `warp_nv12` a YUYV path.** The warp's fixed-point interior loop, the edge sampler
and every example/test are written against `Nv12`; a second sampler doubles the code to keep
bit-identical and touches the measured hot stage (Plan 05). A full-frame convert at 640x480 is
~460 KB of streaming byte shuffles — expected well under 0.5 ms on a 5950X, inside a 33 ms frame —
and keeps the tracker, the replay format and the clips unchanged. Rejected: **MJPEG** — a decode on
the hot path (README *Pixel formats*).

### Key Facts

| Fact | How confirmed |
|---|---|
| C615 formats: `YUYV` (640x480, 320x240, … @ 30 fps; 864x480+ slower) and `MJPG`, no NV12 | `v4l2-ctl -d /dev/video0 --list-formats-ext`, 2026-12-17 |
| glassd refuses non-NV12 modes when tracking | `crates/glassd/src/main.rs:253` |
| Camera loop builds `Nv12` from `Frame::uv`, which is `None` for YUYV | `crates/glassd/src/camera.rs` `run`; `crates/glass-capture/src/frame.rs:22-29` |
| YUYV byte order: Y0 Cb Y1 Cr per 2 pixels; `stride` ≥ 2·width | `frame.rs:28` comment; V4L2 spec |
| Default `Prefs` minimum is 320x240; `select_mode` picks the smallest area at the top rate | `crates/glass-capture/src/mode.rs:83-90,110-123` |
| `Pipeline::load` takes the frame size (intrinsics from `hfov_deg` + size) | `crates/glassd/src/main.rs:289` |
| Replay clips (`captures/*.glassrec`) are not on cosmo; gate step 6 replay parts cannot run here | `ls captures` → no such directory, 2026-12-17 |

## Step-by-Step Tasks

### T1: YUYV → NV12 converter

**File**: `crates/glass-capture/src/convert.rs` (new), `lib.rs`, `examples/yuyv_conv.rs` (new)

**What to do**: `pub fn yuyv_to_nv12(src: &[u8], src_stride: usize, w: usize, h: usize, dst: &mut [u8])`
writing packed NV12 (`stride = w`, Y then CbCr). Luma: even bytes copied. Chroma: 4:2:2 → 4:2:0 by
averaging the Cb/Cr of rows 2k and 2k+1 (rounded). Asserts even `w`/`h`, `src_stride ≥ 2w`, slice
lengths. `nv12_len(w, h)` helper. Example times 1000 conversions at 640x480.

**Verify**: `cargo test -p glass-capture convert` (pattern with distinct per-row chroma, a padded
stride); `cargo run --release -p glass-capture --example yuyv_conv` ×3 → per-frame µs; project gate 1–4.

**Expected observation**: < 500 µs per 640x480 frame. ≥ 1 ms would make a reason to fold the
conversion into the warp instead.

**Commit**: `[glass][P11][T1][capture] add YUYV → NV12 converter`

### T2: glassd tracks from YUYV

**File**: `crates/glassd/src/main.rs`, `crates/glassd/src/camera.rs`, `README.md`

**What to do**: tracking accepts `NV12 | YUYV`; with no `--mode` and tracking on, select with
`Prefs { min_width: 640, min_height: 480, .. }` (fallback to the default prefs if nothing qualifies).
In `camera::run`, when the negotiated fourcc is YUYV and tracking, allocate `nv12_len` bytes once,
convert each frame into it and hand `Nv12::packed` to `FrameLoop::handle`. The conversion time lands
in the existing `build` stage (DQBUF → packet built). README: formats + camera note.

**Verify**: `glassd` (no flags) logs `mode=YUYV 640x480 @ 30.00 fps`, the current SHA, no error;
`glass-cat --check --count 300` → `check: ok`, ~30 Hz, 0 gaps; glassd's `track us` log line shows
`faces > 0` with the user at the camera; `glassd --no-track` still selects 320x240 (unchanged); gate
step 5 (`--fake`). Gate step 6 replay: N/A on cosmo (no clips) — recorded, not skipped silently.

**Expected observation**: faces tracked every frame with someone in view; publish−capture p50 a few
ms (5950X, CPU EP). Refute: `faces = 0` with a face in view → conversion or colour is wrong (dump
the converted frame through `examples/track`).

**Commit**: `[glass][P11][T2][capture] glassd tracks from YUYV cameras at 640x480`

## Critical Files

| File | Change | Priority |
|---|---|---|
| `crates/glass-capture/src/convert.rs` | new converter + tests | P0 |
| `crates/glassd/src/camera.rs` | convert YUYV frames before `handle` | P0 |
| `crates/glassd/src/main.rs` | accept YUYV; tracking default mode ≥ 640x480 | P0 |
| `README.md` | formats, camera note | P1 |

## Open Questions / Risks

1. **C615 mirroring and FOV.** deferred — Plan 06 (T2 saw faces but checked no signs). Unknown whether frames are mirrored; `hfov_deg` default 70° vs the
   C615's ~60° horizontal (78° diagonal spec, unconfirmed). *Mitigation*: the user's live check
   reports left/right sign; FOV is Plan 06 (calibration) — a Follow-up row, not this plan.
2. **No replay clips on cosmo**, so gate step 6 latency/sign parts cannot run. *Settle*: record
   N/A in the tracker; re-recording on cosmo needs `glass-probe --record` from YUYV (Follow-up).
3. ~~**x86 defaults** (`--uclamp-min 1024`, `--pin-threads`) were tuned on the M2.~~ RESOLVED (T2):
   on cosmo both warn (EOPNOTSUPP; no P-cores found) and glassd runs on; compute is ~4 ms per frame.

## Verification Checklist

- [x] T1: `convert` tests pass; 640x480 conversion < 500 µs (3 runs, mean + spread in Evidence). — 4 passed; p50 mean 113.4 µs (112.4–115.1).
- [x] T2: `glassd` with no flags on cosmo selects YUYV 640x480 and publishes `check: ok` at ~30 Hz. — `check: ok`; 29.87 Hz with `--exposure locked`, 21.4 Hz under auto exposure (camera rate, not glassd: see tracker).
- [x] T2: with the user at the camera, glassd's log shows `faces` > 0. — faces 121/121 and 150/150 per window.
- [x] Findings harvested (Rule D): SERIES constraints, any pitfall. — SERIES cosmo constraint (plan commit); `distilled.md`: C615 entry + uclamp EOPNOTSUPP note; no multi-attempt bug, so no pitfall.
- [x] Plan + tracker moved to `completed/`, SERIES updated (Rule C).
