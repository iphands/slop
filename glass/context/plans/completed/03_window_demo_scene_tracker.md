# Plan 03 — Demo client: a window into a lit 3D box room — Tracker

## Overview

- Status: 100% complete (8/8 tasks) — closed 2026-12-17
- Start date: 2026-12-17
- Plan: `context/plans/completed/03_window_demo_scene.md`
- Evidence: screenshots (`grim`) and `--bench` output in `captures/window_<date>_<variant>_<run>.*` (gitignored). Display: M2 Air eDP-1 2560x1600, Wayland, Asahi Vulkan.

## Resume Instructions

1. Read `glass/CLAUDE.md`, slop `CLAUDE.md`, `context/plans/RULES.md` (in full), `03_window_demo_scene.md`, slop `context/algo.md` § Kooima, README *The off-axis projection*.
2. Environment: Plan 01 done (`glassd --fake`, `glass-client`). A graphical Wayland session (the agent cannot "look" on its own — screenshots via `grim` and the human confirm gate step 7). A ruler for T6.
3. Ordering: T1 → T2 (math, testable headless) → T3 → T4 → T5 → T6 → T7 → T8. T2 and T3 are independent and may swap.
4. Restore the system state after the session (P2.4): no stray `glassd` / `glass-window`.
5. Commit per task as `[glass][P3][T<n>][<topic>] <summary>`, with **this tracker's row in the same commit**.

## Open Unknowns

- ~~Which adapter wgpu picks on Asahi (Asahi GPU vs llvmpipe)? (T1)~~ RESOLVED (T1): Apple M2 (G14G B0), Vulkan/Honeykrisp, Mesa 26.2.8 — not llvmpipe
- ~~Is `Mailbox` offered? (T1)~~ RESOLVED (T1): yes — [Mailbox, Fifo, Immediate] on Wayland; X11 adds FifoRelaxed
- ~~Does winit 0.30 `outer_position()` work on this Wayland compositor? (T1)~~ RESOLVED (T1): no on Wayland (unsupported); yes under X11
- ~~Physical visible size of the panel? (T6)~~ RESOLVED (T6): the spec size 290.3 x 181.4 mm (2560x1600 at 224 ppi) is right; the --debug-grid 10 cm lines measure 10 cm against a ruler (user, 2026-12-17)

## Progress

| # | Task | File / Module | Status | Notes |
|---|------|---------------|--------|-------|
| 1 | T1: Crate, window, device, present mode | `examples/window/src/{main,gpu}.rs` | done | Adapter: Apple M2 (G14G B0), Vulkan, Honeykrisp / Mesa 26.2.8 (not llvmpipe). Present modes [Mailbox, Fifo, Immediate] → Mailbox, Bgra8UnormSrgb, frame_latency 1. outer_position unsupported (Wayland). Clear colour verified by --capture readback of the presented image: (63,85,111) == sRGB(0.05,0.09,0.16), 1 unique colour. On-display LOOK + Esc: pending human (session locked by swaylock). |
| 2 | T2: Off-axis projection + invariant tests | `examples/window/src/offaxis.rs` | done | 6 tests pass (5 planned + eye-z clamp): symmetric centred frustum; eye +X → |l|>|r|; 4 screen corners → NDC ±1 and (0.03,−0.07,0) fixed for 3 eyes (1e-4); behind-glass follows eye, pop-out opposes; near→0, far→1. Mutation (flip eye.x sign in extents) → 3 fail. Module lives in a lib target (src/lib.rs) so it is not dead code before T4. |
| 3 | T3: Procedural meshes + scene | `examples/window/src/{mesh,scene}.rs` | done | 6 mesh/scene tests: unit normals + valid indices (5 generators); per-triangle winding == vertex normals (caught 4 orientation bugs, see pitfalls.md); room front edges == screen rect, depth 0.5; rounded box within half extents; scene objects inside room or ≤ +0.12 m in front, some pop out, some deep; animation moves ≥3 instances, normal matrices finite. |
| 4 | T4: Lighting pipeline | `examples/window/src/render.rs`, `shaders/` | done | Renders on Apple M2 / Honeykrisp: lit room, PCF shadows under/behind objects, 5 cm wall/floor grid, pop-outs in front. LOOKed at --capture readback (captures/window_2026-12-17_lit.png + 1:1 crop): no acne, no peter-panning, smooth MSAA edges. v1 gold read olive → added env reflection, knot 0.034→0.027 (v2). --no-shadows / --msaa 1 variants render correctly. On-display LOOK pending human (locked). |
| 5 | T5: Eye source, prediction, mouse, HUD | `examples/window/src/input.rs` | done | Socket path: with glassd --fake → 'connected', source=glass, eye (0.103,0.059,0.638) m on the Lissajous path; without glassd → mouse at (0,0,0.6); --mouse forces mouse. Window invariant LOOKed via --eye ±0.12 captures: front edges pinned to the frame border, back wall/deep objects follow the eye, pop-outs move opposite. 4 eye tests (mouse map/clamp, scroll, stale/recenter, EMA). Continuous sway, live mouse, M/R keys: pending human (locked → 1 frame). |
| 6 | T6: Screen config + cm grid check | `examples/window/src/config.rs`, `glass.example.toml` | done | Code complete earlier (see the previous note: [screen] from --screen-mm > --config > ./glass.toml > XDG; uncalibrated → WARN; --debug-grid 10 cm lines 881.5 px apart on the capture). Ruler check by the user 2026-12-17 with glass.example.toml: 'the red lines are 10cm' → spec-derived 290.3 x 181.4 mm confirmed. Plan item 'ruler-measure the visible area' done INDIRECTLY: the grid check, not a measurement of the panel edges (deviation recorded). |
| 7 | T7: Frame-time measurements | tracker Evidence | done | 9 runs (3 × default / --no-shadows / --msaa 1, 20 s fullscreen each, glassd --fake on a private socket, every run 'connected' source=glass, 0 skipped). Default: present interval p50 16.666 ms, p99 17.19–17.23 ms; CPU frame p99 0.13–0.15 ms → CONFIRMS (p99 ≤ 18.3 ms, CPU < 4 ms). No missed frames in any variant; present interval within noise across variants; CPU p50 0.088 → 0.074 ms without shadows or MSAA (encode cost only). GPU render time is hidden by vsync — unmeasured (Follow-up). No drift across the 9 consecutive runs (~3.3 min). |
| 8 | T8: Docs + harvest | `README.md`, `context/` | done | README: status line, Configuration ([screen] implemented, rest planned, uncalibrated warning + ruler check), layout (glass.example.toml/glass-capture/glass-probe/glass-window real), Building and running (glass-probe, glassd camera, glass-window + controls table; every flag checked against --help); no '-p window'. New context/wgpu.md (wgpu 31/winit 0.30/glam 0.34 facts) + map row; distilled.md: adapter/present mode, locked-session behaviour; 2 Open Questions (panel size, frame time). Deferred with T6/T7: measured panel size + frame-time results. |

**Status values**: `pending` | `in-progress` | `done` | `blocked` | `skipped` | `invalid` —
the last three always carry a reason in the row's Notes cell.

## Evidence

| Date | What ran (command / build / input) | Result | Runs | Spread / notes |
|------|------------------------------------|--------|------|----------------|
| 2026-12-17 ~00:27 local | `glass-window --config glass.example.toml --debug-grid --capture` → captures/window_2026-12-17_debuggrid.ppm; red-line pixel scan | 10 cm lines at x = 397.5 / 1279.0 / 2160.5 px (spacing 881.5, expected 881.50); y = 799.0 (centre 799.5) | 1 | geometry only — not a ruler measurement |
| 2026-12-17 ~07:50 local | `glassd --fake` (private socket) + `glass-window --bench 20` ×3, default (MSAA 4, shadows on), fullscreen 2559x1599, Mailbox, Apple M2/Honeykrisp; e10e48b; load 0.35–0.73, on AC; `captures/window_2026-12-17_default_{1,2,3}.txt` | CPU frame (acquire→present returned) p50 0.087–0.090 ms, p99 0.128–0.152 ms; present interval p50 16.666 ms, p99 17.19–17.23 ms, max 17.7–20.9 ms; ~1190 frames, 0 skipped, source=glass | 3 | CONFIRMS: present p99 ≤ 1.1 × 16.67 = 18.3 ms; CPU p99 ≪ 4 ms |
| 2026-12-17 | same, `--no-shadows` (`noshadows_{1,2,3}`) | CPU p50 0.073–0.074 ms, p99 0.107–0.149; present p50 16.666–16.667, p99 17.15–17.20, max 19.1–27.2 ms | 3 | present: within noise of default; CPU p50 −15 µs (outside spread — the shadow pass's encode cost) |
| 2026-12-17 | same, `--msaa 1` (`msaa1_{1,2,3}`) | CPU p50 0.073–0.076 ms, p99 0.123–0.163; present p50 16.666–16.667, p99 17.01–17.17, max 19.1–19.3 ms | 3 | present: within noise of default; CPU p50 −13 µs (outside spread). GPU time not measured: vsync-bound at 60 Hz in every variant |
| 2026-12-17 ~08:00 local | user: `glass-window --config glass.example.toml --debug-grid` (290.3 x 181.4 mm), ruler held to the M2 Air screen | user report: 'the red lines are 10cm' — the 10 cm grid matches the ruler within what they could read (the T6 bar is ±2 mm) | 1 (human check) | spec size confirmed for this panel; a direct ruler measurement of the lit area was not taken |

## Notes / Deviations
- **Scope drift (no re-scope):** T1 said `members += examples/*`; the workspace uses an explicit list since Plan 01 (a glob matching nothing is a hard error), so `"examples/window"` was added explicitly.
- **T1: session locked during the run (swaylock -c 220033 — grim returns (34,0,51) everywhere).** On Wayland winit only delivers RedrawRequested on frame callbacks, and a surface under the lock gets none, so exactly 1 frame renders. Added `--capture <ppm>` / `--capture-at` (copy of the presented swapchain image, COPY_SRC) so render output can still be LOOKed at; on-display checks (fullscreen, Esc, F toggle) are collected for the human.
- T1: wgpu 31 API drift vs older examples — `queue.present(frame)` (not `frame.present()`), `RequestAdapterOptions.apply_limit_buckets`, `get_mapped_range` returns Result, no `TextureFormat::is_srgb` (use `remove_srgb_suffix() != f`), `PipelineLayoutDescriptor.bind_group_layouts: &[Option<&BGL>]` + `immediate_size`, `multiview_mask`. Fullscreen surface on labwc is **2559x1599** (panel 2560x1600) — matters for T6 px→mm.
- **Key Fact correction (T4):** glam 0.34 *does* ship an off-axis frustum — `glam::camera::rh::proj::directx::frustum` (z ∈ [0,1], Y up = wgpu). The 2026-12-16 grep only looked for `Mat4::frustum_rh` (removed in 0.34; camera fns moved to `glam::camera::{rh,lh}::{proj::{opengl,vulkan,directx},view}`). Kept our hand-written matrix; new test `frustum_matches_glam_directx` proves they are equal.
- T4 design notes: the room shell is excluded from the shadow pass (it encloses the light; its ceiling would shade everything); shadow bind group is a separate group so the map is never bound while it is the depth attachment; wgpu 31 `TextureDescriptor` needs `texture_binding_view_dimension` (None = infer).
- T6: winit reports the monitor as **2559x1599** (same as the fullscreen surface) while DRM lists 2560x1600; px→mm uses winit's size, error ≤ 0.04 % (~0.1 mm across the panel) — negligible, recorded.
- **T6 deviation:** the plan asked for the visible area to be ruler-measured and committed. The user instead ran the --debug-grid ruler check against the spec-derived size and the 10 cm lines measured 10 cm; that confirms the spec size, so it stays in `glass.example.toml` with a dated 'checked' note rather than a new measured number.
- **T1 bug, found at close (2026-12-17):** pressing F (fullscreen ↔ windowed) often panicked: `wgpu error: Validation Error … In Texture::create_view failed / Texture with '<Surface Texture>' label has been destroyed` (user report). Cause: `Gpu::acquire` reconfigured the surface on `Suboptimal` while still holding the acquired texture; wgpu's `Surface::configure` destroys it (`wgpu-core-31.0.1/src/instance.rs:880`). Only under **X11** (the user's shell had winit pick XWayland): Mesa returns Suboptimal for the resized swapchain there; native Wayland never did (~1000 scripted toggles, 0 Suboptimal). Reproduced with `env -u WAYLAND_DISPLAY` + a temporary toggle hook: crash on the 2nd toggle, 2/2 runs. Fix: defer the reconfigure to `Gpu::after_present()`. After: 4 X11 runs, 731 toggles, 418 Suboptimal frames, 0 crashes; Wayland unchanged; screenshot after toggles correct (`captures/window_2026-12-17_x11_after_toggles.png`). The hook was not committed.
- **Windowing backend (2026-12-17, user request after the T1 crash):** the user's tmux panes predated the Wayland session (no WAYLAND_DISPLAY), so winit chose X11/XWayland. glass-window now prefers Wayland: `platform::choose` probes the compositor socket under XDG_RUNTIME_DIR, adopts it (sets WAYLAND_DISPLAY before the event loop) and forces winit's Wayland backend; X11 only when no compositor answers (warns with the reason) or with the new `--x11` flag. Live: set → wayland; unset → 'using the compositor at wayland-0', wayland; dead WAYLAND_DISPLAY → X11 + reason; --x11 → X11. 1 unit test (temp-dir sockets, live vs dead).

## Follow-ups

| Follow-up | Why | Lands in |
|-----------|-----|----------|
| ~~Live-tracking check of the illusion (real head, not `--fake`/mouse)~~ | DONE (user, 2026-12-17, during Plan 04 T8): live tracking gives the window effect with `mirrored = false`; the per-axis sign record stays with Plan 04 T8 | — |
| ~~Human on-display checks: fullscreen shows the scene (not just --capture), Esc exits, F toggles fullscreen~~ | DONE (2026-12-17): fullscreen screenshots at close; the user confirmed Esc and F. F crashed under X11 — fixed in c97c218 (deferred Suboptimal reconfigure), user-confirmed | — |
| ~~Human live checks for T5: with glassd --fake the scene sways continuously (screen-plane fixed, depth layers opposite); mouse moves the eye; wheel changes depth; M toggles source; R recenters; title HUD updates~~ | DONE (2026-12-17): two fullscreen screenshots 1.5 s apart show the sway with the front edges pinned; the user confirmed mouse + wheel, M, R and the title HUD | — |
| ~~Ruler check of --debug-grid (10 cells = 10.0 cm ± 2 mm) and the measured visible panel size into glass.example.toml (+ distilled.md)~~ | DONE (T6, 2026-12-17): the user's ruler check passed; the spec size is kept (panel edges not measured) | — |
| ~~T7 measurements: glassd --fake + `glass-window --bench 20` ×3 default, ×3 --no-shadows, ×3 --msaa 1 (cold and after 5 min warm), into Evidence; then harvest frame-time results into distilled.md/README~~ | DONE (T7, 2026-12-17): 9 consecutive runs over ~3.3 min, no drift; a separate 5-min-warm set was not run | — |
| GPU render time per frame (timestamp queries) | `--bench` measures CPU encode + present cadence; at 60 Hz vsync every variant hits 16.67 ms, so GPU cost and headroom are invisible | a later client/perf plan |

