<!-- hands-plan:v1 2026-12-16 -->
# glass — Plan Series

Dependency chain and status of every plan. **Read this before creating a plan. Update it whenever
a plan is added, starts, completes, or is abandoned** — in the same commit as that change.

Plan status: `pending` | `in-progress` | `blocked` | `done` | `abandoned`.
Plans further out are intentionally light: an untouched pending plan is a **hypothesis, not a
contract** — re-read and revise it before starting (RULES.md Rule C).

**Next free plan number: `09`.** <!-- hp:next-free -->

> **North star (user directive, 2026-12-16):** With an ordinary webcam, a person moving their head in front of the screen sees a 3D scene through it as if through a window — tracked in 6DoF (head + eyes), streamed over a local Unix socket with capture→publish p99 < 8 ms (M2) / < 5 ms (x86 + NVIDIA), consumed by an example wgpu scene first and other 3D programs (an N64 emulator, injected renderers) later. See `GOALS.md`. <!-- hp:north-star -->
>
> **Ordering principle:** Unblock clients first (protocol + `glassd --fake`), then capture, then tracking, then the example scene; measure before optimizing.

## Currently Active <!-- hp:active -->

<!-- One line per in-progress plan, in the order they should be worked:
     - **Plan NN** — <title>: in progress, X/Y tasks done; next TN (<short title>).
     When nothing is in progress: "None in progress — next up: Plan NN (`/hands-plan resume NN`)." -->

- **Plan 05** — Inference performance on the M2 (meet G2): in progress, 11/12 tasks done (T6 blocked on the user; everything else done); **G2 met on replay (T9: p50 3.23 / p99 3.74 ms over 10 000 frames)**; T4 found the p99 breaker (2.2× slow mode when the main thread shares a P-core with a landmark worker); T11 done (clip ≈ single frame; slow mode reproduces in `lm_timing` at 30 fps pacing); T12 done (pinned by default: replay p99 6.6 ms, under G2's 8 ms on replay; p50 6.1 ms still over 5; T9 gives the verdict); T5 done (PRelu is ~64 % of the landmark model, convs ~34 %); T7 done (tract 1.6–2.4× slower, stays off); T8 done (PRelu rewrite halves the landmark model, exact); T9 done (rewrite at load, default on); T10 done; **left: the user's call on T6 (build XNNPACK, or skip it since G2 is met), then close**; ask the user before every measurement, `balanced` first.

## Plans <!-- hp:plans -->

Keep **Notes** to ~25 words — the detail lives in the plan's tracker.

| Plan | Title | Depends on | Status | Notes |
|------|-------|-----------|--------|-------|
| 01 | Workspace, packet protocol and Unix-socket IPC | — | done | Done 2026-12-16: packet v1, glassd --fake, glass-cat, Rust + C clients; gate 1–5 green; 278-pkt stall buffer, p50 ~30 µs. |
| 02 | V4L2 webcam capture (fastest mode, drain-to-newest) | 01 | done | Done 2026-12-17: own MMAP drain-to-newest ring, glass-probe, glassd camera mode; apple-isp 29.29 fps lit (G1 −2.4 %), unmirrored, no controls. |
| 03 | Demo client: a window into a lit 3D box room | 01 | done | Done 2026-12-17: wgpu/Kooima lit room, 60 Hz steady (CPU 0.09 ms/frame), ruler-checked screen size; X11 toggle crash fixed; Wayland preferred. |
| 04 | Face, eye and 6DoF head tracking in glassd | 01, 02 | done | Done 2026-12-17: live FE tracking, all axis signs verified; G2 refuted on M2 (p50 9.1–9.4 ms pinned: landmarks at schedutil clocks); jitter inconclusive. |
| 05 | Inference performance on the M2 (meet G2) | 04, 08 | in-progress | Wave 1: uclamp.min (probe: 9.1 → 5.6 ms, unprivileged) + P-core placement; Wave 2: per-op profile, XNNPACK source build, tract, model rewrites. |
| 06 | Calibration: intrinsics, face scale, accuracy, static-target jitter | 04 | pending | FOV/intrinsics, face scale, depth/lateral accuracy, G3 static-target jitter (Plan 04 Follow-ups). Baseline: 2026-12-17 tape check in distilled.md (range ±6.5 %, angle ≤ 3°). |
| 07 | Debug world view: dummy user + laptop, view switching and PiP in glass-window | 03, 04 | done | Done 2026-12-17: world view (dummy, laptop with live view, frustum, webcam cone) + PiP via 1/2/P/Tab; user-confirmed live; real path unchanged, world/pip +0.05 ms, 60 Hz. |
| 08 | Recorded-frame replay source: tracking tests without a human at the camera | 02, 04 | done | Done 2026-12-17: `glass-probe --record` clips (still 90 s, moves 60 s), `glassd --replay --replay-fps N`; replay p50 within 0.15 ms of live; gate step 6 human-free. |

## Dependency Chain
```text
01_workspace_protocol_ipc
    ├── 02_v4l2_capture
    │     └── 04_face_tracking
    │           ├── 05_inference_perf_m2   (in progress; T4/T9 need 08)
    │           └── 06_calibration         (pending)
    └── 03_window_demo_scene
          └── 07_world_debug_view   (also needs 04)

02 + 04 ── 08_replay_source   (done; Plan 05 T4/T9 run on its replay)
```

## Milestones
- After **01**: `glassd --fake` → `glass-cat --check` and the C example both read packets; gate steps 1–5 green.
- After **02**: `glassd --device auto` publishes capture-timestamped packets; capture→publish latency measured.
- After **03** (MVP): the demo scene reads as a window, driven by `--fake` or the mouse.
- After **04**: `glassd` publishes `FACE|EYES` packets from the real camera; `glass-window` follows a real head; G2 latency measured on the M2.
- After **07**: `glass-window --view world|pip` shows a dummy user + laptop matching the real head's motion on every axis; keys 1/2/P/Tab switch views live.
- After **08**: `glassd --replay <clip> --replay-fps 30|60|120` tracks a recorded face with no one at the camera; `tools/replay_signs.py` checks every axis sign.

## Execution Order
1. Plan 01 first (everything depends on it).
2. Plans 02 and 03 may run in parallel after 01 (no shared files besides workspace `Cargo.toml` members/deps — sequence those edits).
3. Plan 04 after 02's code (done; only 02's live measurements remain). It may run alongside 03's blocked human checks; it touches `glassd` and `glass-probe`, which 02 T7 documents — sequence README edits.

<!-- Add these sections when they earn their place:

## Dependency Chain
```text
01_foundation
    ├── 02_feature_a
    │     └── 04_feature_c
    └── 03_feature_b
```

## Milestones
- After **01**: <an observable capability, phrased so it can be checked>.

## Execution Order
1. <which plans, in what order, and what may run in parallel>

## Backlog Rationale
- **NN — Title.** Why it exists and what it is blocked on, so whoever picks it up starts with context.
-->

## Backlog Rationale

From the approved design (2026-12-16; README *Roadmap*). These are not numbered yet; each becomes
a plan via `/hands-plan new` and takes the next free number then.
- *(Workspace + protocol + IPC → Plan 01; Capture → Plan 02.)*
- *(Tracking → Plan 04, arm64 CPU EP. The x86 `cuda`/`tensorrt` part waits for the x86 box.)*
- *(Example client → Plan 03.)*
- **Calibration.** `glass.toml` screen geometry, FOV-default intrinsics, IPD depth sanity check.
- **Later (roadmap only):** shm seqlock transport, N64 emulator hook, LD_PRELOAD / OpenXR-layer
  injection, stereo output, multi-camera.

## Abandoned / Superseded <!-- hp:abandoned -->

| Plan | Reason | Superseded by | Date |
|------|--------|---------------|------|

*(Record the reason. A plan dropped without one gets re-attempted six months later by someone who
doesn't know it failed.)*

## Standing Constraints <!-- hp:constraints -->

- **Dev box is an M2 Air (aarch64, Asahi, 8 cores).** x86_64 and the NVIDIA EPs (`cuda`, `tensorrt`) cannot be built or measured here; tasks that need them are `blocked` until run on the x86 + NVIDIA box.
- **Camera on the dev box:** `/dev/video1` = `apple-isp`, NV12 only, smallest mode 640x480 (`ffmpeg -f v4l2 -list_formats all`, 2026-12-16). `/dev/video0` is not a capture device.
- **`v4l2-ctl` is not installed**; use `ffmpeg -f v4l2 -list_formats all -i /dev/videoN` or `glass-probe`. Never install tools unasked.
- **No system `onnxruntime` package** on the dev box (2026-12-16). Settled (Plan 04 T1): `ort`'s `download-binaries` fetches a static ORT 1.31 CPU build **at build time** from `cdn.pyke.io` into `~/.cache/ort.pyke.io` (114 MB) — the first build needs network; offline route `ORT_LIB_LOCATION`.
- **No OpenSSL headers** on the dev box: crates needing `openssl-sys` fail to build; `ort` uses `tls-rustls`.
- **Model weights are never committed** (`tools/fetch_models.sh` + sha256 pins).

---

Completed plans move to `completed/`, abandoned ones to `abandoned/` (RULES.md Rule C). When this
file passes ~30 KB, move the narrative of fully closed series to `completed/SERIES_ARCHIVE.md` and
leave one summary row per series here.
