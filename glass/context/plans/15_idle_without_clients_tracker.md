# Plan 15 — No clients: no tracking, then no camera — Tracker

## Overview

- Status: 0% complete (0/4 tasks)
- Start date: — (set when T1 starts)
- Plan: `context/plans/15_idle_without_clients.md`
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

- Does `apple-isp` reopen reliably in one process, and how long does closing take? (T1)
- What does opening a busy camera return? (T1)
- Do ORT's workers go quiet with no model runs? (T2)

## Progress

| # | Task | File / Module | Status | Notes |
|---|------|---------------|--------|-------|
| 1 | T1: Measure opening, closing and a busy camera | `crates/glass-capture/examples/reopen.rs` | pending | needs the camera free |
| 2 | T2: No clients, no maths | `crates/glassd/src/{camera,replay}.rs`, `crates/glass-track/src/pipeline.rs` | pending | replay only, no camera |
| 3 | T3: Close the camera after the grace period, wake on a client | `crates/glassd/src/{camera,server,main}.rs`, `crates/glass-track/src/config.rs` | pending | needs the camera free |
| 4 | T4: Latency unchanged, live check, close | `GOALS.md`, `context/` | pending | ask before the latency runs |

**Status values**: `pending` | `in-progress` | `done` | `blocked` | `skipped` | `invalid` —
the last three always carry a reason in the row's Notes cell.

## Evidence

| Date | What ran (command / build / input) | Result | Runs | Spread / notes |
|------|------------------------------------|--------|------|----------------|
| 2026-12-18 | Baseline: the user's `./target/release/glassd` (an earlier Plan 14 build, camera, defaults), no clients (`ss -xa`: only the listener); `ps` over its 7:49 life, `top -H` over 5 s | **99.0 % of a core**; per thread: three at 27.2–27.4 %, hot thread 9.8 % | 1 | the user's own process, only observed |
| 2026-12-18 | Camera open time, mined from the 2026-12-17 logs in `captures/` | 1.124–1.127 s | 16 starts | 3 ms |

## Notes / Deviations

- None yet.

## Follow-ups

| Follow-up | Why | Lands in |
|-----------|-----|----------|
| CPU **with** a client attached: try `session.force_spinning_stop` | three ORT workers use ~27 % of a core each at 29 fps, but the landmark model runs only ~2.8 ms per frame (~8 %); the rest is probably spinning after each run (inferred, not profiled). It may cost latency | Plan 09 (power vs latency), or its own plan |
