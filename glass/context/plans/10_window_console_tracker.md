<!-- hands-plan:v1 2026-12-16 -->
# Plan 10 — On-screen console in glass-window — Tracker

## Overview

- Status: 0% complete (0/3 tasks)
- Start date: — (set when T1 starts)
- Plan: `context/plans/10_window_console.md`
- Evidence: `--capture` PPMs in `captures/` (gitignored), looked at; unit tests.

## Resume Instructions

1. Read `../CLAUDE.md`, `CLAUDE.md`, `context/plans/RULES.md` (in full), then `10_window_console.md`.
2. Environment: a Wayland session for step 7 captures. `glassd --fake` only if no glassd is
   already running (the socket is single-owner; never stop a glassd you did not start).
3. Ordering: T1 → T2 → T3 (T2 needs the model, T3 needs the pass).
4. Restore the system state after the session (P2.4): stop only daemons you started.
5. Commit per task as `[glass][P10][T<n>][window] <summary>`, with **this tracker's row in the same commit**.

## Progress

| # | Task | File / Module | Status | Notes |
|---|------|---------------|--------|-------|
| 1 | T1: Console model, key table, `font8x8` dep | `examples/window/src/console.rs` | pending | |
| 2 | T2: Overlay pass | `examples/window/src/overlay.rs` | pending | |
| 3 | T3: Key messages, `H`, docs | `examples/window/src/main.rs` | pending | |

**Status values**: `pending` | `in-progress` | `done` | `blocked` | `skipped` | `invalid` —
the last three always carry a reason in the row's Notes cell.

## Evidence

| Date | What ran (command / build / input) | Result | Runs | Spread / notes |
|------|------------------------------------|--------|------|----------------|

## Notes / Deviations

## Follow-ups

| Follow-up | Why | Lands in |
|-----------|-----|----------|
