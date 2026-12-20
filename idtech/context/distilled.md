# Distilled — confirmed facts for idtech

Compact, confirmed learnings: formats, protocols, tool/library behavior, measured limits. Read
before new work; add an entry whenever something is confirmed — **above the `## Open Questions`
section**, which always stays last. Keep it dense.

**Provenance discipline:** every entry carries a tag — `[SOURCE]` (upstream code, cite
`path:line`), `[DOC]` (documentation), `[REPO]` (this repo's own code/config), `[LIVE YYYY-MM-DD]`
(observed on a running system). **Do not upgrade a tag without doing the work.**

<!-- Entry shape:

## <Topic — the rule in one line> [TAG][TAG]

- The fact, stated so it can be checked.
- The evidence: command + verbatim output, or `path:line`.
- What it means for this project.
-->

## PDM1 character asset format [REPO][LIVE 2026-12-19]

- Little-endian binary: header `<4sIIIII` (magic `PDM1`, version 1,
  vert_count, index_count, tex_w, tex_h), per-vertex `float3 pos, float3
  normal, float2 uv` (32 B, no colour — loader synthesizes white), `uint32`
  indices, one raw RGBA8 atlas. Row 0 of the blob is Blender's bottom row
  (v=0); dump `image.pixels` as-is, no row flip.
- Blender (Z-up, facing -Y) -> plane-demo (Y-up, facing -z) via
  `(x, y, z) -> (x, z, y)` with index winding reversed exactly once
  (reflection); normals get the same swap, no sign flip. Evidence:
  `tools/blender/export_character.py`, T6/T8 mirror shots looked at.
- Budgets enforced at export and in `--self-test`: <=10000 tris (Plan 02),
  atlas
  <=1024x1024, UVs in [0,1], `idx % 3 == 0`, `max(idx) < vert_count`.
- Asset resolution: `--assets <dir>`, default `/proc/self/exe` parent +
  `/../assets` (`games/plane-demo/assets/`), CWD-independent.

## Lavapipe device limits on this machine [LIVE 2026-12-19]

- `maxPushConstantsSize=256`, `maxSamplerAllocationCount=32768` (printed by
  `pickPhysicalDevice`). `WorldPush` is 128 B, so push-constant headroom is
  2x; the assert in T7 compares against `sizeof(WorldPush)`, not a literal.

## AO bake headless on this machine [LIVE 2026-12-19]

- Blender 5.3.1: `bpy.ops.object.bake(type='AO', target='IMAGE_TEXTURES',
  use_clear=True)` works headless with `scene.render.engine='CYCLES'`,
  CPU, 32 samples. EEVEE cannot bake AO.
- The baked object must be the **active** object (`view_layer.objects.active`),
  not just selected — baking with another object active fails with
  "No active image found". The TexImage node must be selected and set as
  `node_tree.nodes.active`, linked to the material's Base Color.
- AO writes **all 4 channels** (RGBA), not RGB-only: capture AO from
  `.pixels` immediately after bake, then repaint RGB and set alpha = AO.
- `scene.world.light_settings.distance = 0.75` (character scale) gives real
  occlusion (cube-on-plane: AO mean 0.575, min 0.0). Spike: `/tmp/opencode/bake_spike2.py`.
- `smart_project(angle_limit=...)` takes **radians** — `angle_limit=66`
  clamps to π (no splitting). Use `math.radians(66)`.

## Plan 02 Kess lessons [LIVE 2026-12-19]

- ANGLE_BASED unwrap cannot solve a **closed** island (23/23 unsolved):
  cut a radial seam through every connected shell plus material-boundary
  seams. `smart_project` scatters subdivided shells into blob UVs.
  Overlap checks must run at full 1024² — 256² misses small islands
  hiding inside large ones.
- `images.new('kess_atlas')` when one exists creates `kess_atlas.001`
  while materials keep the old one: purge `kess_atlas*` before creating.
- `render_views.make_light`'s vector is a **travel** direction (sun -Z
  aligned to it; source at the opposite side). A behind-top rim on a
  -Y-facing character is `(-0.3, -1.0, -0.8)`, not `(0.3, 1.0, 0.8)`.
- Exporter exports the **evaluated** mesh (`to_mesh`/`to_mesh_clear`,
  bbox from evaluated vertices) so live modifiers are honoured; Blender
  preview does not multiply atlas alpha (Base Color only), so studio
  views read flatter than the in-engine `t.rgb * t.a` path.
- Kess quality verdict (neckbeard + hoodie, 2026-12-19): coherent
  stylized indie at game distance, prototype-grade in closeup — smooth
  lofts, painted seams, box visor, featureless limbs. Plan 03 reworks
  form + PBR, not proportions.

## Normal bake headless (Plan 03 T3 spike) [LIVE 2026-12-19]

- `bpy.ops.object.bake(type='NORMAL', target='IMAGE_TEXTURES',
  use_selected_to_active=True)` works headless (Cycles, 1 sample).
  Bake target lookup needs a **single material** on both duplicates
  (multi-slot materials abort silently, leaving the image at its
  initial fill); strip slots and use one cloned material with the
  TexImage node selected + `nodes.active`.
- Bevel-only (width 0.01, 3 segments, ANGLE) beats bevel+Subsurf L2
  for plate work: 56.5% of texels flat (z>0.95) vs 36.5% — subsurf
  rounds plate centres and adds false curvature. Use bevel-only.
- **Cage projection is mandatory** (`use_cage=True, cage_extrusion=0.002`):
  the default ray-cast bake samples wrong faces on faceted lofts —
  interiors came out ~52% flat with Z std 0.49 (reads as camo speckle
  in EEVEE). With the cage: interiors 100% flat, global 97.2% flat
  (z>0.95), NORMAL_STD 0.38 -> 0.07. The "flat fraction" spike metric
  alone is misleading without the cage.
- Roughness is not a Cycles bake type: paint it manually into the
  normal atlas alpha.

## PDM1 v2 + engine shading (Plan 03 T4) [LIVE 2026-12-19]

- `WorldPush` is 192 B (mat4 model at offset 128) — above the Vulkan
  spec minimum maxPushConstantsSize (128). The device check in `init()`
  fails cleanly; lavapipe/desktop report >= 192. GLSL `Push` blocks in
  world.vert and world.frag must stay byte-identical to the C++ struct.
- Tangent-free normal perturbation (explicit T/B solve from dFdx/dFdy
  of world pos + UV, relative det guard, sign(det) flip for mirrored
  UVs) works with the tangent-space Cycles bake. `mat3(model)` +
  normalize is exact for rotation + uniform scale models.
- Emissive color-keying must be tested in the LINEAR domain the shader
  sees: sRGB visor (0.45, 0.98, 1.00) decodes to ~(0.17, 0.96, 1.0);
  thresholds g>0.85, b>0.90, r<0.35, g>r+0.4 had zero non-visor hits.
- v1 assets bind a 1x1 UNORM dummy normal (128,128,255,255): flat
  normal + roughness alpha 1.0 (matte, zero Blinn). Roughness = alpha
  directly; never `1 - alpha` or v1 goes mirror-smooth.
- `--closeup` renders the player in the MAIN pass with a dedicated
  camera: the mirror trick cannot frame a camera facing the player
  (its reflection looks away from the scene).
- Blob shadow needs radius 0.75 / alpha 0.75 to read at 640x360;
  0.55/0.55 drew correctly but was invisible. y=0.02 avoids z-fighting.

## WorldVertex layout after Plan 01 [REPO]

- `WorldVertex{Vec3 pos, normal, color; float u, v}` = 44 B
  (`static_assert`). UVs for procedural geometry are projected from
  position on the dominant face axis (0.5 m/tile) in `addBoxFace`; the
  floor plane sets them explicitly. Character draws sample the atlas only
  when `pc.styleFlags > 0.5` (player/mirror pass).

---

## Open Questions

<!-- Things we believe but have not confirmed. Check here before trusting a related assumption;
     move an item up (with its tag) once it is confirmed, or into pitfalls.md if it bit. -->
