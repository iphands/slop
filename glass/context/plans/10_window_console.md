# Plan 10 — On-screen console in glass-window: key feedback + key help

> **Status**: in-progress
> **Created**: 2026-12-17
> **Revised**: 2026-12-17 — console moves to the lower-LEFT corner (user request after T3); the Context keeps the original request.
> **Revised**: 2026-12-17 — add T4: an always-on one-line stats HUD in the upper-LEFT corner (user request: window FPS, latency, time spent reading/decoding).
> **Depends on**: Plan 03, Plan 07
> **Goal**: A small text console in the lower-left corner of glass-window that echoes the state each key changes (e.g. `[`/`]` → z gain) and, on `H`, lists every key.
> **Agent**: implementation agent

> **Before writing any code, re-read `context/plans/RULES.md` in full.**
> For historical context, completed plans live in `context/plans/completed/`.

## TL;DR

**What:** an 8x8 bitmap-font overlay pass drawn last on the surface in every layout, fed by a pure
console model (fading message lines + a toggled key-help block).

**Deliverables:**
1. `glass_window::console`: message ring with fade, key-help table (single source), layout into glyph
   quads at an integer scale. Unit-tested, no GPU.
2. `overlay.rs` + `shaders/overlay.wgsl`: font atlas from `font8x8`, instanced quads, alpha-blended
   over the surface after the views/compose, before `--capture` readback; skipped entirely when
   there is nothing to show.
3. Every key (M, R, C, `[`/`]`, 1/2/P/Tab, F) posts a line saying the new state; `H` toggles the key
   help; `--show-keys` starts with it open; a start-up hint "H: keys". README + gate step 7 updated.

**Estimated effort:** half a day.

## Scope

In: glass-window only — console model, overlay pass, key wiring, docs. Out: glassd, the protocol,
the window title HUD (stays as is), text input / a command line, mouse interaction with the console,
non-ASCII text. Anything beyond this: record a blocker in the tracker, do not expand scope.

## Context

The user (2026-12-17) asked for a small console in the lower-right corner to track the changes made
by key presses (`[` / `]` printing the z-gain state) and an `H` key listing all keys. Today key
feedback only goes to the log on stderr, which is invisible in fullscreen.

### Pre-Identified Bug/Issue

Feature; today glass-window has no text rendering at all:

```
$ grep -rnE 'font|glyph' examples/window/src examples/window/Cargo.toml | wc -l
0
$ grep -n 'set_title' examples/window/src/main.rs
376:            gpu.window.set_title(&format!(
414:                    .set_title(&format!("glass-window | {}", g.adapter_info.name));
```

### Why a built-in 8x8 bitmap font (`font8x8`) + own instanced-quad pass

Rejected: `glyphon` / `wgpu_text` (cosmic-text / ab_glyph on wgpu). They pin a wgpu major and we
are on wgpu 31 (`context/wgpu.md`); a text stack is far more than a debug console needs and would
add a glyph-cache pass. `font8x8` is MIT, has no dependencies, and gives ASCII 8x8 bitmaps:
one 768x8 R8 atlas, nearest `textureLoad`, integer scaling = crisp pixel text, zero per-frame
allocation once the instance Vec has grown.

### Key Facts

| Fact | How confirmed |
|------|---------------|
| `font8x8` 0.3.1 exists, MIT, no deps, features `unicode, std` | `cargo info font8x8`, 2026-12-17 |
| The real-only layout renders straight to the surface; others compose to it | `examples/window/src/main.rs` render(), match on `self.layout` |
| `--capture` records the readback on the same encoder after the views | `main.rs` `capture::Readback::record(&gpu.device, &mut enc, &frame.texture)` |
| Keys today: M R C `[` `]` 1 2 P Tab F Esc; H is free | `grep -n Character examples/window/src/main.rs`, 2026-12-17 |
| Surface view is single-sample (MSAA resolves before tonemap/compose) | `compose.rs` pipelines use `multisample: Default` on the surface |

## Step-by-Step Tasks

### T1: Console model, key table, `font8x8` dependency

**File**: `examples/window/src/console.rs` (new), `examples/window/src/lib.rs`,
`examples/window/Cargo.toml`, `Cargo.toml` (workspace dep), `../context/high_level.md`.

**What to do**: `Console { lines: ring of (String, t_s) cap 6, help: bool }`; `push(now_s, msg)`,
`toggle_help()`, `is_empty(now_s)`; lines live 4 s then fade over 1 s. `KEYS: &[(&str, &str)]` is
the one key-help table. `layout(now_s, win_px, &mut Vec<GlyphInst>)` writes a translucent panel
plus one quad per visible non-space glyph, anchored lower-left with a margin, newest line at the
bottom, help block above the messages. Integer scale `round(win_h / 540)` clamped 1..=4. Glyph
quads carry the char index into the atlas; the panel quad carries a "solid" marker.

**Verify**: `cargo test -p glass-window console` → fade timing, ring cap, lower-left anchoring
inside the window, help adds `KEYS.len()` lines, non-ASCII replaced, empty → zero quads; then the
project gate.

**Commit**: `[glass][P10][T1][window] add console model and key table (font8x8 dep)`

### T2: Overlay pass

**File**: `examples/window/src/overlay.rs` (new), `examples/window/src/shaders/overlay.wgsl` (new),
`examples/window/src/main.rs`.

**What to do**: atlas texture (R8Unorm 768x8, glyphs 0x20..0x7F from `font8x8::BASIC_FONTS`), a
uniform with the surface size, an instance buffer grown on demand. One pipeline (alpha blend,
surface format, 1 sample), 6 vertices per instance from `vertex_index`. Encode it after the
layout's views/compose and before the readback, in every layout. Skip the pass when the console
is empty and help is off. Start-up hint line `H: keys`; `--show-keys` opens the help at start.

**Verify**: step 7 captures: `--view real --show-keys` and `--view pip` (hint line) → LOOK: crisp
text lower-left on a dark panel, nothing else changed; a capture after 6 s with no keys shows no
console. Then the project gate.

**Commit**: `[glass][P10][T2][window] draw the console overlay in every layout`

### T3: Key messages, `H`, docs

**File**: `examples/window/src/main.rs`, `README.md`, `context/plans/RULES.md` (gate step 7).

**What to do**: each key posts its new state: z gain (`[`/`]`, R with the new z ref), eye-source
mode (M), cone (C), view (1/2/P/Tab), fullscreen (F). `H` toggles help. README key table gets `H`
and a console paragraph; gate step 7 adds the `--show-keys` capture.

**Verify**: unit test that every key `main.rs` handles appears in `KEYS` (a list kept beside the
match); `--show-keys` capture LOOKED at; the project gate.

**Commit**: `[glass][P10][T3][window] post key state to the console; H shows the keys`

### T4: Stats HUD line (upper-left, always on)

User request (2026-12-17): "Can we draw FPS and performance stats in the upper left corner ... kinda
like console but one line always open" / "I want FPS of glass-window, latency, time to decode things
etc".

**File**: `examples/window/src/hud.rs` (new, lib), `examples/window/src/input.rs`,
`examples/window/src/main.rs`, `examples/window/src/console.rs` (`S` in `KEYS`), `README.md`,
`context/plans/RULES.md` (gate step 7).

**What to do**: `hud::Window` accumulates per-frame samples and, every 250 ms, formats one line
into a reused `String` (mean over the window; no per-frame allocation). Fields:
- glass-window: **fps** (frames / window), **frame** mean/max present→present ms, **acq** (surface
  acquire wait, ms — vsync shows up here), **draw** (acquire → present returned, ms).
- glassd (only with packets): **cam** fps (`cam_fps_milli`), **cap>pub** (`t_publish − t_capture`:
  glassd's whole pipeline incl. the USB/driver delay), **pub>rd** (window read time − `t_publish`:
  how long a packet waits in the socket), **rd** (µs spent in `Subscriber::latest`: recv + decode),
  **age** (render time − `t_capture` of the pose used).
- source + view label.
`hud::layout(text, win, out)` appends a panel + glyphs at the top-left, at the largest integer scale
≤ `console::scale_for` whose line fits the window width. Drawn by the existing overlay pass with
the console's quads. `S` toggles it (posts `stats: on/off`); `--no-stats` starts it off.
glassd's per-stage times (convert, warp, landmarks) are NOT in the packet; showing them needs a
protocol change (`RULES.md` plan gate) — out of scope, a Follow-up.

**Verify**: `cargo test -p glass-window hud` (window means, max, reset; line contents with/without
glassd; layout top-left inside the window, fits width by shrinking scale); captures with glassd
running and without (`--view real`, `--view pip`): LOOK — one line top-left, readable, numbers
plausible vs `glass-cat --stats`; PiP inset (top-right) not covered; project gate.

**Commit**: `[glass][P10][T4][window] add an always-on stats HUD line (upper-left)`

## Critical Files

| File | Change | Priority |
|------|--------|----------|
| `examples/window/src/console.rs` | new: model + layout | P0 |
| `examples/window/src/overlay.rs`, `shaders/overlay.wgsl` | new: GPU pass | P0 |
| `examples/window/src/main.rs` | wiring, keys, flag | P0 |
| `README.md`, `context/plans/RULES.md` | docs, gate step 7 | P1 |
| `../context/high_level.md` | `font8x8` vs glyphon row | P2 |
| `examples/window/src/hud.rs`, `input.rs` | T4: stats accumulator, line layout, packet timings | P0 |

## Open Questions / Risks

1. Surface format may be sRGB: blending a 0.6-alpha panel happens in linear space, so it looks
   lighter than 0.6 in sRGB. *Mitigation*: tune the panel alpha by looking at the capture (T2).
2. Readback capture must include the overlay. *Mitigation*: encode the overlay before
   `Readback::record`; T2's capture is the check.
3. Frame-time cost. Nothing drawn when empty (pass skipped); with text it is one instanced draw.
   *How we'll settle it*: not benchmarked unless the user asks (benchmarks need the user's go-ahead).

## Verification Checklist

- [ ] T1: `cargo test -p glass-window console` passes: fade, ring cap, lower-left anchoring, help
      line count, empty → 0 quads.
- [ ] T2: a `--show-keys` capture shows the key list lower-left on a dark panel; a capture with no
      recent keys shows no console; the rest of each layout is unchanged.
- [ ] T3: every handled key is in `KEYS` (test); README lists `H` and the console.
- [x] T4: a capture with glassd running shows one stats line top-left with window fps, frame/acq/draw ms, cam fps, cap>pub, pub>rd, rd and age; without glassd only the window part + `mouse`. — `captures/window_2026-12-17_hud2_*.ppm` (glassd) and `..._hud_mouse.ppm` (none), looked at. `S` toggle not yet pressed live.
- [ ] Findings harvested (Rule D); plan + tracker moved to `completed/` and SERIES updated (Rule C).
