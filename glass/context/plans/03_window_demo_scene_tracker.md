# Plan 03 — Demo client: a window into a lit 3D box room — Tracker

## Overview

- Status: 0% complete (0/8 tasks)
- Start date: — (set when T1 starts)
- Plan: `context/plans/03_window_demo_scene.md`
- Evidence: screenshots (`grim`) and `--bench` output in `captures/window_<date>_<variant>_<run>.*` (gitignored). Display: M2 Air eDP-1 2560x1600, Wayland, Asahi Vulkan.

## Resume Instructions

1. Read `glass/CLAUDE.md`, slop `CLAUDE.md`, `context/plans/RULES.md` (in full), `03_window_demo_scene.md`, slop `context/algo.md` § Kooima, README *The off-axis projection*.
2. Environment: Plan 01 done (`glassd --fake`, `glass-client`). A graphical Wayland session (the agent cannot "look" on its own — screenshots via `grim` and the human confirm gate step 7). A ruler for T6.
3. Ordering: T1 → T2 (math, testable headless) → T3 → T4 → T5 → T6 → T7 → T8. T2 and T3 are independent and may swap.
4. Restore the system state after the session (P2.4): no stray `glassd` / `glass-window`.
5. Commit per task as `[glass][P3][T<n>][<topic>] <summary>`, with **this tracker's row in the same commit**.

## Open Unknowns

- Which adapter wgpu picks on Asahi (Asahi GPU vs llvmpipe)? (T1)
- Is `Mailbox` offered? (T1)
- Does winit 0.30 `outer_position()` work on this Wayland compositor? (T1)
- Physical visible size of the panel? (T6)

## Progress

| # | Task | File / Module | Status | Notes |
|---|------|---------------|--------|-------|
| 1 | T1: Crate, window, device, present mode | `examples/window/src/{main,gpu}.rs` | pending | |
| 2 | T2: Off-axis projection + invariant tests | `examples/window/src/offaxis.rs` | pending | |
| 3 | T3: Procedural meshes + scene | `examples/window/src/{mesh,scene}.rs` | pending | |
| 4 | T4: Lighting pipeline | `examples/window/src/render.rs`, `shaders/` | pending | |
| 5 | T5: Eye source, prediction, mouse, HUD | `examples/window/src/input.rs` | pending | |
| 6 | T6: Screen config + cm grid check | `examples/window/src/config.rs`, `glass.example.toml` | pending | |
| 7 | T7: Frame-time measurements | tracker Evidence | pending | |
| 8 | T8: Docs + harvest | `README.md`, `context/` | pending | |

**Status values**: `pending` | `in-progress` | `done` | `blocked` | `skipped` | `invalid` —
the last three always carry a reason in the row's Notes cell.

## Evidence

| Date | What ran (command / build / input) | Result | Runs | Spread / notes |
|------|------------------------------------|--------|------|----------------|

## Notes / Deviations

## Follow-ups

| Follow-up | Why | Lands in |
|-----------|-----|----------|
| Live-tracking check of the illusion (real head, not `--fake`/mouse) | needs the tracking plan | tracking plan |
