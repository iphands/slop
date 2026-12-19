# plane-demo — character scratch (Plan 01)

Working/review area for Blender character prototypes. The engine asset lives
tracked under `games/plane-demo/assets/`; this directory is only the
modeling + review scratch. Tracked here: `bio.md` + 512 px `render_*.png`
per character. Gitignored: `*.blend`, `*.blend1*`, `*_full.png` renders
(the winner's `.blend` is re-included in T5).

## Export contract (frozen in T1)

- **Binary format** (little-endian, `struct.pack`): header
  `magic(4s) version(I) vert_count(I) index_count(I) tex_w(I) tex_h(I)`;
  per vertex `float3 pos, float3 normal, float2 uv`; `uint32` indices;
  one raw RGBA8 atlas blob (no mips in Plan 01). Magic: `b"PDM1"`, version 1.
- **Axis conversion**: plane-demo is metres, Y-up, origin at feet, facing
  `-z`. Blender is Z-up, so model **Z-up, origin at feet, facing `-Y`**
  (`-Y` maps to `-z`). Export converts `(x, y, z) -> (x, z, y)` and
  **reverses index winding** (the y/z swap is a reflection); normals get
  the same y/z component swap. Apply all transforms before conversion.
- **Subject**: exactly one mesh object named `<name>` (join parts at build
  time), atlas image named `<name>_atlas`. Clay renders may use up to 3
  material slots, but the export-target mesh is **one material** with UV
  atlas zones. Static posed mesh only — no rig/armature in the export.
- **Budgets (acceptance criteria)**: <= 10,000 triangles, one 1024x1024
  atlas, one material.

## Review layout

```
model_scratch/plane-demo/<name>/
  bio.md                      # name, hook, 3-sentence bio, silhouette family,
                              # height_m, tris, "look at this one thing"
  <name>.blend                # gitignored (winner re-included in T5)
  render_front.png            # 512 px, tracked; render_*_full.png gitignored
  render_threequarter.png
  render_side.png
  render_back.png
  render_inscene.png          # hangar + marked mirror plane + 1.8 m reference
  render_beauty.png
```

## Render rig

All six views come from the one committed script (studio views framed by
bounding sphere at ~60% frame height; inscene is a fixed camera with no
normalisation so scale stays honest). The script never saves the `.blend`.

```bash
blender --background model_scratch/plane-demo/<name>/<name>.blend \
  --python tools/blender/render_views.py -- \
  --object <name> --out-dir model_scratch/plane-demo/<name> --resolution 512
# --resolution full -> 2048x2048, files render_*_full.png
```

It prints `TRIS <n>`, `HEIGHT_M <x.x>`, and `WROTE <path>` per view.

## Winner

**kess** — picked 2026-12-19 by neckbeard and hoodie (unanimous) from the
contact sheet. Only candidate that fits the mirror-player job: humanoid,
~1.75 m, mono-visor, eye-height read. Runner-up: ferryman (height vs
1.6 m eye height, near-black value collapse; sable is a pet, not a body).

T9 warnings carried forward: the asymmetry/taper must stay legible at
640x360 (exaggerate the read, protect the visor as brightest accent,
lift value/rim vs a dim hangar, simplify backpack clutter) and reconcile
the raised right arm with the separate camera-space viewmodel rifle.
