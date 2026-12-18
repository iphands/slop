<!-- hands-plan:v1 2026-12-16 -->
# glass — Plan Series

Dependency chain and status of every plan. **Read this before creating a plan. Update it whenever
a plan is added, starts, completes, or is abandoned** — in the same commit as that change.

Plan status: `pending` | `in-progress` | `blocked` | `done` | `abandoned`.
Plans further out are intentionally light: an untouched pending plan is a **hypothesis, not a
contract** — re-read and revise it before starting (RULES.md Rule C).

**Next free plan number: `16`.** <!-- hp:next-free -->

> **North star (user directive, 2026-12-16):** With an ordinary webcam, a person moving their head in front of the screen sees a 3D scene through it as if through a window — tracked in 6DoF (head + eyes), streamed over a local Unix socket with capture→publish p99 < 8 ms (M2) / < 5 ms (x86 + NVIDIA), consumed by an example wgpu scene first and other 3D programs (an N64 emulator, injected renderers) later. See `GOALS.md`. <!-- hp:north-star -->
>
> **Ordering principle:** Unblock clients first (protocol + `glassd --fake`), then capture, then tracking, then the example scene; measure before optimizing.

## Currently Active <!-- hp:active -->

<!-- One line per in-progress plan, in the order they should be worked:
     - **Plan NN** — <title>: in progress, X/Y tasks done; next TN (<short title>).
     When nothing is in progress: "None in progress — next up: Plan NN (`/hands-plan resume NN`)." -->

- **Plan 09** — Clock floor vs power: in progress, 1/4 tasks done; T1 done (`tools/smc_power.py`; glassd at 30 fps adds ~5.8 W system power over idle); next T2 (the matrix — tell the user first, laptop idle). Then Plan 06.
- **Plan 12** — Glass-to-glass latency on cosmo: in progress, 0/2 tasks done; T1 tools landed, first (windowed) run too faint; next a fullscreen / camera-at-TV run with the user.
- **Plan 15** — No clients: no tracking, then no camera: in progress, 3/4 tasks done; tracking stops without clients, the camera closes after 30 s and reopens on connect; user's live check done; next T4 (latency runs with the user's go-ahead, then close).
- **Plan 10** — On-screen console in glass-window: in progress, 2/4 tasks done; T3 + T4 (stats line upper-left) code landed and captured; both wait on the user's live key check (keys incl. `S`).

## Plans <!-- hp:plans -->

Keep **Notes** to ~25 words — the detail lives in the plan's tracker.

| Plan | Title | Depends on | Status | Notes |
|------|-------|-----------|--------|-------|
| 01 | Workspace, packet protocol and Unix-socket IPC | — | done | Done 2026-12-16: packet v1, glassd --fake, glass-cat, Rust + C clients; gate 1–5 green; 278-pkt stall buffer, p50 ~30 µs. |
| 02 | V4L2 webcam capture (fastest mode, drain-to-newest) | 01 | done | Done 2026-12-17: own MMAP drain-to-newest ring, glass-probe, glassd camera mode; apple-isp 29.29 fps lit (G1 −2.4 %), unmirrored, no controls. |
| 03 | Demo client: a window into a lit 3D box room | 01 | done | Done 2026-12-17: wgpu/Kooima lit room, 60 Hz steady (CPU 0.09 ms/frame), ruler-checked screen size; X11 toggle crash fixed; Wayland preferred. |
| 04 | Face, eye and 6DoF head tracking in glassd | 01, 02 | done | Done 2026-12-17: live FE tracking, all axis signs verified; G2 refuted on M2 (p50 9.1–9.4 ms pinned: landmarks at schedutil clocks); jitter inconclusive. |
| 05 | Inference performance on the M2 (meet G2) | 04, 08 | done | Done 2026-12-17: **G2 met** on replay, p50 3.23 / p99 3.74 ms (was 9.1–9.4): uclamp floor, one P-core per ORT thread, PRelu rewritten at load (exact, model 5.7 → 2.8 ms). tract slower; XNNPACK skipped. |
| 06 | Calibration: intrinsics, face scale, accuracy, static-target jitter | 04 | pending | FOV/intrinsics, face scale, depth/lateral accuracy, G3 static-target jitter (Plan 04 Follow-ups). Baseline: 2026-12-17 tape check in distilled.md (range ±6.5 %, angle ≤ 3°). |
| 07 | Debug world view: dummy user + laptop, view switching and PiP in glass-window | 03, 04 | done | Done 2026-12-17: world view (dummy, laptop with live view, frustum, webcam cone) + PiP via 1/2/P/Tab; user-confirmed live; real path unchanged, world/pip +0.05 ms, 60 Hz. |
| 08 | Recorded-frame replay source: tracking tests without a human at the camera | 02, 04 | done | Done 2026-12-17: `glass-probe --record` clips (still 90 s, moves 60 s), `glassd --replay --replay-fps N`; replay p50 within 0.15 ms of live; gate step 6 human-free. |
| 09 | Clock floor vs power: is `uclamp.min` 1024 still worth it after the PRelu rewrite? | 05, 08 | in-progress | Latency + SMC power for `--uclamp-min` 0/512/768/1024 on replay; keep or lower glassd's default (user decides). |
| 10 | On-screen console in glass-window: key feedback + key help | 03, 07 | in-progress | 8x8 bitmap-font overlay lower-left: each key echoes its new state; H lists the keys; T4 adds an always-on stats line upper-left. User request 2026-12-17. |
| 11 | Track from YUYV webcams (cosmo + Logitech C615) | 02, 04 | done | Done 2026-12-17: YUYV → NV12 (0.11 ms) in glassd; tracking default ≥ 640x480; C615 tracks, 29.9 fps with `--exposure locked`; capture→DQBUF ~32 ms (follow-up). |
| 12 | Glass-to-glass latency on cosmo: measure it, then cut it | 10, 11 | in-progress | Screen-flash → camera test (window flash, probe luma log, g2g.py); matrix: mode, exposure, TV game mode. User request 2026-12-17. |
| 13 | Turn gain: stop head swivels reading as sideways moves | 03, 04, 08 | done | Done 2026-12-18: `turn_gain` in glass-window, default 0.4 (user, live): a 25–30° turn moves the eye ~19 mm, was ~50 (~2 at 0); real moves kept. Glances not damped. |
| 14 | glassd corrects the data; clients choose corrected, or corrected + raw | 01, 04, 08, 13 | done | Done 2026-12-18: turn and z gain in glassd (both default 0.5, user, live), inherited by an un-rebuilt benilla-plus client; raw block on request; live settings; latency within noise. |
| 15 | No clients: no tracking, then no camera | 02, 04, 08, 14 | in-progress | glassd tracks only for clients; closes the camera after 30 s without one, reopens on connect (~1.2 s). Today: 99 % of a core with none. User request 2026-12-18. |

## Dependency Chain
```text
01_workspace_protocol_ipc
    ├── 02_v4l2_capture
    │     └── 04_face_tracking
    │           ├── 05_inference_perf_m2   (done; ran on 08's replay)
    │           └── 06_calibration         (pending)
    └── 03_window_demo_scene
          └── 07_world_debug_view   (also needs 04)

02 + 04 ── 08_replay_source   (done; Plan 05 T4/T9 run on its replay)
05 + 08 ── 09_clock_floor_power   (pending)
03 + 07 ── 10_window_console
02 + 04 ── 11_yuyv_tracking
10 + 11 ── 12_glass_to_glass_latency
03 + 04 + 08 ── 13_turn_gain
01 + 13 ── 14_corrected_and_raw
02 + 04 + 08 + 14 ── 15_idle_without_clients   (in progress)
```

## Milestones
- After **01**: `glassd --fake` → `glass-cat --check` and the C example both read packets; gate steps 1–5 green.
- After **02**: `glassd --device auto` publishes capture-timestamped packets; capture→publish latency measured.
- After **03** (MVP): the demo scene reads as a window, driven by `--fake` or the mouse.
- After **04**: `glassd` publishes `FACE|EYES` packets from the real camera; `glass-window` follows a real head; G2 latency measured on the M2.
- After **05**: on the M2, `glassd` (defaults) publishes at capture→publish p50 3.23 / p99 3.74 ms over 10 000 replayed frames (G2 met).
- After **07**: `glass-window --view world|pip` shows a dummy user + laptop matching the real head's motion on every axis; keys 1/2/P/Tab switch views live.
- After **11**: on cosmo, `glassd` with no flags tracks from the C615 (YUYV 640x480); `glass-cat --check` ok.
- After **13**: turning the head in front of `glass-window` slides the scene 40 % as much as a true window; `,` / `.` or `--turn-gain` change it.
- After **14**: every client gets the corrected eye from glassd with no change of its own; `glass-cat --raw` shows the uncorrected one; `glass-cat --set` or the window's keys change the gains for all (defaults 0.5).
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

- **Second dev box: cosmo (x86_64, Ryzen 9 5950X, 32 threads, NVIDIA RTX PRO 6000 + RTX 4060; 2026-12-17).** Camera: Logitech C615 on `/dev/video0` (uvcvideo), **YUYV + MJPG only, no NV12** (`v4l2-ctl --list-formats-ext`); `v4l2-ctl` is installed here. No `models/` or `captures/` clips yet.
- **Dev box is an M2 Air (aarch64, Asahi, 8 cores).** x86_64 and the NVIDIA EPs (`cuda`, `tensorrt`) cannot be built or measured here; tasks that need them are `blocked` until run on the x86 + NVIDIA box.
- **Camera on the dev box:** `/dev/video1` = `apple-isp`, NV12 only, smallest mode 640x480 (`ffmpeg -f v4l2 -list_formats all`, 2026-12-16). `/dev/video0` is not a capture device.
- **`v4l2-ctl` is not installed** (on the M2); use `ffmpeg -f v4l2 -list_formats all -i /dev/videoN` or `glass-probe`. Never install tools unasked.
- **No system `onnxruntime` package** on the dev box (2026-12-16). Settled (Plan 04 T1): `ort`'s `download-binaries` fetches a static ORT 1.31 CPU build **at build time** from `cdn.pyke.io` into `~/.cache/ort.pyke.io` (114 MB) — the first build needs network; offline route `ORT_LIB_LOCATION`.
- **No OpenSSL headers** on the dev box: crates needing `openssl-sys` fail to build; `ort` uses `tls-rustls`.
- **Model weights are never committed** (`tools/fetch_models.sh` + sha256 pins).

---

Completed plans move to `completed/`, abandoned ones to `abandoned/` (RULES.md Rule C). When this
file passes ~30 KB, move the narrative of fully closed series to `completed/SERIES_ARCHIVE.md` and
leave one summary row per series here.
