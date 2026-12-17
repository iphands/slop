# Plan 07 — Debug world view: dummy user + laptop, view switching and PiP in glass-window — Tracker

## Overview

- Status: 100% complete (9/9 tasks)
- Start date: 2026-12-17
- Plan: `context/plans/completed/07_world_debug_view.md`
- Evidence: `captures/window_<date>_p7*.{ppm,txt}` (gitignored); M2 Air, Asahi, labwc/Wayland, fullscreen 2559x1599, `glassd --fake` unless a row says live camera

## Resume Instructions

1. Read `../CLAUDE.md` (slop), `CLAUDE.md`, `context/plans/RULES.md` (in full), then
   `07_world_debug_view.md`. Before T5–T7 also read `context/wgpu.md` (wgpu 31 API drift, Suboptimal
   reconfigure) and the `context/pitfalls.md` entries *Procedural mesh winding* and
   *`cargo build && ./daemon &`*.
2. Environment: Wayland session unlocked for live/human checks (a locked session renders 1 frame,
   use `--capture`); `glassd --fake` for every scripted run; the real camera + a face only for T8's
   live check. Use the private-socket pattern from Plan 03 if another `glassd` is running.
3. Ordering: Wave 1 (T1–T4) is pure and may go in any order, but T4 needs T2's `DummyPose` and T3's
   `CameraGeom`. T5's **baseline bench runs before any T5 code change**. T6 needs T4 + T5; T7 needs
   T6; T8 needs T7; T9 last.
4. Restore the system state after the session (P2.4): stop only the `glassd` you started; no
   governor/affinity changes in this plan.
5. Commit per task as `[glass][P7][T<n>][<topic>] <summary>`, with **this tracker's row in the same
   commit**. T1's commit also flips the plan + SERIES row to `in-progress` and sets Start date.

## Progress

| # | Task | File / Module | Status | Notes |
|---|------|---------------|--------|-------|
| 1 | T1: View layouts, keys and `--view` | `examples/window/src/view.rs`, `main.rs` | done | 5 `view_` tests pass (key sequences, parse, inset rect at 2559x1599/1280x800, tiny windows); `--view world`/`pip-swapped` log `view=…` at start; bad value rejected. Live key presses → T7 human check (no key injector here) |
| 2 | T2: Dummy pose source | `examples/window/src/world.rs`, `input.rs` | done | 4 `world_pose` tests (verbatim copy, derived eyes + bad quat, hold-freeze, mouse). Live: `--fake` → `tracked=true`, raw fields moving; no glassd → `tracked=false`, eyes at (±0.0315, 0, 0.6). Pose logged at debug until T6 reads it |
| 3 | T3: Read `[camera]` geometry in glass-window | `examples/window/src/config.rs` | done | 3 `config_camera` tests (same inputs/expectations as glass-track's config tests): example → 70°, (0, 96.7, 0) mm, 0°; explicit keys; range; lookup. Live start-up log for the example file and a custom one (66°, (0,110,4) mm, 8°, configured) |
| 4 | T4: World geometry and the fixed observer camera | `examples/window/src/world.rs`, `mesh.rs` | done | 6 new `world_` tests (frustum through corners + far end on the back wall, cone apex/vfov 55.4°/tilt sign, nose toward screen + right turn → +X, eyeballs exact, observer sees corners/head/far end with +X still right, base flat at hinge) + `quad` in the mesh winding tests. Nothing on screen until T6 |
| 5 | T5: Offscreen real view + compose pass | `render.rs`, `compose.rs`, `shaders/compose.wgsl`, `main.rs` | done | Captures (1200x900 window, `--fake`) of real/world/pip/pip-swapped LOOKed at; pixel scan: border x 880–1183, y 16–244 = `inset_rect` exactly. **Bench (baseline + after) deferred by the user** — see Follow-ups |
| 6 | T6: World renderer | `render_world.rs`, `render.rs`, `shaders/lines.wgsl`, `shaders/screen_tex.wgsl`, `world.rs`, `main.rs` | done | Captures `p7_world_{a,b}` (1.5 s apart: dummy moved, laptop screen parallax changed) and `p7_t6_{world,pip-swapped}` LOOKed at: live room on the lid, frustum to corners + x-ray into the room, cone from the bezel, untracked torso grey. Extraction A/B: real view at fixed eye, 62/1.08 M px differ > 8 (animation) |
| 7 | T7: PiP layouts end to end + gate step 7 | `main.rs`, `context/plans/RULES.md` | done | Captures of all four layouts with `--fake` (`source="glass"`, glassd b7b07d1-dirty) LOOKed at; inset scan exact; RULES gate step 7 names the views. Human (2026-12-17, da65da5, real camera): "keys all work" — 1/2/P/Tab, F and resize |
| 8 | T8: Measure the modes and check the dummy against a real head | tracker Evidence | done | Live: user "dummy follows my head correctly" + "title switch confirmed" (no-face on leaving the view). Bench on AC, 3 interleaved rounds: real within noise of pre-T5 (CPU p50 0.087–0.092 vs 0.085–0.091 ms); world +0.045 ms, pip +0.05–0.065 ms CPU p50; every layout present p99 ≤ 17.51 ms (< 18.3) — CONFIRMS. A first set straddled a battery→AC change and was discarded |
| 9 | T9: Document and harvest | `README.md`, `context/pitfalls.md` | done | README: keys rows (T1/T6), `--view` example, *World view* paragraph (tracked vs config vs cosmetic; cost not measured yet), layout + roadmap lines. `glass.example.toml` `[camera]` comment landed in T3. Harvest: distilled.md (T2), patterns.md (T6), pitfalls.md (SIGPIPE'd glassd, T7) |

**Status values**: `pending` | `in-progress` | `done` | `blocked` | `skipped` | `invalid` —
the last three always carry a reason in the row's Notes cell.

## Evidence

| Date | What ran (command / build / input) | Result | Runs | Spread / notes |
|------|------------------------------------|--------|------|----------------|
| 2026-12-17 ~11:57–12:01 local | T8 bench (P1): private `glassd --fake` (log: alive at end, `clients=1`, 20fa8cc) + `--bench 20` fullscreen 2559x1599, Mailbox, Apple M2, MSAA 4, shadows on; 3 rounds interleaved before_real (e11af50 build, scratchpad) / real / world / pip (20fa8cc); **AC for all 12 runs** (`power.txt`), load1 1.27 → 1.08, no other CPU users; `captures/p7_bench_2026-12-17_ac/` | **before real** CPU p50 0.085–0.091, p99 0.134–0.154; present p50 16.666, p99 17.16–17.19, max 19.1–24.4 ms. **after real** CPU p50 0.087–0.092, p99 0.124–0.143; present p99 17.17–17.19, max 19.0–24.5 | 3 + 3 | real-only: **within noise** of pre-T5 (ranges overlap) — T5 left the direct path unchanged; also inside Plan 03's AC range (CPU p50 0.087–0.090) |
| 2026-12-17 | same set: `--view world` | CPU p50 0.131–0.135, p99 0.218–0.271; present p50 16.666, p99 17.18–17.40, max 17.5–19.7 ms | 3 | +0.04–0.05 ms CPU p50 over real (outside spread: one extra scene encode + compose); present p99 < 18.3 ms → 60 Hz held. 0 skipped frames |
| 2026-12-17 | same set: `--view pip` | CPU p50 0.135–0.156, p99 0.198–0.301; present p50 16.665–16.666, p99 17.17–17.51, max 17.4–21.2 ms | 3 | +0.05–0.065 ms CPU p50 over real; present p99 < 18.3 ms. GPU time still unmeasured (vsync-bound, Plan 03 Follow-up) |
| 2026-12-17 ~11:51–11:55 local | discarded set `captures/p7_bench_2026-12-17_mixedpower/` (same commands) | — | 12 | **discarded**: the charger attached at 11:53:26 (kernel `macsmc … Elec Cause`) mid-round 2; battery and AC runs mixed (P1.4) |
| 2026-12-17 | T8 live check — same session as T7: `glassd` on apple-isp + `glass-window --view pip-swapped`, user moved/turned their head; later leaned out of view | user: "dummy follows my head correctly"; "title switch confirmed" | 1 (human) | per-axis results not itemised by the user |
| 2026-12-17 | T7 human check — user ran `glassd` (camera) + `glass-window --windowed --view pip-swapped` at da65da5; pressed 1/2/P/Tab, F, resized | user: "keys all work" | 1 (human) | no hitch/crash reported |
| 2026-12-17 | T7: gate step 7 loop — `glassd --fake` (log to file; alive at the end) + `glass-window --windowed --view {real,world,pip,pip-swapped} --capture captures/window_2026-12-17_p7_<v>.ppm` | all four correct by eye (tiled grid); border x 880–1183, y 16–244 in both PiP layouts; eye source `glass` in every run | 1 per layout | — |
| 2026-12-17 | T6: render-helper extraction A/B — `glass-window --windowed --eye 0.05 0.02 0.6 --capture` with the T5 binary vs the T6 binary (scratchpad copies) | mean abs diff 0.0045/255, max 62, 62 of 1 080 000 px differ by > 8 (the animated knot/bobbing spheres at a slightly different t) | 1 | the room renderer's output is unchanged |
| 2026-12-17 | T5: `glassd --fake` (private socket) + `glass-window --windowed --view {real,world,pip,pip-swapped} --capture captures/window_2026-12-17_p7t5_<v>.ppm`, build e11af50-dirty; pixel scan (`scan.py`, scratchpad) | window 1200x900; inset border x 880–1183, y 16–244; placeholder inside 882–1181 × 18–242; `world`/`pip-swapped` main = placeholder; `real` has no border | 1 per layout | geometry check, not a measurement |

## Notes / Deviations

- **T1:** live 1/2/P/Tab presses not exercised by the agent: no `wtype`/`ydotool` on the box (`which` 2026-12-17), never install tools unasked. The key → `Layout::on_key` wiring is four match arms; the transitions are unit-tested; the human presses the keys in T7 (already in T7's Verify).
- **T2 (plan premise corrected):** the plan put the untracked dummy's head "9 cm behind the render eye" (fake's convention). The real tracker's `head_pos` is the canonical-face origin, 3.5 cm behind / 2.6 cm below the eyes (`models/canonical_face_model.obj`, now in `distilled.md`). `EYE_MID_IN_HEAD = (0, 0.026, −0.035)` is used for both derived cases; T4 anchors the drawn head on the eyes, not on `head_pos`.
- **T2:** `EyeSample.pose` has no reader until T6; it is logged at `debug` with the title HUD update (`RUST_LOG=glass_window=debug`) so clippy's dead-field lint passes and the pose is observable.
- **T3 (deviation from the plan's After):** not "`resolve_mm` returns the text": a separate `resolve_camera` with glass-track's lookup (first existing file, explicit must exist, bad file = error) and glass-track's default height source (the file's `[screen] height_mm`, else 181.4 — *not* `--screen-mm`), so the cone shows what glassd assumes. `resolve_mm` skips files without `[screen]`; glassd does not — the camera resolver follows glassd.
- **T4:** `WorldFrame` holds fixed arrays (12 parts, 48 line vertices), so "no reallocation" holds by construction; the planned capacity test was dropped as vacuous. Observer moved from the plan's (−0.75, 0.45, 1.25)/40° to (−0.75, 0.55, 1.25)/45° so the frustum's far end (z = −0.5) fits — first guess, LOOK in T6. The drawn head is anchored on the eyes + `head_quat` (head centre = eyes + q·(0, −0.005, 0.08)), never on `head_pos` (T2 note).
- **T8:** the first bench set is discarded, not averaged in: the user plugged in the charger mid-round 2 (11:53:26), so it mixed battery and AC runs. Rerun on AC with a per-run power log. Observed extra CPU for world/pip (~0.05 ms) is about half the plan's "~0.1 ms" guess.
- **T7 (corrected 2026-12-17, after T9):** the first capture loop (`glassd --fake 2>&1 | grep -m1 … &`) was *believed* invalid — a `[1]+ Done` line was read as glassd dying of SIGPIPE — and was rerun with glassd logging to a file + `kill -0`. **That belief was wrong:** a reproduction (`glassd --fake | grep -m1` → glassd still alive after 7 s and served `glass-cat --count 10`, exit 0) shows glassd survives (Rust ignores SIGPIPE; tracing drops EPIPE writes); the `Done` line was the loop's own `kill`. The rerun's evidence stands either way. Commits 3b342fe and 4be45ad recorded the wrong mechanism; fixed in both pitfalls files. `fit_to_window`'s same-size branch no longer resizes the room renderer: `App::render` sizes every target per frame (one allocation per resize, not two). Open Question 4 settled: `--bench` already honours `--view` (it only forces fullscreen + exit time).
- **T6:** the world view adds a **desk** part (13 parts, not 12) for grounding. First look: torso a heavy block and desk under the user → torso shrunk (36 × 16 × 18 cm), desk front edge pulled to the user, observer backed off to (−0.85, 0.62, 1.40)·k. Lines are drawn twice (depth `Always` at 0.45× intensity, then `LessEqual` at 1.6×) so the frustum's part behind the opaque lid — inside the virtual room — stays visible. The laptop screen samples the real view's compose bind group (same texture + sampler layout), rendered earlier in the same encoder.
- **T5: performance runs deferred (user, 2026-12-17: "defer real perf testing … just continue on with development").** The pre-T5 baseline was not taken: at the attempt, load1 was 7.5 (another session's `rustc`) and the box was on battery (`/sys/class/power_supply/*/online` = 0) — P1.5 forbids measuring under that state anyway. The baseline is still recoverable: build `e11af50` (pre-T5) for the before runs. `Full(Real)` is structurally unchanged (same `Renderer::render` to the surface; added per frame: one `size()` compare and one `match`).
- **T1:** the 16 px margin is measured to the inset's **border** (outer edge), not its content: content x = W − 16 − 2 − w. At 2559x1599 the content is 640x400 at (1901, 18).

## Follow-ups

| Follow-up | Why | Lands in |
|-----------|-----|----------|
| ~~Cone-exit check: lean out of the webcam's view and confirm the head leaves the cyan cone as tracking drops (`glass (no face)`)~~ | DONE (user, 2026-12-17): "title switch confirmed" | — |
| ~~Real-only bench before/after T5 (`e11af50` vs post-T5, `--bench 20` ×3 each, quiet box on AC) and the per-layout benches~~ | DONE (T8, 2026-12-17, AC): real within noise; world/pip hold 60 Hz | — |
| GPU time per layout (timestamp queries) | every layout is vsync-bound at 60 Hz, so GPU headroom stays invisible (same gap as Plan 03) | a later client/perf plan |
| One shared parser for `glass.toml` (`[screen]`, `[camera]`, `[filter]`) | after T3 two crates parse `[camera]` with mirrored defaults (Open Question 6) | Plan 06 (Calibration) |
