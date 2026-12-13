# Changelog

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
