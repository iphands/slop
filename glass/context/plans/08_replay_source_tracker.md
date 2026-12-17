# Plan 08 — Recorded-frame replay source — Tracker

## Overview

- Status: 67% complete (4/6 tasks)
- Start date: 2026-12-17
- Plan: `context/plans/08_replay_source.md`
- Evidence: `captures/rec_*` (clips) and `captures/p08_*` (gitignored) + the Evidence table below.
  M2 Air, Asahi aarch64, tuned `balanced`, on AC unless a row says otherwise.

## Resume Instructions

1. Read `../CLAUDE.md` (slop: git discipline), `CLAUDE.md`, `context/plans/RULES.md` (in full),
   then `08_replay_source.md`. Skim the summary-pipe, `cargo build &&` and charger entries in
   `context/pitfalls.md`.
2. Environment: models in `models/`; use a private `GLASS_SOCKET` in the session scratchpad (the
   user may run glassd on the default socket); never stop a glassd you did not start.
3. Ordering: T1 → T2 → T3 (no human), then T4 and T5 in **one sitting** with the user (ask first),
   then T6.
4. Restore the system state after the session: no lingering glassd/glass-probe you started (stop by
   pid); the tuned profile is untouched.
5. Gate test step: `set -o pipefail` with the failing-safe summary (P4 pitfall), never a bare pipe.
   Stage changes before building glassd so its banner shows `-dirty` (build.rs reruns on index changes).
6. Commit per task as `[glass][P8][T<n>][<topic>] <summary>`, with **this tracker's row in the same commit**.

## Open Unknowns

- ~~Does glass-probe sustain 29.3 fps while writing ~13.5 MB/s? (T1/T4)~~ RESOLVED (T1) for 300 frames to `captures/` on the NVMe: 0 gaps, 0 drained, interval p99 34.19 ms. T4's 2700-frame run re-checks it.
- Replay vs live landmark time and capture→publish? (T5)

## Progress

| # | Task | File / Module | Status | Notes |
|---|------|---------------|--------|-------|
| 1 | T1: `.glassrec` format + `glass-probe --record` | `glass-capture/src/rec.rs`, `glass-probe` | done | `rec.rs`: `RecHeader`, `RecWriter` (count patched at finish), `Clip::load` (whole file in RAM, size checked); 4 tests. glass-probe `--record`, `--prompts still\|moves` (+ `.cues`), 60-frame warm-up not recorded; record mode exits 0 only if continuous. 60 frames → 27 648 064 B, header `GLASSREC`/v1/NV12/640×480/30 000, 0 gaps. |
| 2 | T2: extract `FrameLoop` | `glassd/src/camera.rs` | done | `FrameLoop::new(tracking)` + `handle(server, Option<&Nv12>, t_cap, t_dq, seq, drained)` + `log_window`; `camera::run` only captures and calls `handle`. Same log text and target (`glassd::camera`). Camera, banner `5f8f6e7-dirty`: `--no-track` and tracking both `check: ok`, 29.28 Hz, 0 gaps, same log format; glassd tests 12/12. |
| 3 | T3: `glassd --replay` | `glassd/src/replay.rs`, `main.rs` | done | `--replay`, `--replay-fps` (0, 1000], `--replay-frames`; conflicts with `--fake/--device/--mode/--exposure/--no-track/--buffers`; clip loaded before bind. Ping-pong + `newest_due` drain, 2 tests. 60-frame clip at 30/60/120 fps: exact rate, `check: ok`, 0 gaps, 0 drained, `FE--`, banner `d892926-dirty`, RSS 80 MB. Truncated clip and fps 0 fail before bind (no socket). Gate step for replay → T6. |
| 4 | T4: record the two clips | `captures/rec_*` | done | One sitting with the user, 15:26–15:30, prompts shown with `notify-send` and spoken with `spd-say` (`captures/p08_t4_2026-12-17/session.sh`). Still: 2700 frames, 0 gaps/drained. Moves: 1800 frames + 12 cues, 0 gaps/drained. Replay of moves, one full cycle at 120 fps: face in 3700/3700 packets. Checksums in Evidence. |
| 5 | T5: replay vs live parity | tracker Evidence | pending | human ~1 min, same sitting as T4 |
| 6 | T6: replay-based gate step 6 + docs | RULES, README, `context/` | pending | |

**Status values**: `pending` | `in-progress` | `done` | `blocked` | `skipped` | `invalid` —
the last three always carry a reason in the row's Notes cell.

## Evidence

| Date | What ran (command / build / input) | Result | Runs | Spread / notes |
|------|------------------------------------|--------|------|----------------|
| 2026-12-17 | T1: `glass-probe --record <scratch tmpfs>/t.glassrec --frames 60 --prompts moves`, build 4f8d86a + T1 changes, apple-isp | 27 648 064 B (= 64 + 60 × 460 800), 29.284 fps delivered, 0 seq gaps, 0 drained, exit 0 (G1 FAIL, as known) | 1 | functional check |
| 2026-12-17 | T4: `glass-probe --record captures/rec_2026-12-17_still_90s.glassrec --frames 2700 --prompts still`, build 03d12dc, `balanced`, AC | 1 244 160 064 B, 29.284 fps, interval std 0.015 ms, 0 gaps, 0 drained; frame-0 luma mean 102.6; sha256 `a098920322910bfcb4298530b123d866e4efbcef26b5a43b43d24bd4a4d3695b` | 1 | the user at ~60 cm, still |
| 2026-12-17 | T4: `glass-probe --record captures/rec_2026-12-17_moves_60s.glassrec --frames 1800 --prompts moves`, same build/env | 829 440 064 B, 29.342 fps, 0 gaps, 0 drained; frame-0 luma 101.7; cues at 0,150,…,1650 (centre/left/centre/right/centre/up/centre/down/centre/near/centre/far); sha256 `3015e8140db1b977ab47c2d399ad89a495ceaf02a309f0d58d7355755cee8903`, `.cues` `25be546596c29773b437553cac7f39c4be1601eafc582eb96744f503f6dda9f7` | 1 | cue indices use the nominal 30 fps: cue k is at 5k × 30/29.34 ≈ 5.11k s of real time |
| 2026-12-17 | T4: `glassd --replay <moves> --replay-fps 120` + `glass-cat --count 3700` (one full ping-pong cycle) | face in 3700/3700 packets; detector 1×; 1 frame drained in one 5 s window | 1 | `captures/p08_t4_2026-12-17/moves_replay.*` |
| 2026-12-17 | T3: `glassd --replay <scratch>/t.glassrec --replay-fps {30,60,120}` (60-frame clip, face) + `glass-cat --count 300 --check --stats`, build d892926-dirty, `balanced`, AC, unpinned, uclamp 1024 | due→publish p50 6.13 / 6.07 / 6.16 ms; landmarks p50 5.73 / 5.70 / 5.81 ms; wake-up lag (`dqbuf`) p50 73 / 71 / 53 µs | 1 per rate × 300 pkts | functional check, not a measurement (P1 needs 3 runs) |
| 2026-12-17 | T2: glassd `--no-track` and tracking on apple-isp after the refactor, `glass-cat --count 180 --check --stats` | both `check: ok`, 29.28 Hz, 0 seq gaps; tracked p50 6.14 ms (face in view) | 1 each | smoke check, not a measurement |
| 2026-12-17 | T1: `glass-probe --record captures/rec_test_300.glassrec --frames 300` (NVMe; deleted after) | 138 240 064 B, interval mean 34.149 / p99 34.189 ms, 0 gaps, 0 drained | 1 | write-throughput check |

## Notes / Deviations

- **T1, additions beyond the plan text:** a 60-frame (~2 s) warm-up is streamed but not recorded, so auto-exposure settles before frame 0. In record mode, glass-probe exits 0 when the clip is continuous even if G1 fails: apple-isp's 29.28 fps fails G1 by design (Plan 02), and that must not mark a good clip bad.

## Follow-ups

| Follow-up | Why | Lands in |
|-----------|-----|----------|
