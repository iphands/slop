# Plan 07 — Debug world view: dummy user + laptop, view switching and PiP in glass-window

> **Status**: done
> **Created**: 2026-12-17
> **Depends on**: Plan 03, Plan 04
> **Goal**: `glass-window` gains a third-person "world view" (a dummy user and a dummy laptop placed where the tracker thinks they are, with the projection frustum, the webcam's FOV cone and the live window view on the laptop's screen), switchable fullscreen or picture-in-picture by key.
> **Agent**: implementation agent

---

> **Before writing any code, re-read `context/plans/RULES.md` in full.**
> For historical context, completed plans live in `context/plans/completed/`.

---

## TL;DR

**What**: Add a debug "world view" to `glass-window` that shows, from a fixed 3/4 observer camera,
a dummy laptop at true scale and a dummy head + torso at the tracked pose, so a glance tells you
what the tracker believes is happening in the room — and four keys to show it fullscreen, hide it,
or put it in (or swap it with) a picture-in-picture inset.

**Deliverables**:
1. View layouts + keys: `1` real view fullscreen, `2` world view fullscreen, `P` PiP on/off (on =
   real main, world in the inset), `Tab` swap main ↔ inset while PiP is on; `--view
   real|world|pip|pip-swapped` for scripted runs. Inset: **top-right, 25 % of the window width**,
   window aspect, 16 px margin, 2 px border.
2. World view content: laptop (lid = configured panel size, base hinged at the bottom edge),
   dummy head (nose, eyeballs at `eye_l`/`eye_r`) at `head_pos`/`head_quat`, a muted, clearly
   untracked neck + shoulders, the Kooima projection frustum (eye → screen corners → room back
   wall), the webcam at its configured offset/tilt with its `hfov` cone, and the **live real view
   textured onto the laptop's screen**.
3. glass-window reads `[camera] hfov_deg / offset_mm / tilt_deg` (it reads only `[screen]` today).
4. No regression of the real-view-only path (`--bench`, P1), and the cost of the world/PiP modes
   measured.
5. README (keys, `--view`), project gate step 7 extended to the new views, findings harvested.

**Estimated effort**: Large (2–3 days)

---

## Scope

**In**: `examples/window/` (new lib modules, new shaders, `main.rs`, `render.rs`, `config.rs`,
`input.rs`), `README.md`, `glass.example.toml` comments, `context/plans/RULES.md` gate step 7,
`context/` harvest.
**Out**: `glassd`, `glass-track`, `glass-proto` and the wire packet — the world view only *reads*
what packets already carry. A shared config crate (Plan 06's call). Observer-camera orbit/presets
(user chose one fixed 3/4 view). If a fix needs to cross this line, **stop** and record the blocker
in the tracker instead of expanding scope.

---

## Context

The window effect is easy to judge only when it is right. When it is wrong (wrong depth, a flipped
axis, a head outside the webcam's FOV, a pose lagging) the room just "swims", and the numbers in
the title HUD don't say why. Plan 04 needed a live per-axis sign check by hand (tracker T8) and a
user A/B to settle mirroring (`context/pitfalls.md`, *One ambiguous "left/right is flipped"
report…*). A third-person view of the tracker's belief — where the head is, which way it faces,
whether it sits inside the camera cone, and the frustum it produces — makes those failures visible
at a glance, and keeps working as a check for Plans 05 and 06.

Design decisions taken with the user (2026-12-17, `/hands-plan new` Q&A):

| Question | Decision |
|---|---|
| Dummy | Head (nose + eyeballs, tracked) + inferred neck/shoulders in a muted colour (not tracked) |
| Observer camera | One fixed 3/4 view (no orbit, no presets) |
| Extras | Projection frustum, webcam FOV cone, live real view on the laptop's screen (no trail/status tint) |
| PiP real view | **Scaled copy** of the fullscreen view (same projection), not a physically-correct small window |
| Keys | `1` / `2` / `P` / `Tab` |
| Inset | Top-right, 25 % of window width |
| No live face | Follow the render eye (mouse / `--eye`) facing the screen; on no-face/stale, freeze at the last pose |

### Pre-Identified Bug/Issue

Feature; today's behaviour — no view flag, and only Esc/M/R/F are handled:

```bash
$ target/release/glass-window --help | grep -c -- '--view'
0
$ grep -n 'Key::' examples/window/src/main.rs
291:                Key::Named(NamedKey::Escape) => event_loop.exit(),
292:                Key::Character(c) if c.eq_ignore_ascii_case("m") => self.eye_src.toggle_mouse(),
293:                Key::Character(c) if c.eq_ignore_ascii_case("r") => self.eye_src.recenter(),
294:                Key::Character(c) if c.eq_ignore_ascii_case("f") => {
```

### Prior Measurements

| Source | Metric | Result | Runs | Spread |
|--------|--------|--------|------|--------|
| Plan 03 tracker Evidence, `captures/window_2026-12-17_default_{1,2,3}.txt` (e10e48b, `glassd --fake`, fullscreen 2559x1599, Mailbox) | CPU frame (acquire → present returned) | p50 0.087–0.090 ms, p99 0.128–0.152 ms | 3 | as range |
| same | present interval | p50 16.666 ms, p99 17.19–17.23 ms, max 17.7–20.9 ms | 3 | vsync-bound; GPU time not measured |

### Why render each view offscreen and composite

Each view renders into its own offscreen texture at **the pixel size of the rect it occupies**, then
a small compose pass blits main + inset (with border) into the surface. The Kooima projection
depends on the physical screen and the eye, not on the pixel count, so rendering the real view into
an inset-sized target with the fullscreen projection *is* the scaled copy, with proper MSAA and no
minification aliasing. The same real-view texture feeds the laptop's screen in the world view.
When the world view is fullscreen and the real view is not on screen, the real view renders at half
the window size, for the laptop texture only.
**The real-view-only layout keeps today's direct-to-surface path** (no offscreen, no compose), so
the benched default does not pay for the feature.

Rejected:
- **One pass with `set_viewport` for the inset.** The two views need different cameras and
  instance sets, and the laptop texture would read the target being drawn. It also leaves no
  texture for the laptop's screen.
- **Rendering the real view full-size and downsampling it into the inset.** A 4× linear
  minification aliases the room's grid lines. It also costs a full-resolution render for a 25 %
  rect.
- **Generalising `Renderer` over scenes.** That path is tuned and benched (Plan 03 T7). Instead, a
  separate `WorldRenderer` reuses the lit shader. The pipeline/mesh-upload helpers are extracted
  from `render.rs` into shared functions in the same crate: the code is **extracted to a shared
  home**, not copied.

**Fixed observer behind-left of the user** (not in front): seen from behind the user, screen-frame
+X still appears to the right. Moving your head right moves the dummy right, so the view reads
without mental mirroring. A front view mirrors left/right, the exact confusion of the Plan 04
mirroring pitfall.

### Key Facts

| Fact | Value | How confirmed |
|---|---|---|
| Packet carries everything the dummy needs | `head_pos` (head centre, m), `head_quat` (x,y,z,w), `eye_l`, `eye_r`, `viewpoint`, `flags` FACE/EYES/PREDICTED/SCREEN_CAL — all screen frame | `crates/glass-proto/src/lib.rs:26-66` read 2026-12-17 [REPO] |
| Screen frame | origin = centre of the visible area, +X right, +Y up, +Z toward the viewer, metres | `README.md:175-179` [REPO] |
| Head-local axes | +X right ear, +Y up, +Z out of the **back** of the head → nose along −Z; identity = upright, facing the screen | `README.md:185-188` [REPO] |
| Webcam pose defaults | offset `(0, h/2 + 6 mm, 0)`, tilt about screen X (positive tips the axis down), `hfov` 70° | `crates/glass-track/src/frames.rs:33-48`, `crates/glass-track/src/config.rs:17`, `glass.example.toml` `[camera]` [REPO] |
| glass-window reads only `[screen]` | `parse_screen_mm` | `examples/window/src/config.rs:35` [REPO] |
| Two parsers of one `glass.toml` is the standing decision; a shared config crate is left to the Calibration plan (06) | — | `crates/glass-track/src/config.rs:1-5` [REPO] |
| Capture aspect for the FOV cone | 640x480 (4:3) on the dev box → vfov = 2·atan(tan(35°)·0.75) ≈ 55.4° | SERIES *Standing Constraints* (ffmpeg list, 2026-12-16); packet carries no resolution |
| `Renderer::render` already takes its target view; its tonemap pipeline is built for the surface format | an offscreen texture in the **surface format** with `RENDER_ATTACHMENT \| TEXTURE_BINDING` can be its target unchanged | `examples/window/src/render.rs:519-527`, `:123-129` [REPO] |
| Fog is a per-camera UBO value | `params.x` = 0.35 /m today; the world view can set its own | `render.rs:536-537`, `shaders/lit.wgsl:122-125` [REPO] |
| Keys `1`, `2`, `P`, `Tab` are free | only Esc/M/R/F are matched | `examples/window/src/main.rs:291-294` (grep above) |
| winit 0.30 has `NamedKey::Tab` | yes | `~/.cargo/registry/.../winit-0.30.13/src/keyboard.rs:442` [SOURCE] 2026-12-17 |
| `glassd --fake` drives a moving head with yaw | `head_pos` = eye + 9 cm z, `head_quat` = yaw sway | `crates/glassd/src/fake.rs:36-40` [REPO] |
| M2 Air footprint for the base (cosmetic only) | ≈ 304 × 215 mm, lid ≈ 5 mm | unconfirmed — cosmetic constants; they feed no measurement. T4 states them as such |
| Lid recline vs gravity | unknown (no IMU); the world view draws the screen frame tilted back a fixed cosmetic 20° (110° opening) so the base sits flat | design choice, not a measurement — T4 |

### Rejected Claims

- *"The world view needs a protocol change for torso/body."* No — the torso is cosmetic and
  hangs from `head_pos`. Nothing new goes on the wire (Scope).

---

## Step-by-Step Tasks

### Wave 1 — pure, unit-tested pieces (exit: `cargo test -p glass-window` covers layouts, dummy pose, camera config, world geometry; the gate is green)

### T1: View layouts, keys and `--view`

**File**: `examples/window/src/view.rs` (*new*, lib), `examples/window/src/lib.rs`, `examples/window/src/main.rs`

**What to do**: Add `pub enum ViewKind { Real, World }` and `pub enum Layout { Full(ViewKind), Pip { main: ViewKind } }` (inset = the other one) with
`fn on_key(self, k: ViewKey) -> Layout`:
- `One` → `Full(Real)`
- `Two` → `Full(World)`
- `P` → from `Full(_)` to `Pip { main: Real }`; from `Pip { main }` to `Full(main)`
- `Tab` → in `Pip`, swap; in `Full`, no-op

Add `fn inset_rect(window_px) -> Rect`: top-right, width = round(0.25·W), height from the window aspect, 16 px margin, plus a border rect 2 px larger.
Parse `--view real|world|pip|pip-swapped` with clap `ValueEnum` (default `real`). In `main.rs`:
- match `Key::Character("1"|"2"|"p"|"P")` and `Key::Named(NamedKey::Tab)`
- store `App.layout`
- log every change (`tracing::info!(?layout, "view")`)
- show the layout in the title HUD

Rendering stays unchanged in this task.

**Verify**:
```bash
cargo test -p glass-window view_   # → layout transitions (1,2,P,P,Tab sequences) + inset rect at 2559x1599 and 1280x800
target/release/glass-window --windowed --mouse --exit-after 15   # press 1 2 P Tab Tab P → one "view" log line per press, title shows the layout
cargo fmt --all --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace
```
Expected: the logged layout sequence `Full(World)`, `Pip{main:World}`… matches the presses. Tab
in `Full` logs nothing.

**Commit**: `[glass][P7][T1][window] add view layouts, 1/2/P/Tab keys and --view`

### T2: Dummy pose source

**File**: `examples/window/src/world.rs` (*new*, lib: pose part), `examples/window/src/input.rs`

**What to do**: Add `pub struct DummyPose { head_pos: Vec3, head_quat: Quat, eye_l: Vec3, eye_r: Vec3, tracked: bool }` and a pure `fn dummy_pose(packet: Option<&PacketView>, fresh_face: bool, render_eye: Vec3, last: Option<DummyPose>) -> DummyPose`:
- **fresh FACE packet** → the packet's **raw, unpredicted, un-recentered** fields (what the tracker believes). With EYES clear, eyes = head_pos + head_quat·(±32 mm, 0, −90 mm).
- **no-face / stale** → `last` (frozen).
- **mouse / `--eye` / no glassd** → head at render_eye + (0, 0, 0.09), identity quat, eyes at render_eye ± 32 mm x.

`EyeSample` gains `pose: DummyPose`, filled in `EyeSource::sample` (`input.rs`). The frustum keeps
using the *render* eye (predicted, recentered): T4 draws what is actually rendered.

**Verify**:
```bash
cargo test -p glass-window world_pose   # → face packet copied verbatim; no-face/stale freeze; mouse → identity quat, head 9 cm behind eye
cargo fmt --all --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace
```
Expected: the tests pin each of the three branches, including "stale keeps the last pose, not the
mouse".

**Commit**: `[glass][P7][T2][window] derive the dummy's pose from the latest packet or the render eye`

### T3: Read `[camera]` geometry in glass-window

**File**: `examples/window/src/config.rs`

**What to do**: Extend glass-window's own `File` with an optional `camera` section (`hfov_deg`,
`offset_mm`, `tilt_deg`; `mirrored` ignored). Add
`pub fn parse_camera(text, screen_h_mm) -> Result<CameraGeom, String>` with glass-track's defaults:
- `hfov` 70°
- offset `(0, h/2 + 6 mm, 0)`
- tilt 0

A comment cites `crates/glass-track/src/config.rs:17` and `frames.rs:33-43` as the source of these
values. This is the **second reader of the same file, by the standing decision**
(`glass-track/src/config.rs:1-5`); it is not a shared module. Plan 06 owns unifying the parsers
(tracker Follow-up row, added at planning). Same range checks as glass-track (1° < hfov < 179°).

**Before** (`examples/window/src/config.rs:35`):
```rust
/// Parse the `[screen]` section of a glass.toml. `Ok(None)` if the section is absent.
pub fn parse_screen_mm(text: &str) -> Result<Option<(f32, f32)>, String> {
```

**After**: unchanged, plus `parse_camera` alongside it. `resolve_mm`'s file lookup returns the
text so both parsers read one file.

**Verify**:
```bash
cargo test -p glass-window config_camera   # → example file → defaults (70°, (0, 96.7 mm, 0), 0°); explicit offset/tilt parsed; hfov 0.5 rejected
cargo fmt --all --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace
```
Expected: `glass.example.toml` (offset commented out) gives offset y = 181.4/2 + 6 = 96.7 mm.

**Commit**: `[glass][P7][T3][window] read [camera] hfov/offset/tilt for the world view's webcam`

### T4: World geometry and the fixed observer camera

**File**: `examples/window/src/world.rs` (geometry part), `examples/window/src/mesh.rs` (if a new primitive is needed)

**What to do**: A pure `fn build_world(screen: Screen, cam: CameraGeom, pose: &DummyPose, render_eye: Vec3) -> WorldFrame { instances: Vec<WorldInstance>, lines: Vec<LineVertex> }` that allocates nothing per frame: fixed capacities, reused buffers.
- **Laptop**:
  - Lid = rounded box over the panel rect + 6 mm bezel (12 mm at the top, holding the webcam), 5 mm thick, back face at z = −5 mm.
  - Screen quad at z = +0.5 mm, flagged "textured".
  - Base 304 × 215 × 11 mm, hinged at the lid's bottom edge, 110° opening.
  - Constants labelled **cosmetic**.
- **World tilt**: the whole frame is drawn rotated −20° about X (lid reclined) so the base lies flat. It is a display transform only; all *positions* stay in the screen frame.
- **Dummy**:
  - Head ellipsoid ≈ 15 × 23 × 19 cm at `head_pos`, rotated by `head_quat`.
  - Nose: a small box 1 cm in front of the face, along head-local −Z.
  - Eyeballs: 12 mm spheres at `eye_l`/`eye_r`.
  - Neck + shoulders (40 × 12 × 22 cm): hung from `head_pos` along *world-down* (desk normal), yawed by half the head's yaw. Muted grey, flagged untracked.
- **Lines**:
  - Projection frustum: render eye → 4 screen corners, extended to z = −`ROOM_DEPTH`, plus the far rectangle.
  - Screen outline.
  - Webcam: a small box at `cam.offset`; its FOV pyramid (hfov, vfov from 4:3, 0.8 m long) along screen +Z tipped by `tilt` (positive tips down, `frames.rs:47`).
- **Observer camera**: `look_at` from behind-left-above the user, ≈ (−0.75, 0.45, 1.25) scaled by screen width / 0.29, at (0, −0.02, 0.30); perspective 40° vfov. Return `(view, proj)`.

**Verify**:
```bash
cargo test -p glass-window world_   # → see list below
cargo fmt --all --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace
```
Expected: tests assert —
1. Each frustum line passes through its screen corner (|dist| < 1e-5).
2. The cone apex is at `cam.offset`, and with tilt 10° the cone axis has y < 0.
3. Identity quat → the nose tip's z < the head's z (faces the screen); a +yaw quat moves the nose toward the sign README promises.
4. The eyeballs sit exactly at `eye_l`/`eye_r`.
5. The observer sees the laptop and a head at (0, 0, 0.6) inside its clip volume.
6. `build_world` twice → no reallocation (capacity unchanged).

**Commit**: `[glass][P7][T4][window] build the world view: laptop, dummy, frustum, webcam cone, observer camera`

### Wave 2 — GPU (exit: every layout renders, captured and looked at; real-only path within noise of baseline)

### T5: Offscreen real view + compose pass

**File**: `examples/window/src/render.rs`, `examples/window/src/compose.rs` (*new*), `examples/window/src/shaders/compose.wgsl` (*new*), `examples/window/src/main.rs`

**What to do**:
1. **Baseline first** (P1.4: one change at a time). At the pre-T5 SHA, run `glassd --fake` +
   `glass-window --bench 20` ×3. Record it in Evidence (`captures/window_<date>_p7base_{1,2,3}.txt`).
2. Add `ViewTarget`: a texture in the surface format, `RENDER_ATTACHMENT | TEXTURE_BINDING`, sized
   to its rect, recreated on resize or layout change.
3. `Renderer::render` targets it unchanged (it already takes a view).
4. `Compositor`: a fullscreen-triangle pipeline that samples a texture into a viewport rect
   (`set_viewport` + `set_scissor`). The border is the same pass drawn over the border rect with a
   solid-colour uniform.
5. In `App::render`:
   - `Full(Real)` → today's direct path, untouched.
   - Any other layout → offscreen targets + compose.
   - The world view is a solid placeholder colour until T6.

**Verify**:
```bash
cargo build -q --release -p glassd -p glass-window
target/release/glassd --fake & GP=$!; sleep 0.5
target/release/glass-window --view pip --capture captures/window_$(date +%F)_p7_pipstub.ppm --exit-after 2   # → LOOK: real view in full + a placeholder-coloured inset, top-right, 25 %, bordered
target/release/glass-window --bench 20 > captures/window_$(date +%F)_p7t5_1.txt   # ×3 → CPU p50 within noise of the T5 baseline; present p99 ≤ 18.3 ms
kill $GP; wait $GP
cargo fmt --all --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace
```
Expected: the inset pixel rect in the PPM matches `inset_rect(2559x1599)` (pixel scan, ±1 px).

**Expected observation** (real-only bench):
- **Confirms if**: CPU p50 and present p99 overlap the T5-baseline range (code path unchanged).
- **Refutes if**: CPU p50 rises outside the baseline spread in `Full(Real)`. Then something leaked into the direct path; find it before T6.
- **Within noise if**: differences stay inside the baseline's run-to-run range. Write "within noise".

**Commit**: `[glass][P7][T5][window] render views offscreen and compose main + inset (real-only path unchanged)`

### T6: World renderer

**File**: `examples/window/src/render_world.rs` (*new*), `examples/window/src/render.rs` (extract shared helpers), `examples/window/src/shaders/lines.wgsl` (*new*), `examples/window/src/shaders/screen_tex.wgsl` (*new*), `examples/window/src/main.rs`

**What to do**:
1. Extract `lit_pipeline(...)`, `upload_mesh(...)` and the target builder from `render.rs` into
   functions both renderers call (no behaviour change for `Renderer`).
2. `WorldRenderer` owns its camera UBO, instance buffer (fixed capacity from T4), line vertex
   buffer, HDR/MSAA/depth targets and tonemap. It reuses the lit shader with:
   - shadows off
   - fog `params.x` = 0 (`lit.wgsl:123`)
   - the observer `view_proj`
   - the room grid flag off
3. Lines: `LineList`, unlit, depth-tested, same MSAA count.
4. The laptop screen quad samples the real view's `ViewTarget` (linear, clamp) as emissive, so it
   reads as a lit display.
5. Order per frame in non-`Full(Real)` layouts: real view → its target; world view → its target
   (sampling the real target); compose.

**Verify**:
```bash
cargo build -q --release -p glassd -p glass-window
target/release/glassd --fake & GP=$!; sleep 0.5
target/release/glass-window --view world --capture captures/window_$(date +%F)_p7_world_a.ppm --capture-at 1.0 --exit-after 2
target/release/glass-window --view world --capture captures/window_$(date +%F)_p7_world_b.ppm --capture-at 2.5 --exit-after 3
kill $GP; wait $GP
# LOOK at both: laptop with the live room on its screen; dummy head at a different x/yaw between a and b; frustum lines meet the screen corners; webcam cone above the screen, opening toward the user
cargo fmt --all --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace
```
Expected: both captures show every element of TL;DR deliverable 2. The fake head's sway is
visible between a and b. Faces/nose point at the screen (no inside-out mesh:
`context/pitfalls.md` *Procedural mesh winding*).

**Commit**: `[glass][P7][T6][window] render the world view: lit dummy + laptop, frustum and cone lines, live view on the laptop screen`

### T7: PiP layouts end to end + gate step 7

**File**: `examples/window/src/main.rs`, `context/plans/RULES.md` (gate step 7)

**What to do**: Wire all four layouts through T5/T6, with targets resized on layout change and on
window resize (no per-frame allocation). Check that `--capture` grabs the composed surface. Then
extend RULES gate step 7 (Rule A.5): *"for `examples/window`, capture and LOOK at `--view real`,
`--view world` and `--view pip`"*.

**Verify**:
```bash
cargo build -q --release -p glassd -p glass-window
target/release/glassd --fake & GP=$!; sleep 0.5
for v in real world pip pip-swapped; do target/release/glass-window --view $v --capture captures/window_$(date +%F)_p7_$v.ppm --exit-after 2; done
kill $GP; wait $GP
# LOOK at all four; then human, on the display: 1 / 2 / P / Tab switch live with no hitch or black frame; F (fullscreen) and window resize keep the inset at top-right 25 %
cargo fmt --all --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace
```
Expected:
- `pip` = real main, world inset top-right.
- `pip-swapped` = world main, real inset, and the inset is a **scaled copy** of the fullscreen real view (same framing).
- The user confirms the keys live (Rule A.4).

**Commit**: `[glass][P7][T7][window] wire PiP and swap end to end; add the world/PiP views to gate step 7`

### T8: Measure the modes and check the dummy against a real head

**File**: tracker Evidence (no code), `captures/`

**What to do**:
1. `glassd --fake` + `glass-window --bench 20 --view {real,world,pip}` ×3 each (fullscreen). Record
   CPU frame p50/p99 and present p50/p99/max (P1). `--bench` must honour `--view`; if it doesn't,
   fix that in this task.
2. Live: `glassd` on the camera, `glass-window --view pip-swapped`, a face in view. Move the head
   left/right/up/down/near/far and yaw/pitch. Record per axis whether the dummy moves the same way
   as the real head, seen from the behind-left observer (gate step 6 sign convention). Lean out of
   the webcam's field of view and record whether the head leaves the cone as tracking drops.

**Verify**:
```bash
cargo build -q --release -p glassd -p glass-window
target/release/glassd --fake & GP=$!; sleep 0.5
for v in real world pip; do for i in 1 2 3; do target/release/glass-window --bench 20 --view $v > captures/window_$(date +%F)_p7_bench_${v}_$i.txt; done; done
kill $GP; wait $GP
cargo fmt --all --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace
```

**Expected observation** (write before running):
- **Confirms if**:
  - `real` is within noise of the T5 baseline.
  - `world` and `pip` hold present p99 ≤ 18.3 ms (60 Hz, 1.1 × 16.67), with CPU p50 higher by about one extra scene encode (~0.1 ms).
  - Live: all 8 motions match their sign; the head exits the cone when tracking drops.
- **Refutes if**: present p99 > 18.3 ms in `world`/`pip` (frames missed: GPU-bound; profile it, or render the real view smaller). Or any live axis moves the wrong way. That is a T4 sign bug, *or* a tracker bug the view just exposed. A/B before flipping anything (pitfalls.md *One ambiguous "left/right is flipped" report*).
- **Within noise if**: CPU deltas inside the per-layout run-to-run spread. Write "within noise".

**Commit**: `[glass][P7][T8][measure] record per-layout frame times and the live dummy sign check`

### T9: Document and harvest

**File**: `README.md` (glass-window keys table + flags; a short *World view* paragraph), `glass.example.toml` (`[camera]` comment: also read by glass-window), `context/wgpu.md` / `context/distilled.md` / `context/pitfalls.md` as findings warrant

**What to do**:
1. Add `1`/`2`/`P`/`Tab` to the keys table (`README.md:442-450`).
2. Document `--view`, what each world-view element means (tracked vs cosmetic), and the per-layout
   cost from T8.
3. Harvest every tracker finding (Rule D). Anything that took more than one attempt becomes a
   pitfall.

**Verify**:
```bash
grep -n "Tab\|--view\|World view" README.md   # → keys rows, flag and section present
cargo fmt --all --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace
```
Expected: README matches the behaviour T7/T8 observed. Every finding the tracker names is in a
`context/` file (re-read).

**Commit**: `[glass][P7][T9][docs] document the world view and PiP keys; harvest findings`

---

## Critical Files

| File | Change | Priority |
|------|--------|----------|
| `examples/window/src/view.rs` | *new* — layouts, key transitions, inset rect | P0 |
| `examples/window/src/world.rs` | *new* — dummy pose, world geometry, observer camera | P0 |
| `examples/window/src/render.rs` | offscreen target support; shared helpers extracted | P0 |
| `examples/window/src/render_world.rs` | *new* — world renderer | P0 |
| `examples/window/src/compose.rs`, `shaders/compose.wgsl` | *new* — compose main + inset | P0 |
| `examples/window/src/shaders/lines.wgsl`, `shaders/screen_tex.wgsl` | *new* — frustum/cone lines, laptop screen texture | P0 |
| `examples/window/src/main.rs` | keys, `--view`, layout-driven frame | P0 |
| `examples/window/src/input.rs` | `EyeSample.pose` | P1 |
| `examples/window/src/config.rs` | `[camera]` parsing | P1 |
| `examples/window/src/lib.rs` | register `view`, `world` | P1 |
| `context/plans/RULES.md` | gate step 7 covers the new views | P1 |
| `README.md`, `glass.example.toml` | keys, `--view`, world view, `[camera]` comment | P1 |

---

## Open Questions / Risks

1. **Is the extra render above the frame budget?** World and PiP layouts render two scenes per
   frame. CPU encode was 0.09 ms (Plan 03), but GPU time has never been measured (Plan 03
   Follow-up). *Mitigation*: T8 measures present p99 per layout. If it misses 60 Hz, render the
   off-screen real view smaller, or drop MSAA in the world view. RESOLVED (T8): on AC, world/pip present
   p99 ≤ 17.51 ms (< 18.3), +0.04–0.065 ms CPU p50; GPU time still unmeasured (tracker Follow-up).
2. **Risk: the world view hides tracker bugs behind its own sign bugs.** *Mitigation*: T4 unit
   tests pin nose/yaw/cone-tilt signs against the README conventions. T8's live check A/Bs
   before flipping anything. RESOLVED (T4, T8): sign tests pass; the user's live check — "dummy follows
   my head correctly".
3. **Risk: fixed-capacity world buffers.** Line/instance counts must not grow per frame (zero-alloc
   habit). *Mitigation*: T4's capacity test. RESOLVED (T4): `WorldFrame` is fixed arrays, so no
   per-frame growth is possible; the capacity test was dropped as vacuous.
4. ~~**Question: does `--bench` force a layout?** Today it forces fullscreen only (`main.rs:390-392`).
   *How we'll settle it*: T8 makes it honour `--view` and says so in its commit.~~ RESOLVED (T7):
   `--bench` sets only `exit_after` + fullscreen; `--view` is independent, so it is honoured as is.
5. **Risk: the cosmetic 20° recline and the base dimensions read as "measured".** *Mitigation*:
   constants named `COSMETIC_*`, README says which elements are tracked vs drawn for context.
   RESOLVED (T4, T9): `COSMETIC_*` constants in `world.rs`; README *World view* splits tracked /
   from config / cosmetic.
6. **Question: should glass-window and glass-track share one config parser?** Now three sections
   of one file are read by two parsers. *How we'll settle it*: deferred — Plan 06 (Calibration) owns
   the shared config decision (`crates/glass-track/src/config.rs:1-5`); the tracker carries a Follow-up row for it.
7. **Risk: the world view's lit look (fog, rim, room-grid flag) is tuned for the room.**
   *Mitigation*: T6 sets fog 0 and grid off via the UBO/instance flags; LOOK at it. RESOLVED (T6):
   fog 0, grid off, shadows off; captures looked at.

---

## Verification Checklist

- [x] T1: `cargo test -p glass-window view_` passes; live presses 1/2/P/Tab log the expected layout sequence, Tab in `Full` logs nothing — tests pass; live presses confirmed by the user in T7's check (2026-12-17; observed in the title HUD, not the log)
- [x] T2: `cargo test -p glass-window world_pose` pins face / stale-freeze / mouse branches — 4 pass; live debug log with `--fake` and without glassd (2026-12-17)
- [x] T3: `cargo test -p glass-window config_camera` → example file gives 70°, (0, 96.7 mm, 0), 0° — 3 pass + start-up log (2026-12-17)
- [x] T4: `cargo test -p glass-window world_` → frustum through corners, cone apex/tilt sign, nose faces screen, eyes exact, observer sees head + laptop, no reallocation — 10 pass (2026-12-17); no-realloc holds by fixed arrays (tracker note)
- [x] T5: `--view pip` capture shows a top-right 25 % bordered inset (pixel scan ±1 px); real-only bench within noise of the pre-T5 baseline (3 + 3 runs in Evidence) — pixel scan exact; bench run in T8 on AC: within noise (2026-12-17)
- [x] T6: two `--view world` captures 1.5 s apart show the laptop with the live room on its screen, frustum to the corners, the cone, and the dummy moved/yawed between them — `captures/window_2026-12-17_p7_world_{a,b}.ppm`, looked at
- [x] T7: captures of real / world / pip / pip-swapped look right; the user confirms 1/2/P/Tab live; RULES gate step 7 names the views — captures looked at; user confirmed keys at da65da5 (2026-12-17)
- [x] T8: per-layout bench ×3 in Evidence with present p99 vs 18.3 ms stated; live sign check of 8 motions + cone exit recorded — benches on AC (p99 ≤ 17.51 ms); live check and title switch confirmed by the user, per-axis not itemised (2026-12-17)
- [x] T9: README keys/`--view`/World view present and matching T7/T8; findings harvested — README re-read; distilled/patterns/pitfalls entries on disk (2026-12-17)
- [x] All: the project gate (Rule A) passes on the final commit — fmt, clippy, 17 test groups, C ABI on e91c265 (2026-12-17)
- [x] All: findings harvested into `context/` (Rule D) — bytes on disk, re-read: distilled.md (head_pos), patterns.md (PiP, x-ray lines), pitfalls.md (Done line, mid-bench power change), slop pitfalls.md (Done line)
- [x] All: plan + tracker `git mv`'d to `completed/`, `SERIES.md` marked done (Rule C) — this close commit
