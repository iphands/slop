# Plan 15 — No clients: no tracking, then no camera — Tracker

## Overview

- Status: 100% complete (4/4 tasks)
- Start date: 2026-12-18 (T2 first: it needs no camera)
- Plan: `context/plans/completed/15_idle_without_clients.md`
- Evidence: this file; raw output in `captures/p15_*` (gitignored). Dev box M2 Air, `apple-isp` on `/dev/video1`.

## Resume Instructions

1. Read `CLAUDE.md` and `../CLAUDE.md`, `context/plans/RULES.md` (in full), then `15_idle_without_clients.md`.
2. Environment: T2 needs only the recorded clips. T1 and T3 need the camera **free**: the user often runs
   their own `target/release/glassd`; ask them to stop it, never stop it yourself. Use a private
   `GLASS_SOCKET`. Nobody needs to sit at the camera.
3. Ordering: T1 → T2 → T3 → T4. T2 may go first if the camera is not free; T3 needs both. T4's latency
   runs are a benchmark: ask first.
4. Stop only the processes you started; nothing else needs restoring.
5. Commit per task as `[glass][P15][T<n>][<topic>] <summary>`, with **this tracker's row in the same commit**.

## Open Unknowns

- ~~Does `apple-isp` reopen reliably in one process, and how long does closing take?~~ RESOLVED (T1): 11 of 11; 50–53 ms.
- ~~What does opening a busy camera return?~~ RESOLVED (T1): `EBUSY`.
- ~~Do ORT's workers go quiet with no model runs?~~ RESOLVED (T2): yes, 0.0–0.1 % of a core for the whole process.

## Progress

| # | Task | File / Module | Status | Notes |
|---|------|---------------|--------|-------|
| 1 | T1: Measure opening, closing and a busy camera | `crates/glass-capture/examples/reopen.rs` | done | 11 of 11 reopen; the 1.13 s is all `STREAMON`, so only a running stream is warm. T3 as planned. |
| 2 | T2: No clients, no maths | `crates/glassd/src/{camera,replay}.rs`, `crates/glass-track/src/pipeline.rs`, `crates/glassd/src/server.rs` | done | `FrameLoop::wanted`, `Pipeline::reset`, `Server::wait_client` (came forward from T3: replay waits with it). The camera loop has the same gate; not yet run on a live camera (T3). |
| 3 | T3: Close the camera after the grace period, wake on a client | `crates/glassd/src/{camera,server,main}.rs`, `crates/glass-track/src/config.rs` | done | Wait → open → stream → close in `camera::run`; `--idle-close-s` / `[camera] idle_close_s`, default 30; busy camera retried. A connection must last 20 ms to open the camera. |
| 4 | T4: Latency unchanged, live check, close | `GOALS.md`, `context/` | done | GOALS G7, `distilled.md`, gate step 6; the user's live check ("Live test works great!!"); latency within noise. |

**Status values**: `pending` | `in-progress` | `done` | `blocked` | `skipped` | `invalid` —
the last three always carry a reason in the row's Notes cell.

## Evidence

| Date | What ran (command / build / input) | Result | Runs | Spread / notes |
|------|------------------------------------|--------|------|----------------|
| 2026-12-18 | Baseline: the user's `./target/release/glassd` (an earlier Plan 14 build, camera, defaults), no clients (`ss -xa`: only the listener); `ps` over its 7:49 life, `top -H` over 5 s | **99.0 % of a core**; per thread: three at 27.2–27.4 %, hot thread 9.8 % | 1 | the user's own process, only observed |
| 2026-12-18 | Camera open time, mined from the 2026-12-17 logs in `captures/` | 1.124–1.127 s | 16 starts | 3 ms |
| 2026-12-18 | T2: project gate steps 1–4; step 5 in both modes on the release build | exit 0, 0 failed; 120 packets ok, 60 ok from C | 1 | |
| 2026-12-18 | T2: `glassd --replay <still clip> --replay-fps 29.29` (release, d027bcf + T2), CPU from `/proc/<pid>/stat` → `captures/p15_t2_2026-12-18/` | no client yet: **0.00 %** of a core; one `glass-cat`: 89.2–89.9 %; after it left: **0.00–0.10 %** | 3 × 10 s each | resolution 0.1 % (10 ms ticks). SIGTERM while paused: exit 0 in 17 ms, socket gone |
| 2026-12-18 | T2: reconnect after `tracking paused`, same clip → `reconnect_glassd.log` | detector ran once (2.9 ms) in the next 5 s window, 148/148 faces, 0 gaps; tracking 26 ms after the pause | 1 | a client that connects before the old one's leaving is noticed causes no pause at all, as intended |
| 2026-12-18 | T2: moves clip at 120 fps, `tools/replay_signs.py` | `signs: ok`, exit 0: left −136.1, right +187.9, up +105.1, down −87.6, near −173.1, far +171.7 mm | 1 | near/far are half of Plan 14's: `z_gain` now defaults to 0.5 |
| 2026-12-18 | T1: `reopen 10` on `/dev/video1`, NV12 640x480, release (b5d18f9 + T1) → `captures/p15_t1_2026-12-18/reopen.txt` | open 1123.8–1129.9 ms, first frame +41.8–42.3 ms, close 49.6–53.4 ms, 0 gaps, luma 16 → 73–75 (frame 1 → 30). Second open while streaming: `EBUSY`, the first went on | 10 + 1 cycles | `STREAMON` alone 1124.8 / 1127.8 / 1132.5 ms; no kernel message |
| 2026-12-18 | T3: project gate steps 1–4; step 5 in both modes on the release build | exit 0, 0 failed | 1 | |
| 2026-12-18 | T3: live camera, defaults (b1926b5 + T3, release) → `captures/p15_t3_2026-12-18/default.log` | camera fds 0 at start, 1 in grace, 0 after; log: paused 22:31:01.637, closed 22:31:31.653 (**30.0 s**). CPU: asleep **0.00 %**, grace **0.12 %**, asleep again 0.00 %. `glass-cat --check --count 300`: ok, 29.31 Hz, 0 gaps | CPU 3 × 8–10 s each | capture→publish p50 3.16, p99 4.09 ms (1 run, nobody asked to sit there) |
| 2026-12-18 | T3: `--idle-close-s 3`, a new client asleep / in grace, five times → `short.log` | client start → first packet: asleep **1192–1232 ms**, in grace **27–33 ms**; all `check: ok` | 5 + 5 | T1's open + first frame: 1.17 s |
| 2026-12-18 | T3: same run: a second `glassd`; a client while `glass-probe` streamed; SIGTERM asleep | "already listening", camera stayed closed; one warning, then 30 packets ok once the probe ended; exit 0 in 47 and 215 ms, socket gone | 1 | openings in the whole log: 6 for the 6 expected. The probe's exit 1 is its known G1 check (29.3 vs 30 fps) |
| 2026-12-18 | T3: `--idle-close-s 0`, then `glass-cat --set turn-gain=0.8` from asleep → `set.log` | confirmed, exit 0; still 0.80 after the camera closed and reopened; `--idle-close-s` −1 / NaN refused | 1 | |
| 2026-12-18 | T4: the user's live check, their own `glassd` and client, log pasted in the session | "Live test works great!!" Tracking 22:34:55.070, client left 22:34:59.468, camera closed 22:35:29.484 (**30.0 s**); a setting sent live was applied (`z_ref_mm` 411) | 1 | which client was not said |
| 2026-12-18 | T4: latency (gate step 6; the user's go-ahead). `glassd --replay <still clip> --replay-fps 29.29` + `glass-cat --stats --quiet --count 1000`, before (5dd9957) and after (fdd1bd7), order old/new/new/old/old/new → `captures/p15_latency_2026-12-18/` | capture→publish p50 3145 → 3168 µs, p99 4946 → 4537 µs: **within noise**. 29.29 Hz, 0 gaps in all six | 3 + 3 × 1000 packets | p50 spread 49 / 60 µs, p99 spread 1593 / 843 µs. `balanced`, 98.3 % idle before the first run; clock floor 1024 and pinning 4 + 5–7 in every run. The user's own `glassd` was running, asleep, camera closed |
| 2026-12-18 | Close: project gate steps 1–4 on the final tree | exit 0, 0 failed | 1 | no code change since T3, whose step 5 and live runs stand |

## Notes / Deviations

- T3's script first printed "opened 0 times": its grep missed because of colour codes in the log. Recounted from the
  saved log (6 of 6); `pitfalls.md` has the entry.
- T2 ran before T1 (allowed by the Resume Instructions).
- The first 5 s after a long sleep showed one slow landmark run (18.2 ms, then ≤ 2.9 ms p99): the first frame
  after waking costs ~20 ms once. Seen once.

## Follow-ups

| Follow-up | Why | Lands in |
|-----------|-----|----------|
| CPU **with** a client attached: try `session.force_spinning_stop` | three ORT workers use ~27 % of a core each at 29 fps, but the landmark model runs only ~2.8 ms per frame (~8 %); the rest is probably spinning after each run (inferred, not profiled). It may cost latency | Plan 09 (power vs latency), or its own plan |
