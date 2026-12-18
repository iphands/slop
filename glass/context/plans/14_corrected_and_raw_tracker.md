# Plan 14 — glassd corrects the data; clients choose corrected, or corrected + raw — Tracker

## Overview

- Status: 0% complete (0/5 tasks)
- Start date: 2026-12-18
- Plan: `context/plans/14_corrected_and_raw.md`
- Evidence: CSVs and window captures in `captures/` (gitignored); Plan 13's `rec_2026-12-18_turns.glassrec` and Plan 08's moves clip; M2 Air.

## Resume Instructions

1. Read `../CLAUDE.md`, `CLAUDE.md`, `context/plans/RULES.md` (in full), then `14_corrected_and_raw.md`.
2. Environment: `models/` and the two clips present. Use a private `GLASS_SOCKET`; never stop a glassd you did not start.
3. Ordering: T1 → T2 → T3 → T4 → T5. Ask the user before latency runs.
4. Restore the system state after the session (P2.4): stop only daemons you started.
5. Commit per task as `[glass][P14][T<n>][<topic>] <summary>`, with **this tracker's row in the same commit**.

## Progress

| # | Task | File / Module | Status | Notes |
|---|------|---------------|--------|-------|
| 1 | T1: Protocol and client libraries | `glass-proto`, `glass-client`, `include/glass.h`, `clients/c` | pending | |
| 2 | T2: Correction in the tracker | `glass-track/src/{tuning,pipeline,filter,config}.rs`, `glassd` | pending | |
| 3 | T3: Modes and live control | `glassd/src/server.rs`, `glass-cat` | pending | |
| 4 | T4: Slim down glass-window | `examples/window` | pending | |
| 5 | T5: Prove the contract, document, close | `README.md`, `context/` | pending | |

**Status values**: `pending` | `in-progress` | `done` | `blocked` | `skipped` | `invalid` —
the last three always carry a reason in the row's Notes cell.

## Evidence

| Date | What ran (command / build / input) | Result | Runs | Spread / notes |
|------|------------------------------------|--------|------|----------------|

## Notes / Deviations

## Follow-ups

| Follow-up | Why | Lands in |
|-----------|-----|----------|
