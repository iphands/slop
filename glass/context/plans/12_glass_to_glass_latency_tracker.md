# Plan 12 — Glass-to-glass latency on cosmo — Tracker

## Overview

- Status: 0% complete (0/2 tasks)
- Start date: —
- Plan: `context/plans/12_glass_to_glass_latency.md`
- Evidence: `captures/g2g_<date>_<knob>_<run>.{flash,luma}.csv` (gitignored) + `tools/g2g.py` output.

## Resume Instructions

1. Read `../CLAUDE.md`, `CLAUDE.md`, `context/plans/RULES.md` (in full), then `12_glass_to_glass_latency.md`.
2. Environment: cosmo, C615 on `/dev/video0`, Sony TV on DP-3. Stop glassd first (the camera is
   single-owner); never stop a glassd you did not start — ask.
3. Ordering: T1 → T2. T2 needs the user (TV settings, room light).
4. Restore camera controls after the session (P2.4): see the plan's Key Facts row.
5. Commit per task as `[glass][P12][T<n>][tools] <summary>`, with **this tracker's row in the same commit**.

## Progress

| # | Task | File / Module | Status | Notes |
|---|------|---------------|--------|-------|
| 1 | T1: Flash + luma tools, analysis | `examples/window`, `tools/glass-probe`, `tools/g2g.py` | pending | |
| 2 | T2: The matrix | tracker Evidence | pending | |

**Status values**: `pending` | `in-progress` | `done` | `blocked` | `skipped` | `invalid` —
the last three always carry a reason in the row's Notes cell.

## Evidence

| Date | What ran (command / build / input) | Result | Runs | Spread / notes |
|------|------------------------------------|--------|------|----------------|

## Notes / Deviations

## Follow-ups

| Follow-up | Why | Lands in |
|-----------|-----|----------|
| 160x120 YUYV: `short buffer: 11508 bytes` | C615 sends short frames at 160x120 (or the size check is wrong for it) | unplanned |
