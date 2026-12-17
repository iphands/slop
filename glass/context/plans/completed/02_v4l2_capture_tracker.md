# Plan 02 — V4L2 webcam capture (fastest mode, drain-to-newest) — Tracker

## Overview

- Status: 100% complete (7/7 tasks)
- Start date: 2026-12-16
- Plan: `context/plans/completed/02_v4l2_capture.md`
- Evidence: `glass-probe` / `glass-cat --stats` output in `captures/probe_<date>_<variant>_<run>.txt` (gitignored). Camera: built-in `apple-isp` `/dev/video1` (NV12, 30 fps max). No ≥ 60 fps webcam available.

## Resume Instructions

1. Read `glass/CLAUDE.md`, slop `CLAUDE.md`, `context/plans/RULES.md` (in full), `02_v4l2_capture.md`, and `context/v4l2.md`.
2. Environment: Plan 01 done (workspace, `glassd`, `glass-cat`). Camera free (close other apps using `/dev/video1`). AC power, light background load for measurements (P1.5). `v4l2-ctl` is not installed — don't install it unasked.
3. Ordering: T1 → T2 → T3 → T4 (probe) → T5 (measurements need the probe) → T6 → T7. T3 can slip after T4 if controls block progress; note it.
4. Restore the system state after the session (P2.4): camera controls back to auto exposure, no stray `glassd`, CPU affinity experiments undone.
5. Commit per task as `[glass][P2][T<n>][<topic>] <summary>`, with **this tracker's row in the same commit**.

## Open Unknowns

- ~~Does `apple-isp` set `V4L2_BUF_FLAG_TIMESTAMP_MONOTONIC`, and is it SOE or EOF? (T2)~~ RESOLVED (T2): yes — flags 0x02001 = MAPPED\|TIMESTAMP_MONOTONIC, TSTAMP_SRC = EOF; DQBUF lag 0.05–0.10 ms after the timestamp.
- ~~Does `apple-isp` expose exposure/AE controls? (T3)~~ RESOLVED (T3): none — QUERYCTRL/QUERY_EXT_CTRL → ENOTTY, 0 controls (re-confirmed through glass-probe in T4).
- ~~Does it drop below 30 fps in dim light? (T5)~~ RESOLVED (T2, T4, T5): dark room → 15 fps; lit room (luma ~99) → 29.29–29.31 fps, never the nominal 30.00 in our runs.

## Progress

| # | Task | File / Module | Status | Notes |
|---|------|---------------|--------|-------|
| 1 | T1: Device discovery + mode selection | `crates/glass-capture/src/mode.rs` | done | 7 unit tests: apple-isp table → NV12 640x480@30 (landscape over portrait); UVC table → YUYV 320x240@60, MJPG 640x480@120 only with allow_mjpeg; GREY>NV12>YUYV at equal fps; exact fraction compare (29.97 < 30); empty → None; parse_mode. |
| 2 | T2: MMAP ring, drain-to-newest | `crates/glass-capture/src/{ring,frame}.rs` | done | Ring works on apple-isp: seq +1 every frame, drained 0, DQBUF lag 0.05–0.10 ms, TIMESTAMP_MONOTONIC + EOF. Expected ~33.3 ms deltas REFUTED in this light: AE drops to 15 fps (66.6 ms) after ~11 frames (y-mean 15, dark room) → T3/T5. 3 plane-layout tests + reduced() test. |
| 3 | T3: Exposure control | `crates/glass-capture/src/controls.rs` | done | apple-isp: QUERYCTRL + QUERY_EXT_CTRL → ENOTTY, 0 controls; apply_exposure(Locked) → Unsupported, exit 0. Recorded verbatim in v4l2.md. 5 plan_exposure unit tests (UVC clamp to period, lock keeps current, empty → Err). |
| 4 | T4: `glass-probe` | `tools/glass-probe` | done | Code + gate green (fmt, clippy 0, 108 tests). Lit room 2026-12-17 ~07:07 local: `--list` → NV12 640x480@30 selected; `--controls` → 0 controls, exit 0 (T3's finding re-run through the tool); 300 frames → actual NV12 640x480@30, 29.304 fps, interval mean 34.125 / std 0.208 / p99 34.193 ms, 0 gaps, 0 drained, DQBUF p50 88 µs / p99 1.27 ms; snapshot LOOKED AT: clear grayscale room + face (luma mean 98.6). Exit 1 = the G1 ±2 % check firing on a real 2.3 % shortfall (34.1 ms frames, AE at this light level), not a tool fault — T5 measures it properly. Earlier blocker (dark room) gone. |
| 5 | T5: Measure built-in camera | tracker Evidence, `context/v4l2.md` | done | Environment: AC online, load 0.47, no other camera user. Normal light, auto exposure (no lock possible): 3 × 900 frames → 29.291–29.307 fps, interval 34.12–34.14 ms (std 0.13–0.17), 0 gaps, 0 drained, DQBUF p50 92–98 µs, p99 451–606 µs. Same pinned to P-cores (`taskset -c 4-7`): 29.291 fps ×3, DQBUF p50 66–73 / **p99 70–80 µs**. Dim variant = the 3 dark-room runs (15.26 fps). **Expected observation REFUTED:** < 29.4 fps in normal light → G1 fails on this camera by 2.4 % (recorded, pass condition not tuned). Locked variant skipped: no controls (T3). |
| 6 | T6: `glassd` camera mode | `crates/glassd/src/camera.rs` | done | glassd --device auto|path, --mode, --exposure, --buffers, --cpu (pin logged). 3 runs (dark room, 15 Hz): glass-cat check ok, 0 gaps, flags 0, publish−capture p99 0.83/0.80/0.11 ms (< 3 ms: CONFIRMS); spread 0.7 ms > 0.5 ms noise band (driver→DQBUF wakeup tail). Banner a88278a-dirty. ENODEV path not live-tested (built-in camera). |
| 7 | T7: Docs + harvest | `README.md`, `context/` | done | README *Platforms*: measured camera line (29.29 lit / 15 dark, mirrored, no controls) + the P-core pinning numbers; *Building and running* already had the real commands (Plan 03 T8). GOALS G1 annotated: fails on the built-in camera (−2.4 %). v4l2.md: T5 TODO resolved; the colorspace TODO stays, named in Follow-ups. distilled.md: v4l 0.14 Stream limitation [SOURCE stream.rs:190–202, mmap/mod.rs:1] + apple-isp facts. pitfalls.md: the mirroring mistake (stills vs live). Gate 1–3 pass (108 tests). |

**Status values**: `pending` | `in-progress` | `done` | `blocked` | `skipped` | `invalid` —
the last three always carry a reason in the row's Notes cell.

## Evidence

| Date | What ran (command / build / input) | Result | Runs | Spread / notes |
|------|------------------------------------|--------|------|----------------|
| 2026-12-16 | VIDIOC_ENUM_FRAMEINTERVALS probe (scratch python, `/dev/video1`, NV12) | 30 fps only, all sizes | 1 | enumeration is deterministic |
| 2026-12-16 ~23:55 local, room dark | `target/release/examples/smoke /dev/video1 150` (NV12 640x480 req 1/30, 3 bufs, auto exposure) | frames 1–11: Δt 31.1–34.2 ms; frame 11 onward: Δt 66.6 ms (15 fps) for 139/150; seq +1 always; drained 0; DQBUF lag 0.05–0.10 ms; y-mean 15/255 | 3 (2× 90 frames, 1× 150) | same switch every run; dim-light AE behaviour, not a ring bug |
| 2026-12-17 ~00:00 local, room dark | `glass-probe /dev/video1 --frames 300` (+ --snapshot on run 1) → captures/probe_2026-12-17_apple-isp_640x480_{1,2,3}.txt | 15.264 fps (all 3); interval mean 65.512 ms std 5.99 ms p99 66.69 ms; 0 gaps; 0 drained; DQBUF lat p50 85–101 µs, p99 113–856 µs; exit 1 (G1 FAIL) | 3 | fps identical across runs; DQBUF p99 varies 113–856 µs (scheduling noise) |
| 2026-12-17 ~00:00 local | snapshot PGM (luma min 12 max 21 mean 15.7) vs `ffmpeg -f v4l2 -input_format nv12 -video_size 640x480` frame 60 | both black: no scene structure; ffmpeg gray mean 0.2/255 (full-range, i.e. Y≈16) | 1 each | camera sees no light — environment, not a frame-path bug |
| 2026-12-17 ~00:04 local, room dark (AE 15 fps) | `glassd --device /dev/video1` + `glass-cat --count 300 --check --stats --quiet` ×3 → captures/glass{d,cat}_2026-12-17_camera_{1,2,3}.* | rate 15.00 Hz, 0 gaps, 0 decode errors; capture→publish p50 89/96/96 µs, p99 829/805/114 µs, max 1.62/1.45/0.14 ms; publish→recv p50 46–48 µs, p99 120–387 µs; glassd stages p50: dqbuf 86–93 µs, build 0.8 µs, publish 14–20 µs | 3 | p99 spread 0.7 ms is the dqbuf (driver→DQBUF return) tail; build/publish stable |
| 2026-12-17 ~07:07 local, room lit (luma mean 98.6) | `glass-probe /dev/video1 --frames 300 --snapshot captures/probe_2026-12-17_apple-isp_640x480.pgm` → `captures/probe_2026-12-17_lit_t4.txt` | 29.304 fps; interval mean 34.125 ms std 0.208 p99 34.193 max 34.413; 0 gaps; 0 drained; DQBUF lat p50 87.7 µs p99 1268.9 µs; G1 FAIL (exit 1) | 1 (T4 Verify; T5 runs ×3) | steady 34.1 ms frames: exposure slightly over the 33.3 ms period? |
| 2026-12-17 ~07:10 local, room lit, AC, load 0.47 | `glass-probe /dev/video1 --frames 900` ×3 → `captures/probe_2026-12-17_lit-auto_{1,2,3}.txt` | 29.307 / 29.291 / 29.291 fps; interval mean 34.122–34.140 ms, std 0.126–0.170, p99 34.188–34.196, max ≤ 34.418; 0 gaps; 0 drained; DQBUF p50 92.4–98.4 µs, p99 451–606 µs; G1 FAIL ×3 | 3 | fps spread 0.016 (within noise); DQBUF p99 spread 155 µs |
| 2026-12-17 ~07:12 local, same conditions | `taskset -c 4-7 glass-probe /dev/video1 --frames 900` ×3 → `captures/probe_2026-12-17_lit-auto-pcores_{1,2,3}.txt` | 29.291 fps ×3; interval 34.140 ms std 0.125–0.126; 0 gaps; 0 drained; DQBUF p50 66.0–72.5 µs, p99 69.8–80.1 µs | 3 | P-cores remove the DQBUF tail (p99 ~0.5 ms → ~75 µs) |
| 2026-12-17 ~07:30 local (close gate step 6) | user's running `glassd --mirrored false` (tracking, unpinned; code identical to HEAD 732166d — no code commits since 821bf08; startup SHA not readable) + `glass-cat --count 1000 --check --stats --quiet` ×3 → `captures/glasscat_2026-12-17_close02_userd_{1,2,3}.txt` | check ok ×3: 1000 packets, 0 seq gaps, 0 decode errors; 29.28 Hz; cam_fps 29.28–29.29; capture→publish p50 17.38–17.50 ms, p99 18.78–19.82 ms, max 23.9–34.2 ms | 3 | includes tracking on efficiency cores (Plan 04 T8 finding); a capture-only `--no-track` run was impossible: camera busy (EBUSY) with the user's daemon |

## Notes / Deviations
- **T2 Expected observation refuted as written (Rule E):** the plan expected ~33.3 ms deltas. In a dark room (y-mean 15/255) apple-isp delivers 30 fps for ~11 frames, then 15 fps — auto exposure lengthening past the 33 ms frame period, the hazard `context/v4l2.md` predicted. The ring itself is correct (no gaps, no drains, monotonic timestamps). Whether exposure can be locked is T3; daylight vs dim numbers are T5.
- T2: apple-isp reports the negotiated interval as **256/7680** (= 1/30); comparing `(n, d)` tuples flagged a bogus "driver adjusted the mode". `Mode::reduced()` normalises before comparing.
- **T3 Verify deviation:** the Verify names `glass-probe --controls`, which T4 builds; T3 was verified with `examples/controls.rs` (same `list_controls` + `apply_exposure` calls). T4 re-runs it through glass-probe.
- **T3 finding:** apple-isp exposes **no** V4L2 controls (ENOTTY), so the dim-light 30→15 fps drop seen in T2 cannot be fixed by locking exposure on this camera. The code path is still right for UVC cameras (unit-tested, not live-tested — no UVC camera here).
- **T4 blocked (environment):** at ~midnight the room is dark enough that the camera returns video black (Y≈16) — confirmed by an independent ffmpeg capture — so AE runs at 15 fps and the snapshot has nothing to look at. Unblock: light the room (or daylight), rerun the T4 Verify, LOOK at the PGM. T5 needs the same.
- **T6:** the publish−capture tail is entirely the driver-timestamp → DQBUF-return stage (glassd log: dqbuf p99 0.75–1.6 ms while build p99 ≤ 1.4 µs, publish p99 ≤ 66 µs). Candidates: wakeup latency on an idle little core vs `--cpu` pinning to a P-core — untested; fold into T5 once there is light. Device-unplug (ENODEV/HUP) exit is code-reviewed only.
- **Docs moved ahead (2026-12-17, Plan 03 T8):** README *Building and running* already lists the real `glass-probe` / `glassd --device` commands and the layout marks glass-capture/glass-probe as built (so the README stays true). Plan 02 T7 still owns: the measured-camera *Platforms* line, v4l2.md `[TODO]` resolution, and the distilled.md harvest.
- **T5 (2026-12-17):** the plan's 'Confirms if ~30.0 fps ±2 % in normal light' is **refuted**: a moderately lit room (luma mean ~99) gives a steady 29.29–29.31 fps (34.14 ms frames) — light lifts the dark-room 15 fps but not to 30. Whether brighter light reaches 30.0 is untested; with no V4L2 controls there is no other lever. G1 (fps within 2 % of the mode's nominal) therefore **fails on the built-in camera** — T7 annotates GOALS/README rather than tuning the check. Deviations: no 'locked' variant (no controls, T3); the dim variant reuses the 3 dark-room runs of 2026-12-17 ~00:00 (300 frames each, not 900). Added variant: P-core pinning. **Resolves T6's open tail:** the ~0.5–1.6 ms DQBUF p99 is wakeup on an efficiency core; pinned to P-cores it is 70–80 µs (Plan 04 T8 saw the same E-core effect on inference).

## Follow-ups

| Follow-up | Why | Lands in |
|-----------|-----|----------|
| Verify ≥ 60 fps mode selection, drain behaviour **and UVC exposure lock** (`plan_exposure`, unit-tested only) on a real fast UVC webcam | built-in camera max is 30 fps and has no controls; no fast webcam available (2026-12-16) | later plan / x86 box |
| Live-test camera unplug: glassd should exit on ENODEV/HUP | code-reviewed only (T6); the built-in camera cannot be unplugged | whenever a USB camera is used |
| Counting allocator to assert zero allocations in the hot loop | GOALS engineering goal; inspection only in this plan | done in Plan 04 T8 (`examples/alloc_check`: glassd's loop allocates nothing; ort's `run` does, 8 per model run) |
| Confirm apple-isp's colorspace field (BT.601 limited assumed; luma 17–237 observed) — the one `[TODO]` left in `v4l2.md` | not read from `VIDIOC_G_FMT`'s `colorspace`/`quantization` yet | a later capture/calibration plan |
| Does brighter light reach the nominal 30.00 fps? | lit room gave 29.29 fps; no exposure control | next time the camera is used in daylight |
