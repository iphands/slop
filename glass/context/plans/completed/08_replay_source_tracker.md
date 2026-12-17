# Plan 08 — Recorded-frame replay source — Tracker

## Overview

- Status: 100% complete (6/6 tasks)
- Start date: 2026-12-17
- Plan: `context/plans/completed/08_replay_source.md`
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
- ~~Replay vs live landmark time and capture→publish? (T5)~~ RESOLVED (T5): within 0.15 ms at p50 (capture→publish) and within 2 % (landmarks, normal windows). The tails differ because of an intermittent slow mode that occurs in both (Notes).

## Progress

| # | Task | File / Module | Status | Notes |
|---|------|---------------|--------|-------|
| 1 | T1: `.glassrec` format + `glass-probe --record` | `glass-capture/src/rec.rs`, `glass-probe` | done | `rec.rs`: `RecHeader`, `RecWriter` (count patched at finish), `Clip::load` (whole file in RAM, size checked); 4 tests. glass-probe `--record`, `--prompts still\|moves` (+ `.cues`), 60-frame warm-up not recorded; record mode exits 0 only if continuous. 60 frames → 27 648 064 B, header `GLASSREC`/v1/NV12/640×480/30 000, 0 gaps. |
| 2 | T2: extract `FrameLoop` | `glassd/src/camera.rs` | done | `FrameLoop::new(tracking)` + `handle(server, Option<&Nv12>, t_cap, t_dq, seq, drained)` + `log_window`; `camera::run` only captures and calls `handle`. Same log text and target (`glassd::camera`). Camera, banner `5f8f6e7-dirty`: `--no-track` and tracking both `check: ok`, 29.28 Hz, 0 gaps, same log format; glassd tests 12/12. |
| 3 | T3: `glassd --replay` | `glassd/src/replay.rs`, `main.rs` | done | `--replay`, `--replay-fps` (0, 1000], `--replay-frames`; conflicts with `--fake/--device/--mode/--exposure/--no-track/--buffers`; clip loaded before bind. Ping-pong + `newest_due` drain, 2 tests. 60-frame clip at 30/60/120 fps: exact rate, `check: ok`, 0 gaps, 0 drained, `FE--`, banner `d892926-dirty`, RSS 80 MB. Truncated clip and fps 0 fail before bind (no socket). Gate step for replay → T6. |
| 4 | T4: record the two clips | `captures/rec_*` | done | One sitting with the user, 15:26–15:30, prompts shown with `notify-send` and spoken with `spd-say` (`captures/p08_t4_2026-12-17/session.sh`). Still: 2700 frames, 0 gaps/drained. Moves: 1800 frames + 12 cues, 0 gaps/drained. Replay of moves, one full cycle at 120 fps: face in 3700/3700 packets. Checksums in Evidence. |
| 5 | T5: replay vs live parity | tracker Evidence | done | CONFIRMS at p50. Live 1 × 1000: capture→publish p50 6.05 ms, landmarks 5.69 ms (normal windows). Replay 3 × 1000 at 29.29 fps: 6.20 / 6.17 / 6.11 ms (+0.06 to +0.15), landmarks 5.69–5.80 ms. Face 100 % in both after acquisition. Tails not comparable: an intermittent 12.4 ms landmark mode hit 1/7 live windows and 6/21 replay windows (Notes). |
| 6 | T6: replay-based gate step 6 + docs | RULES, README, `context/` | done | RULES step 6: latency on the still clip, signs on the moves clip via new `tools/replay_signs.py`, live camera only for capture changes, ask before latency runs. Sign check end to end on 03d12dc: 6/6 PASS, `signs: ok`. Latency sub-step = T5's 3 × 1000 runs (same commands, same glassd build; not re-run, as the user asked for no extra benchmarks). README, distilled and pitfalls updated. |

**Status values**: `pending` | `in-progress` | `done` | `blocked` | `skipped` | `invalid` —
the last three always carry a reason in the row's Notes cell.

## Evidence

| Date | What ran (command / build / input) | Result | Runs | Spread / notes |
|------|------------------------------------|--------|------|----------------|
| 2026-12-17 | T1: `glass-probe --record <scratch tmpfs>/t.glassrec --frames 60 --prompts moves`, build 4f8d86a + T1 changes, apple-isp | 27 648 064 B (= 64 + 60 × 460 800), 29.284 fps delivered, 0 seq gaps, 0 drained, exit 0 (G1 FAIL, as known) | 1 | functional check |
| 2026-12-17 | T6: gate step 6 sign check: `glassd --replay <moves> --replay-fps 120` + `glass-cat --count 3700` + `python3 -I tools/replay_signs.py … 1800`, build 03d12dc | left −127.4, right +178.8 mm (x); up +109.3, down −93.7 (y); near −352.3, far +360.2 (z); `signs: ok`, exit 0 | 1 (plus the same check on T4's capture: identical within 2 mm) | functional, deterministic input |
| 2026-12-17 | T5 live: `glassd` (defaults: uclamp 1024, unpinned) on apple-isp, the user still at ~60 cm, `glass-cat --count 1000 --stats`, build 03d12dc, `balanced`, AC, 15:29:30–15:30:09; `captures/p08_t4_2026-12-17/live.*` | capture→publish p50 6.05 / p90 6.41 / p99 15.90 ms; 29.29 Hz, 0 gaps. glassd 5 s windows, landmarks p50: **12.34** (first, faces 143/146), then 5.69, 5.69, 5.69, 5.70, 5.69, 5.70 ms | 1 × 1000 | one live run by design (human time); the p99 comes from the first window |
| 2026-12-17 | T5 replay: `glassd --replay captures/rec_2026-12-17_still_90s.glassrec --replay-fps 29.29` + `glass-cat --count 1000 --stats`, same build, `balanced`, AC every run, 0 `Elec Cause` events, 15:30:27–15:32:27; `captures/p08_t5_2026-12-17/` | capture→publish p50 6.20 / 6.17 / 6.11 ms (mean 6.16); p90 7.17 / 12.81 / 12.78; p99 13.18 / 13.92 / 13.11 ms; 29.29 Hz, 0 gaps. Window landmarks p50: run1 5.80, 5.79, **12.45**, 5.80, 5.80, 5.80, 5.80; run2 8.84, **12.41, 12.40**, 5.75, 5.75, **12.39**, 5.76; run3 5.69, 5.70, 5.70, 5.70, 5.71, **12.40, 12.35** | 3 × 1000 | p50 range 0.09 ms; face 147/147 in every window |
| 2026-12-17 | T4: `glass-probe --record captures/rec_2026-12-17_still_90s.glassrec --frames 2700 --prompts still`, build 03d12dc, `balanced`, AC | 1 244 160 064 B, 29.284 fps, interval std 0.015 ms, 0 gaps, 0 drained; frame-0 luma mean 102.6; sha256 `a098920322910bfcb4298530b123d866e4efbcef26b5a43b43d24bd4a4d3695b` | 1 | the user at ~60 cm, still |
| 2026-12-17 | T4: `glass-probe --record captures/rec_2026-12-17_moves_60s.glassrec --frames 1800 --prompts moves`, same build/env | 829 440 064 B, 29.342 fps, 0 gaps, 0 drained; frame-0 luma 101.7; cues at 0,150,…,1650 (centre/left/centre/right/centre/up/centre/down/centre/near/centre/far); sha256 `3015e8140db1b977ab47c2d399ad89a495ceaf02a309f0d58d7355755cee8903`, `.cues` `25be546596c29773b437553cac7f39c4be1601eafc582eb96744f503f6dda9f7` | 1 | cue indices use the nominal 30 fps: cue k is at 5k × 30/29.34 ≈ 5.11k s of real time |
| 2026-12-17 | T4: `glassd --replay <moves> --replay-fps 120` + `glass-cat --count 3700` (one full ping-pong cycle) | face in 3700/3700 packets; detector 1×; 1 frame drained in one 5 s window | 1 | `captures/p08_t4_2026-12-17/moves_replay.*` |
| 2026-12-17 | T3: `glassd --replay <scratch>/t.glassrec --replay-fps {30,60,120}` (60-frame clip, face) + `glass-cat --count 300 --check --stats`, build d892926-dirty, `balanced`, AC, unpinned, uclamp 1024 | due→publish p50 6.13 / 6.07 / 6.16 ms; landmarks p50 5.73 / 5.70 / 5.81 ms; wake-up lag (`dqbuf`) p50 73 / 71 / 53 µs | 1 per rate × 300 pkts | functional check, not a measurement (P1 needs 3 runs) |
| 2026-12-17 | T2: glassd `--no-track` and tracking on apple-isp after the refactor, `glass-cat --count 180 --check --stats` | both `check: ok`, 29.28 Hz, 0 seq gaps; tracked p50 6.14 ms (face in view) | 1 each | smoke check, not a measurement |
| 2026-12-17 | T1: `glass-probe --record captures/rec_test_300.glassrec --frames 300` (NVMe; deleted after) | 138 240 064 B, interval mean 34.149 / p99 34.189 ms, 0 gaps, 0 drained | 1 | write-throughput check |

## Notes / Deviations

- **T6, my error during the check (corrected):** the first end-to-end run chained `… && glassd --replay … &`, which backgrounded the whole chain (the known `cargo build && ./daemon &` pitfall). `S` was unset in the main shell, the output went nowhere, and `kill $G` hit the subshell, leaving glassd running. That glassd was stopped by its pid; the re-run puts glassd in its own statement. No result was taken from the bad run.

- **T5, intermittent slow mode (a Plan 05 problem, not a replay artifact):** in whole 5 s windows, the landmark model takes ~12.4 ms instead of 5.7 ms (about 2.2×), with nothing changing in the input. It happened live (the first window) and in replay (1, 3 and 2 of 7 windows, mid-run too), unpinned with uclamp 1024. So it is neither a startup-only effect nor caused by replay. It is very likely the same thing as Plan 05 T2's one 12.7 ms run. Candidates: the landmark threads placed on E-cores for seconds at a time (Plan 05 T3's question), or a P-cluster clock drop. Replay now reproduces it without a human; handed to Plan 05 (Follow-ups).

- **T1, additions beyond the plan text:** a 60-frame (~2 s) warm-up is streamed but not recorded, so auto-exposure settles before frame 0. In record mode, glass-probe exits 0 when the clip is continuous even if G1 fails: apple-isp's 29.28 fps fails G1 by design (Plan 02), and that must not mark a good clip bad.

## Closed 2026-12-17

Gate 1–5 green on a7982dc. Harvested: `distilled.md` (replay/parity/slow mode), `pitfalls.md`
(prompting a person; the `&& … &` entry amended; `| head` on glass-cat), `patterns.md` (replay
through the live hot path). The slop-level copy of the prompting pitfall was declined by the user.

## Follow-ups

| Follow-up | Why | Lands in |
|-----------|-----|----------|
| Find the cause of the intermittent 12.4 ms landmark mode (E-core placement vs clock) | T5: 6 of 21 replay windows and 1 of 7 live windows; it sets the p90/p99 | Plan 05 T4 (per-thread CPU + frequency sampling on replay), then T3 if it is placement |
