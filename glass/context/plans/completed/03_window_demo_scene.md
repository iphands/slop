# Plan 03 — Demo client: a window into a lit 3D box room

> **Status**: done
> **Created**: 2026-12-16
> **Depends on**: Plan 01
> **Goal**: `glass-window`, a wgpu + winit client that renders a box room full of good-looking lit objects behind (and in front of) the screen through a Kooima off-axis projection. The eye position comes from the glass socket, or from the mouse when no tracker is running, so the monitor reads as a pane of glass.
> **Agent**: implementation agent

---

> **Before writing any code, re-read `context/plans/RULES.md` in full.**
> For historical context, completed plans live in `context/plans/completed/`.

---

## TL;DR

**What**: The first client (GOALS G5): a correct off-axis projection (unit-tested invariants),
a raster scene with real lighting (shadow map, Blinn-Phong/PBR-lite, fog, MSAA, tonemap), the
lowest-latency present mode the surface supports, client-side prediction, and a mouse fallback so it
is usable before tracking exists.

**Deliverables**:
1. `examples/window` (package `glass-window`): winit 0.30 `ApplicationHandler` + wgpu 31 renderer.
2. `offaxis.rs`: Kooima frustum + view from eye and physical screen rect; tests proving the
   window invariants.
3. Scene: gridded box room sized to the screen and receding 0.5 m behind it; glossy spheres,
   torus knot, rounded cubes and pillars at several depths, a few objects floating in front of
   the glass; gentle animation.
4. Lighting: one shadow-casting key light (2048² depth map, PCF), hemisphere ambient, rim term,
   distance fog, 4× MSAA, ACES-fit tonemap into an sRGB surface.
5. Input: glass socket (`glass-client::latest()` each frame + `predict_viewpoint`), mouse/scroll
   fallback, keys (F fullscreen, M mouse mode, R recenter, Esc quit), title-bar HUD (fps, frame ms,
   pose age, source).
6. Config: physical screen size via `--screen-mm W H` / `glass.toml` (no EDID on this panel).
7. Measured frame time (P1) and screenshots looked at.

**Estimated effort**: Large (2–3 days)

---

## Scope

**In**: `examples/window/`, workspace `members` += `examples/*`, `glass.example.toml` (screen
section only), README sections for the client, `context/`.
**Out**: changes to `glass-proto`/`glassd` (if the packet is wrong for the client: **stop**, record,
revise Plan 01's surface via a plan-gate change); text rendering/font crates (HUD goes in the window
title); glTF loading; stereo.

---

## Context

The whole product is the illusion; this client is where it is judged (GOALS G5, North star). README
*The off-axis projection* gives the math; slop `context/algo.md` § *Kooima Off-Axis Projection* has
the general form. Decided 2026-12-16 with the user: **raster with nice lighting**, not an SDF
raymarcher — cheap per frame (render time is in the motion-to-photon path) and the same shape as
the emulator/game clients that follow.

### Pre-Identified Bug/Issue

Feature work; no client exists:

```bash
$ ls glass/examples
ls: cannot access 'glass/examples': No such file or directory
```

### Prior Measurements

| Source | Metric | Result | Runs | Spread |
|--------|--------|--------|------|--------|
| Plan 01 tracker Evidence | fake-source recv−publish latency (what the client adds on top of) | (filled by Plan 01) | ≥ 3 | — |

### Why raster + Kooima (and title-bar HUD)

Rejected: **SDF raymarch** (user decision 2026-12-16; GPU cost per pixel at 2560x1600 on Asahi).
**Rotating a normal perspective camera by head angle** — gives parallax but not the window effect:
objects on the screen plane would move; README *Writing a client* keeps it only as the fallback
for programs that can't take an asymmetric frustum. **glyphon/wgpu_text HUD** — a font stack for
four numbers; the window title shows them for free.

### Key Facts

| Fact | Value | How confirmed |
|---|---|---|
| wgpu latest | 31.0.1 (MSRV 1.87) | `cargo info wgpu` 2026-12-16 |
| winit stable | 0.30.13 (0.31 is beta → not used); API is `ApplicationHandler` | `cargo info winit@0.30`; `winit-0.30.13/src/application.rs:8` |
| `PresentMode::Mailbox`/`Immediate` crash if unsupported → must choose from `surface.get_capabilities().present_modes` | | `wgpu-types-31.0.1/src/surface.rs:832` |
| `desired_maximum_frame_latency` → Vulkan swapchain image count = value + 1 | set 1 for latency (2 if it stutters — measure) | `wgpu-types-31.0.1/src/surface.rs:856` |
| glam 0.34 has **no** `frustum_rh` → write our own off-axis matrix (wgpu clip z ∈ [0,1]) | | `grep -rln "fn frustum_rh" glam-0.34.3/src` → no hits, 2026-12-16 |
| Vulkan ICD for the M2 GPU | `asahi_icd.aarch64.json` installed; whether wgpu picks it (vs `lvp` llvmpipe) | ICD listed 2026-12-16; adapter name **unconfirmed — confirm in T1** (log `adapter.get_info()`) |
| Display | eDP-1 2560x1600, **EDID empty** → physical size must be configured | `/sys/class/drm/card2-eDP-1/{modes,edid}` (0 bytes) 2026-12-16 |
| Physical panel size of this M2 Air | unconfirmed (13.6" class) | T6 measures with a ruler and records in `glass.example.toml` comment + distilled.md |
| Session | Wayland (`wayland-0`); windows can't read their own position → windowed mode assumes the window is centred; fullscreen is the accurate mode | `echo $XDG_SESSION_TYPE` 2026-12-16; winit docs: `outer_position` unsupported on Wayland (unconfirmed for 0.30 — confirm in T1) |
| Screenshot tool | `grim` present | `command -v grim` 2026-12-16 |

---

## Step-by-Step Tasks

### Wave 1 — math + window (exits when a fullscreen window clears to a colour at the chosen present mode)

### T1: Crate, window, device, surface, present-mode choice

**File**: `Cargo.toml` (members += `examples/*`; deps `wgpu = "31"`, `winit = "0.30"`, `glam = "0.34"`, `pollster = "1"`), `examples/window/{Cargo.toml,src/main.rs,src/gpu.rs}` (new)

**What to do**: Start the plan (Status/SERIES/tracker start date). `ApplicationHandler` app: create
the window on `resumed`; wgpu instance (Vulkan backend preferred), adapter `HighPerformance`, log
`adapter.get_info()` (name, backend, driver). Surface config: sRGB format; present mode = first of
`[Mailbox, Immediate, Fifo]` present in capabilities (log choice);
`desired_maximum_frame_latency = 1`. Handle resize/scale-factor; `Esc` quits; `F` toggles
borderless fullscreen (default fullscreen). Clear to a colour; request redraw continuously
(`about_to_wait` → `request_redraw`). Record whether `outer_position()` works on this Wayland
session (Key Fact).

**Verify**:
```bash
cargo run -q --release -p glass-window 2>&1 | head -5    # → adapter line names the Apple/Asahi GPU (not llvmpipe), present mode logged
# LOOK: fullscreen window cleared to the colour; Esc exits cleanly (gate step 7)
cargo fmt --all --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace
```

**Commit**: `[glass][P3][T1][window] add glass-window: winit app, wgpu device/surface, lowest-latency present mode choice`

### T2: Off-axis projection module with invariant tests

**File**: `examples/window/src/offaxis.rs` (new)

**What to do**: `pub struct Screen { w_m: f32, h_m: f32 }` (centre = origin, +Z toward viewer).
`pub fn off_axis(screen, eye: Vec3, near, far) -> (Mat4 /*proj*/, Mat4 /*view*/)`: README formula,
proj written explicitly for wgpu clip space (z ∈ [0,1], right-handed, camera looks −Z); view =
`translate(-eye)`. Clamp `eye.z ≥ 0.05` m. Tests:
1. centred eye → symmetric frustum (`l == −r`, `b == −t`);
2. eye shifted +X → `|l| > |r|`;
3. **window invariant**: any world point on the screen plane (z = 0), e.g. the four corners and
   (0.03, −0.07, 0), maps to the same NDC x,y for eyes (0,0,0.6), (0.2,0.1,0.5), (−0.15,0,0.9) — and
   the corners land exactly on NDC ±1;
4. parallax sign: when the eye moves +X, a point behind the glass (z = −0.3) moves +X in NDC
   (projection factor `ez/(ez−pz)` < 1) and a point in front (z = +0.1) moves −X (factor > 1);
5. depth: near plane → 0, far → 1.

**Verify**:
```bash
cargo test -p glass-window offaxis 2>&1 | grep 'test result'   # → ok, 5 passed
cargo fmt --all --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace
```

**Commit**: `[glass][P3][T2][window] add Kooima off-axis projection with screen-plane invariance and parallax tests`

### Wave 2 — the scene (exits when the lit room renders and screenshots look right)

### T3: Procedural meshes + scene graph

**File**: `examples/window/src/mesh.rs`, `src/scene.rs` (new)

**What to do**: Generators with normals: UV sphere, rounded box, torus knot (p=2,q=3, tube),
cylinder pillar, room shell (5 inward-facing quads: floor, ceiling, back, left, right) sized to
the screen rect and `depth = 0.5 m`. One vertex/index buffer pair per mesh, uploaded once. Scene =
list of `Instance { mesh, model: Mat4, material: { base_color, roughness, metallic, emissive } }`:
~10 objects at depths z ∈ {+0.08 (pop-out), −0.05, −0.15, −0.3, −0.45}; a pleasing palette (warm
key objects against a cool room). Animation: slow rotation of the knot and a bob on two spheres
(time-based, no allocation per frame). Unit test: generated normals are unit length and the room's
front edges coincide with the screen rect.

**Verify**:
```bash
cargo test -p glass-window mesh 2>&1 | grep 'test result'   # → ok
cargo fmt --all --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace
```

**Commit**: `[glass][P3][T3][window] add procedural meshes (sphere, rounded box, torus knot, pillar, room) and scene layout`

### T4: Lighting pipeline

**File**: `examples/window/src/render.rs`, `src/shaders/{shadow.wgsl,lit.wgsl}` (new)

**What to do**: Passes per frame: (1) shadow depth pass from a directional key light (2048², front
face culling, slope bias); (2) main pass, 4× MSAA colour + depth, into an HDR `Rgba16Float` target
(or straight to the surface if HDR resolve costs too much — measure, P1); shading = GGX-lite
specular + Lambert, hemisphere ambient, rim light, 3×3 PCF shadows, exponential distance fog
toward the room colour, procedural grid lines on room walls (`fwidth`-antialiased); (3) resolve +
ACES-fit tonemap + gamma into the sRGB surface. Uniforms: one camera UBO (proj, view, eye), per-
instance data in a storage buffer written once per frame with `queue.write_buffer` (pre-sized).

**Verify**:
```bash
cargo run -q --release -p glass-window -- --mouse   # LOOK: lit room, shadows under objects, grid on walls, no acne/peter-panning
grim captures/window_$(date +%F)_lit.png            # screenshot taken while it runs; open and inspect (gate step 7)
cargo fmt --all --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace
```

**Commit**: `[glass][P3][T4][window] add shadow-mapped PBR-lite lighting, fog, wall grid, MSAA and ACES tonemap`

### Wave 3 — input + polish (exits when the fake tracker drives a convincing window)

### T5: Eye source — socket, prediction, mouse fallback, keys, HUD

**File**: `examples/window/src/input.rs` (new), `src/main.rs`

**What to do**: `EyeSource::{Glass(Subscriber), Mouse}`. Each frame: `Glass` → `latest()`; if the
newest packet has `FACE`, eye = `predict_viewpoint(now + est_present_delay)` where
`est_present_delay` = EMA of measured frame interval (one frame for Mailbox/Fifo); pose older than
200 ms → hold last eye and show `stale` in HUD; no daemon at start or `M` pressed → `Mouse`:
cursor maps to eye x/y over ±0.15 m, scroll changes z in [0.3, 1.2] m (default 0.6). Reconnect to
the socket every 2 s while in auto mode. `R` = recenter (store offset so the current eye becomes
(0,0,z)). Window title every 250 ms: `glass-window | 60 fps | 4.1 ms | pose 9.8 ms | glass`.

**Verify**:
```bash
target/release/glassd --fake & GP=$!; cargo run -q --release -p glass-window; kill $GP
# LOOK: scene sways with the Lissajous path; objects on/near the screen plane stay put while deep objects swing and pop-out objects swing the other way; title shows source=glass and pose age
cargo run -q --release -p glass-window      # without glassd → title shows source=mouse; moving the mouse gives the same effect
cargo fmt --all --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace
```

**Commit**: `[glass][P3][T5][window] add glass socket eye source with prediction, mouse fallback, recenter and title HUD`

### T6: Screen geometry config + physical calibration check

**File**: `glass.example.toml` (new — `[screen]` only), `examples/window/src/config.rs` (new); add `serde = { version = "1", features = ["derive"] }`, `toml` to workspace deps

**What to do**: Load `[screen] width_mm, height_mm` from `--config <path>` / `./glass.toml` /
`$XDG_CONFIG_HOME/glass/glass.toml`; `--screen-mm W H` overrides; absent → warn and use a default
labelled "uncalibrated". Measure this panel's visible area with a ruler and put it in
`glass.example.toml` with a comment (`measured 2026-..-.. on M2 Air eDP-1`). Windowed mode: the
window's physical rect = window px × (screen mm / monitor px), assumed centred (Wayland, T1 fact).
Add a `--debug-grid` overlay that draws a 1 cm grid **on the screen plane**: if the configured size
is right, a ruler held to the screen matches the grid.

**Verify**:
```bash
cargo run -q --release -p glass-window -- --config glass.example.toml --debug-grid
# LOOK + ruler: 10 grid cells == 10.0 cm on the glass (±2 mm); record the measured error in Evidence
cargo fmt --all --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace
```

**Commit**: `[glass][P3][T6][window] add physical screen config, debug cm grid on the glass plane, measured M2 panel size`

### T7: Measure frame time and motion-to-photon contributors (P1)

**File**: `examples/window/src/main.rs` (stats print on exit), tracker Evidence, `captures/`

**What to do**: Environment check (P1.5). On exit print CPU frame time (input→submit) p50/p99 and
present interval p50/p99 over the session; `--bench <seconds>` runs fullscreen with `--fake`
input then exits. 3 runs each: shadows on/off, MSAA 4×/1× (one change at a time, P1.4).

**Verify**:
```bash
target/release/glassd --fake & GP=$!; for i in 1 2 3; do target/release/glass-window --bench 20 | tee captures/window_$(date +%F)_default_$i.txt; done; kill $GP
# → p50/p99 frame time and present interval per run; Evidence rows with spread
```

**Expected observation**:
- **Confirms if**: present interval p99 ≤ 1.1 × display refresh period and CPU frame time p99 < 4 ms at 2560x1600 on the M2.
- **Refutes if**: missed frames (present interval p99 ≥ 2 × refresh period) in the default config → drop to the cheaper variant and record which knob mattered.
- **Within noise if**: variant deltas inside the 3-run spread — say "within noise" (P1.2).

**Commit**: `[glass][P3][T7][window] add --bench frame-time stats; record frame/present timings (3 runs per variant)`

### T8: Docs and harvest

**File**: `README.md`, `context/distilled.md`, `context/pitfalls.md`, `../../context/high_level.md` (only if a dependency decision changed)

**What to do**: README: *Building and running* uses `-p glass-window` (replaces `-p window`);
*Repository layout*; a short *Demo controls* table; *Configuration* `[screen]` true for what is
implemented. `distilled.md`: chosen present mode + adapter on Asahi, Wayland window-position fact,
measured panel size, frame-time results `[LIVE]`. Multi-attempt bugs → `pitfalls.md`.

**Verify**:
```bash
grep -n 'p window\b' README.md     # → no hits
cargo fmt --all --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace
```

**Commit**: `[glass][P3][T8][docs] document glass-window usage/controls/config; harvest wgpu/Asahi/Wayland findings`

---

## Critical Files

| File | Change | Priority |
|------|--------|----------|
| `examples/window/src/offaxis.rs` | *new* — the window math; tests prove the illusion's invariants | P0 |
| `examples/window/src/render.rs`, `shaders/*.wgsl` | *new* — lighting pipeline | P0 |
| `examples/window/src/gpu.rs`, `main.rs` | *new* — device, surface, present mode, app loop | P0 |
| `examples/window/src/input.rs` | *new* — socket/mouse eye source + prediction | P0 |
| `examples/window/src/mesh.rs`, `scene.rs` | *new* — procedural objects | P1 |
| `examples/window/src/config.rs`, `glass.example.toml` | *new* — physical screen size | P1 |
| `Cargo.toml` | members + wgpu/winit/glam/pollster/serde/toml deps | P1 |
| `README.md`, `context/distilled.md` | update | P1 |

---

## Open Questions / Risks

1. **Is the effect above noise?** — ANSWERED (T7): present interval within noise across variants; CPU p50 −15 µs without shadows/MSAA is outside the spread. Frame-time variant comparisons need 3 runs each; deltas inside
   the spread are "within noise".
2. **Does it survive a restart?** — DEFERRED: 9 consecutive bench runs (~3.3 min) showed no drift; a separate cold vs 5-min-warm set was not run. GPU clocks/thermal state on the fanless M2 change frame time;
   re-run T7's default variant cold and after 5 min warm, record both.
3. **Risk: wgpu picks llvmpipe instead of the Asahi GPU.** — RESOLVED (T1): Honeykrisp on the M2 GPU. *Mitigation*: T1 logs the adapter;
   force `HighPerformance` + Vulkan backend; if still software, stop and record (SERIES constraint).
4. **Risk: Mailbox not offered on Asahi/Wayland → Fifo adds up to a frame of latency.** — RESOLVED (T1): Mailbox offered and used.
   *Mitigation*: log the capability list; prediction (`est_present_delay`) compensates; record which
   mode was used in Evidence.
5. **Risk: wrong physical screen size makes the world "swim".** — RESOLVED (T6): ruler check passed on the spec size. *Mitigation*: T6 ruler check with
   the on-glass cm grid.
6. **Question: mono only — which eye?** `viewpoint` (eye midpoint) per README. Dominant-eye offset —
   deferred — revisit once live tracking exists.
7. **Risk: prediction overshoot makes motion wobble.** *Mitigation*: `dt` clamp is in
   `glass-proto` (≤ 50 ms); `--no-predict` flag for A/B; decide after live tracking.

---

## Verification Checklist

- [x] T1: adapter log names the Asahi GPU; present mode logged; fullscreen clear colour seen
- [x] T2: `offaxis` tests 5 passed, incl. screen-plane invariance across 3 eye positions
- [x] T3: mesh tests pass (unit normals, room edges == screen rect)
- [x] T4: screenshot shows lit room with shadows + wall grid; inspected (file in `captures/`)
- [x] T5: with `glassd --fake`, screen-plane objects stay fixed while depth layers parallax in opposite directions; mouse fallback works without glassd
- [x] T6: debug grid matches a ruler within ±2 mm per 10 cm; measured panel size committed in `glass.example.toml` — 2026-12-17: user ruler check, 10 cm lines = 10 cm; the spec size is kept with a 'checked' note (**'measured panel size' as written: done indirectly**, see tracker Notes)
- [x] T7: Evidence has frame time + present interval p50/p99 for 3 runs × variants — 2026-12-17: 9 runs, present p99 17.0–17.2 ms, CPU p99 ≤ 0.16 ms
- [x] T8: README commands run as written; `-p window` gone
- [x] All: the project gate (Rule A) passes on the final commit (steps 1–5 and 7) — 4f2116e: 109 tests, C ABI, IPC check ok, fullscreen screenshot on Wayland
- [x] All: findings harvested into `context/` (Rule D) — bytes on disk, re-read (wgpu.md, distilled.md, pitfalls.md; T8 + T6/T7 + the T1 crash fix)
- [x] All: plan + tracker `git mv`'d to `completed/`, `SERIES.md` marked done (Rule C)
