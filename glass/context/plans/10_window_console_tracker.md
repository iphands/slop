<!-- hands-plan:v1 2026-12-16 -->
# Plan 10 — On-screen console in glass-window — Tracker

## Overview

- Status: 50% complete (2/4 tasks)
- Start date: 2026-12-17
- Plan: `context/plans/10_window_console.md`
- Evidence: `--capture` PPMs in `captures/` (gitignored), looked at; unit tests.

## Resume Instructions

1. Read `../CLAUDE.md`, `CLAUDE.md`, `context/plans/RULES.md` (in full), then `10_window_console.md`.
2. Environment: a Wayland session for step 7 captures. `glassd --fake` only if no glassd is
   already running (the socket is single-owner; never stop a glassd you did not start).
3. Ordering: T1 → T2 → T3 (T2 needs the model, T3 needs the pass); T4 needs T2's pass.
4. Restore the system state after the session (P2.4): stop only daemons you started.
5. Commit per task as `[glass][P10][T<n>][window] <summary>`, with **this tracker's row in the same commit**.

## Progress

| # | Task | File / Module | Status | Notes |
|---|------|---------------|--------|-------|
| 1 | T1: Console model, key table, `font8x8` dep | `examples/window/src/console.rs` | done | 6 unit tests (fade, ring, lower-right anchoring at 3 sizes, help rows, scale/fallback/cut); `font8x8 = "0.3"`; high_level.md row. |
| 2 | T2: Overlay pass | `examples/window/src/overlay.rs` | done | One instanced draw after every layout, before readback; skipped when idle. Font in the uniform, not a texture (see Deviations). `H: keys` hint + `--show-keys`. Captures looked at. |
| 3 | T3: Key messages, `H`, docs | `examples/window/src/main.rs` | in-progress | Code + docs landed: M/R/C/[/]/1/2/P/Tab/F/wheel post their state, same topic replaces the newest line (`Console::post`, tested), `H` toggles help, `HANDLED_KEYS` ⊆ `KEYS` test. **Not yet seen live:** the per-key lines need real key presses; injecting keys (wtype) would type into whatever has focus, so the user checks them. |
| 4 | T4: Stats HUD line (upper-left) | `examples/window/src/hud.rs` | in-progress | Added 2026-12-17 (user request). Line, packet timings, PiP-aware width, `--no-stats`, README + gate step 7 landed; 5 `hud` tests; every layout captured with glassd (cosmo camera) and LOOKED at. **Not yet seen live:** the `S` toggle needs a real key press (user, with T3's keys). |

**Status values**: `pending` | `in-progress` | `done` | `blocked` | `skipped` | `invalid` —
the last three always carry a reason in the row's Notes cell.

## Evidence

| Date | What ran (command / build / input) | Result | Runs | Spread / notes |
|------|------------------------------------|--------|------|----------------|
| 2026-12-17 | `cargo test -q -p glass-window console` | 6 passed, 0 failed | 1 | pure model, deterministic |
| 2026-12-17 | `cargo test -q -p glass-window overlay` (font packing round-trip vs `BASIC_LEGACY`, struct sizes 784 / 48 B) | 1 passed | 1 | |
| 2026-12-17 | `glass-window --windowed --view real --show-keys --exit-after 1.5 --capture captures/window_2026-12-17_console_keys.ppm` (1200x900, scale 2, mouse source: no glassd running) | LOOKED: help panel lower-right, 16 px glyphs crisp and not mirrored (bit 0 = leftmost confirmed), key column yellow, heading cyan, `H: keys` at the bottom; scene unchanged | 1 | log: 0 validation errors |
| 2026-12-17 | same, `--view pip` (`..._console_hint.ppm`) | LOOKED: only `H: keys` on a small dark panel lower-right; PiP inset top-right unchanged | 1 | |
| 2026-12-17 | same, `--view real --capture-at 6 --exit-after 6.5` (`..._console_faded.ppm`) | LOOKED: no console (hint faded after 4 + 1 s; pass skipped) | 1 | |
| 2026-12-17 | T3 build: `cargo test -q -p glass-window` | 51 lib + 5 bin passed (incl. `console_same_topic_replaces_the_newest_line`, `every_handled_key_is_in_the_help`) | 1 | |
| 2026-12-17 | T3 build: `--view world --show-keys` (`..._console_world_keys.ppm`) | LOOKED: key list incl. `H this help` over the world view, lower-right | 1 | |
| 2026-12-17 | T4 (cosmo, RTX PRO 6000, Vulkan, Mailbox, 800x600 windowed): `cargo test -q -p glass-window` | 56 lib + 5 bin passed (5 `hud_*`, `every_handled_key_is_in_the_help` with `S`) | 1 | |
| 2026-12-17 | T4: `glass-window --windowed --view real --capture captures/window_2026-12-17_hud_mouse.ppm --exit-after 1.5`, no glassd | LOOKED: `60 fps  frame 16.7/17.4  acq 0.0  draw 0.16 ms \| mouse \| real` top-left on a dark panel; `H: keys` lower-left unchanged (first wording, since compacted) | 1 | |
| 2026-12-17 | T4: same with `glassd` (camera, C615 auto exposure) running, `--capture-at 2 --exit-after 2.5`, views real/world/pip/pip-swapped + `--show-keys` (`captures/window_2026-12-17_hud2_*.ppm`) | LOOKED: line top-left in every layout, e.g. `60fps 16.7/16.8ms acq 0.0 draw 0.21 \| cam 24.0fps cap>pub 46.4 pub>rd 5.0 rd 1us age 63.8ms \| gla…`; in PiP it stops left of the inset (first pass ran over it: fixed with `avail_w`); key help lower-left and stats line together | 1 | glass-cat at the same time: cam 23.97 fps, capture→publish p50 44.8 ms: matches `cap>pub` 46 ms. At 800 px the tail (source/view) is cut; 1920x1080 fullscreen fits the whole line at scale 2 (arithmetic, not captured) |
| 2026-12-17 | Moved lower-left: `--view real --show-keys` (`..._console_left_keys.ppm`) and `--view pip` (`..._console_left_hint.ppm`) | LOOKED: key list / `H: keys` at the lower-left with the 8·scale px margin; PiP inset still top-right | 1 | `console_sits_in_the_lower_left_inside_the_window` passes |

## Notes / Deviations

- **2026-12-17: console moved from lower-right to lower-LEFT** (user request after T3). `x0 = margin`;
  a panel wider than the window now runs off the right edge instead of the left. Evidence rows above
  that say "lower-right" were true when taken.

- **T2: font in the uniform buffer, not an R8 atlas texture** (the plan said atlas). 96 glyphs x 8 B =
  768 B fit a uniform (`array<vec4<u32>, 48>`); the fragment shader tests one bit per pixel. No
  texture upload, no sampler, same pixel-exact result. Packing checked by a unit test.

## Follow-ups

| Follow-up | Why | Lands in |
|-----------|-----|----------|
| glassd stage times (convert, warp, landmarks) on the stats line | Not in the v1 packet; needs a protocol change (plan gate) or a side channel | unplanned (user to decide) |
