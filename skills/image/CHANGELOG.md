# Changelog

## 0.2.0 — 2026-12-13

Animation that is measured, not described.

- `bin/hi-pose` — keyframed humanoid (`motions/run|walk|idle|slash.json`) rendered as a pose
  guide in eight directions at any camera pitch, with part mask, joints, contacts and stride.
- `bin/hi-anim` — spec → guides → canvases → two-pass masked image-to-image for several seeds →
  scoring → per-frame selection → guide-registered assembly → mirrored directions → atlas with
  stride and no-foot-slide speed.
- `hi-post score` — pose, leg, motion and per-part colour match against the guides, with an
  overlay sheet.
- New verb `animate`; `sprites` now covers static sheets only. New `guides/animation.md`,
  `reference/research.md`, `templates/ANIMATION.json`.
- `bin/hi-selftest` — new `pose` and `anim` parts.
- Not built, although planned: the Blender guide renderer (the Pillow renderer sufficed), the
  local VLM judge, the reference-editing strategy (the server has no vision projector), layered
  upper/lower body, `hi-bench`.

## 0.1.0 — 2026-12-13

First version.

- `bin/hi-gen` — client for stable-diffusion.cpp `sd-server`: probe (with `--deep`), gen, batch,
  regen, cancel, sizes. Native async API with an OpenAI-compatible fallback. Adapts to the
  loaded model (base or Turbo). Sidecar `.json` per image; refuses to overwrite.
- `bin/hi-post` — info, alpha, trim, slice, normalize, pack, palette, pixelize, contact, onion,
  anim, tile, mask, check.
- `bin/hi-selftest` — offline checks: fake server, synthetic images, skill files.
- Verbs: probe, style, concept, sketch, character, sprites, tiles, icons, ui, scene, edit.
- Guides: prompting, consistency, qa. Reference: api, model, calibration.
- Calibrated on 2026-12-13 against `qwen-image-2.1-turbo-Q8_0.gguf` (see
  `reference/calibration.md`). Reference-image editing could not be tested: the server had no
  vision projector.
