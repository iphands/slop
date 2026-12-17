# Design patterns — glass

Short, reusable patterns with where they are used. Provenance tags per `context/AGENTS.md`.

## Picture-in-picture without minification: render each view at its rect's size [REPO][LIVE 2026-12-17]

- Each view renders into its own offscreen texture **sized to the rect it occupies** (full window, or
  the inset), then a compose pass blits 1:1 with `set_viewport` + `set_scissor_rect` (fullscreen
  triangle per rect; the border is the same draw with a solid-colour fragment over a 2 px larger rect).
- An off-axis (Kooima) projection depends on the physical screen + eye, not on pixel count, so the
  inset-sized render with the fullscreen projection *is* the scaled copy — properly MSAA'd, no 4×
  linear minification aliasing, and 1/16 the pixels.
- Keep the common layout on its old direct-to-surface path so it pays nothing for the feature.
- Offscreen targets use the **surface format** + `RENDER_ATTACHMENT | TEXTURE_BINDING`: the existing
  tonemap pipeline targets them unchanged; sampling sRGB → linear → sRGB surface is colour-exact.
- Used in: `examples/window/src/compose.rs`, `main.rs` (`App::render`), Plan 07 T5.

## Lines that must stay visible behind opaque geometry: x-ray pass + normal pass [REPO][LIVE 2026-12-17]

- Draw the line list twice with depth writes off: first `depth_compare: Always` at ~0.45× intensity,
  then `LessEqual` at full intensity. Hidden segments read as dim "through the wall", visible ones as
  bright — no transparency sorting needed.
- Used in: glass-window world view (frustum continuing behind the laptop lid into the virtual room),
  `examples/window/src/render_world.rs`, `shaders/lines.wgsl`, Plan 07 T6.

## Replay a recorded sensor stream through the live hot path [REPO][LIVE 2026-12-17]

- Record raw frames once (`.glassrec`: fixed header + packed frames; the recorder refuses a clip
  with any seq gap or drained frame). Replay through the **same per-frame code** as the live source
  (one `FrameLoop::handle(frame, t_cap, t_dq, seq, drained)`), so numbers measure the real loop.
- Load the clip fully into RAM before the loop, so disk I/O never lands in the timed path.
- Tick on **absolute** deadlines (`clock_nanosleep` ABSTIME, `due = start + k × period` in f64):
  no drift at fractional rates (29.29 fps). Stamp `t_capture = due`, so a late wake-up counts as
  latency, as a late DQBUF does live.
- **Ping-pong** the clip (0…n−1, n−2…1): no pose teleport at a loop seam for filters/ROI trackers.
- On overrun, **drain to the newest due frame** and count the skipped ones, as `next_newest`
  does for the camera. Never queue or burst to catch up.
- Check parity against live once (Plan 08 T5: p50 within 0.15 ms), and write down what replay
  leaves out (sensor, ISP, driver delivery).
- Used in: `crates/glassd/src/replay.rs`, `crates/glass-capture/src/rec.rs`, `tools/glass-probe`
  (`--record`), RULES gate step 6; Plan 08.

