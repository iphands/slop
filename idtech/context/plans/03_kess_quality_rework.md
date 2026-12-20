# Plan 03 — Kess quality rework: form, PBR, grounding

> **Status**: pending
> **Created**: 2026-12-19
> **Revised**: 2026-12-19 — plan review (neckbeard + hoodie): dedicated shadow pipeline, `mat4 model` in push constants, second descriptor binding + v1 dummy, island dilation, in-engine closeup gate at T4.
> **Depends on**: Plan 2
> **Goal**: Kess reads as a designed robot in closeup (1024 px), not only at game distance — segmented limbs, real hands/feet, helmet+visor assembly, bevelled armor plates, baked normal+roughness, grounded in-engine.
> **Agent**: implementation agent

> **Before writing any code, re-read `context/plans/RULES.md` in full.**
> For historical context, completed plans live in `context/plans/completed/`.

---

## TL;DR

**What**: Replace Plan 02's smooth-loft Kess with a segmented, plate-armoured
rebuild (still 100% script-generated, still one character) and give the
engine normal/roughness response, emissive visor and a blob shadow.

**Deliverables**:
1. New `build_kess.py` form: joint breaks, hands, feet, visor assembly, intersecting backpack, beveled plates; clay/closeup gates reviewed by neckbeard + hoodie.
2. 2048 atlas + normal/roughness bake (texel-density-aware UVs, no painted seams).
3. PDM1 v2 exporter/loader, tangent-free normal mapping + roughness specular + emissive visor + blob shadow in `world.frag`/`main.cpp`.
4. Paired review packet + full project gate.

**Estimated effort**: Large (3 days).

---

## Scope

**In**: `tools/blender/build_kess.py`, `tools/blender/paint_kess_atlas.py`
(new bake/paint), `tools/blender/export_character.py`,
`games/plane-demo/src/main.cpp`, `games/plane-demo/shaders/world.frag`,
`games/plane-demo/assets/kess.pdm`, `model_scratch/plane-demo/kess/`,
`tools/blender/make_review_packet.py`.
**Out**: animation/rigging, shadows beyond the blob, HDR/bloom, world/NPC
texturing, glTF, height/parallax maps. If the work must cross this line,
**stop** and record a blocker in the tracker instead of expanding scope.

---

## Context

Plan 02 delivered a coherent stylized-indie character that passes at game
distance and fails in closeup. The user verdict (2026-12-19): "nowhere
close to AAA, hell not even indie trash quality." Reviewers agreed:
smooth capsule lofts, painted wobbly seams, box visor, featureless
limbs, floating backpack. Proportions were never the problem — form is.

### Pre-Identified Bug/Issue

```bash
$ ls model_scratch/plane-demo/kess/render_closeup_head.png
model_scratch/plane-demo/kess/render_closeup_head.png
# 1024 head closeup: helmet is a featureless rounded box; visor is a
# jagged cyan blob; panel lines are shaky freehand strokes.
$ grep -n 'loft(bm' tools/blender/build_kess.py | wc -l
7   # every limb is one smooth loft ring-stack; no joint breaks
```

### Why [Approach]

**Form-first, scripted**: rebuild geometry with mechanical segmentation
(joints, plates, hands) and bake normals from bevels — all in Python,
reproducible, no hand-sculpting. Rejected: hand-sculpting via live
Blender sessions (not reproducible from a committed script; Rule A.5),
and "just more tris" (Plan 02 already proved tri count is not the
problem — what the tris buy is). Rejected: tangent-space normal maps
(needs per-vertex tangents in the format); tangent-free derivative
normals keep PDM1 v2 simple.

### Key Facts

| Fact | Value | How confirmed |
|---|---|---|
| Current Kess | 9,792 tris, 1024 atlas, albedo+AO only | `ATLAS_PAINTED islands=200 tris=9792` (T4, 2026-12-19) |
| Loader caps | tris 10,000, tex 1024 | `main.cpp:946` `kCharMaxTris`, tex check; `export_character.py:28` |
| PDM1 layout | v1: header `<4sIIIII` + verts(32B) + idx + RGBA atlas | `export_character.py` docstring; `main.cpp:964` version check |
| AO bake headless | Cycles CPU works; active-object rule | `context/distilled.md` "AO bake" [LIVE 2026-12-19] |
| Normal bake headless | unconfirmed | Confirm in T3 (Cycles `type='NORMAL'`) |
| `make_light` semantics | vector = travel direction | `context/distilled.md` Plan 02 lessons |
| White specks in renders | EEVEE glints, not atlas | kess.pdm max texel lum 0.775, zero >0.85 (2026-12-19) |

### Rejected Claims

- "Specks are stray atlas texels" — do NOT re-fix. Verified: 0 of
  1,048,576 texels above luminance 0.85 in `kess.pdm`; in-game shader
  is diffuse-only. Preview-only specular glints.
- "Orange triangle from the neck is a geometry bug" — do NOT remove.
  It is the antenna fin embedded in the backpack, reseated T6 (y=0.36).

---

## Step-by-Step Tasks

### T1: Form spec and clay blockout

**File**: `tools/blender/build_kess.py` (rewrite), `model_scratch/plane-demo/kess/form_spec.md` (new)

**What to do**: Write `form_spec.md` (proportions kept: 1.78 m, 1:6.5
head; new rules: upper/lower limb segments with joint breaks at elbow
and knee, armor plates raised ≥1 cm off surfaces, backpack front face
inside torso back surface, hands/feet as parts not blobs, visor as
frame + inset lens). Rebuild `build_kess.py` as a clay blockout:
segmented arms/legs, joint spheres, simple hand/foot blocks, helmet
shell + visor frame, backpack intersecting torso, pauldron on shoulder
joint. No textures/materials beyond clay. Subsurf level 1.

**Verify**:
```bash
blender --background --python tools/blender/build_kess.py 2>&1 | grep -E 'KESS_SHAPED|FAIL|Error|Traceback'
blender --background model_scratch/plane-demo/kess/kess.blend --python tools/blender/render_views.py -- --object kess --out-dir model_scratch/plane-demo/kess --resolution 512 --gate clay --turntable 8 2>&1 | grep -E 'TRIS|HEIGHT_M|WROTE|FAIL'
./games/plane-demo/build/plane-demo --self-test   # → all PASS (asset unchanged)
```
Expected: `KESS_SHAPED` with tris ≤ 20,000; turntable shows joint
breaks and attached parts from all angles. **Look at the turntable** —
neckbeard + hoodie image-review before T2.

**Commit**: `[idtech][P3][T1][art] form spec and clay blockout` — *tracker row in the same commit.*

### T2: Detail geometry and closeups

**File**: `tools/blender/build_kess.py`

**What to do**: Hands: palm box + 4 finger boxes + thumb, creased.
Feet: heel block + toe block + ankle gap. Helmet: face plate, visor
frame (raised border), inset lens (proud ≤ 2 mm, emissive-ready
material). Armor plates: raised beveled boxes on chest, shoulder,
shin, forearms — geometry, not paint. Backpack: front face inside
torso surface. Pauldron: mounted on shoulder joint ring. Keep
`loop_total ≤ 4` and tris ≤ 20,000 asserts before save.

**Verify**:
```bash
blender --background --python tools/blender/build_kess.py 2>&1 | grep -E 'KESS_SHAPED|FAIL|Error|Traceback'
blender --background model_scratch/plane-demo/kess/kess.blend --python tools/blender/render_views.py -- --object kess --out-dir model_scratch/plane-demo/kess --resolution 512 --gate clay --turntable 8 --closeup 2>&1 | grep -E 'TRIS|HEIGHT_M|WROTE|FAIL'
./games/plane-demo/build/plane-demo --self-test   # → all PASS
```
Expected: closeups show hands, visor frame, plate edges as form.
**Look at closeups** — neckbeard + hoodie image-review before T3.

**Commit**: `[idtech][P3][T2][art] detail geometry: hands, visor, plates` — *tracker row in the same commit.*

### T3: 2048 atlas, normal + roughness bake, repaint

**File**: `tools/blender/paint_kess_atlas.py` (rewrite)

**What to do**: Spike first: bevel-only vs bevel+Subsurf level 2
normal bake on the duplicate — pick the variant that keeps plate
centres flat (subsurf rounds them), pin the selected-to-active
extrusion distance, record in `context/distilled.md`. UV:
texel-density-aware — head/torso islands largest, merge the ~100
tiny rivet islands, seams at material/plate edges only, and **dilate
every island by ~8 texels** (tangent-free derivatives are garbage
across island boundaries — T4 shading must not glitch at seams).
Bake on the static mesh: AO (as T4, into albedo alpha) + NORMAL from
the winning bevel duplicate (bake `type='NORMAL'`, normal atlas 2048
same dims as albedo). Roughness is **not** a Cycles bake type: paint
it manually (PIL/numpy) into normal-atlas alpha — armor semi-gloss,
joints matte, lens glassy. Albedo paint: world-space value breakup
(darken undersides/crotch/armpits, lighten head top), panel lines
ONLY along real plate edges (sharp dihedral edges), no freehand
seams. Prints `ATLAS_PAINTED` + AO/normal stats; fails on blank
bake or flat albedo. Closeups at 2048, inspected specifically at
island seams for normal discontinuities.

**Verify**:
```bash
blender --background model_scratch/plane-demo/kess/kess.blend --python tools/blender/paint_kess_atlas.py 2>&1 | grep -E 'ATLAS_PAINTED|AO_MEAN|FAIL|Error|Traceback'
test -s model_scratch/plane-demo/kess/kess_ao.png && test -s model_scratch/plane-demo/kess/render_closeup_head.png
./games/plane-demo/build/plane-demo --self-test   # → all PASS (asset unchanged)
```
Expected: normal bake is real (not blank: sampled normal z-variance
> 0); closeups show plate edge highlights, value breakup, no scribbles.
**Look at closeups** — neckbeard + hoodie image-review before T4.

**Commit**: `[idtech][P3][T3][art] 2048 atlas with normal and roughness bake` — *tracker row in the same commit.*

### T4: PDM1 v2, tangent-free normals, emissive visor, blob shadow

**File**: `tools/blender/export_character.py`, `games/plane-demo/src/main.cpp`, `games/plane-demo/shaders/world.frag`

**What to do**: Exporter: `MAX_TRIS` 20,000, `MAX_TEX` 2048, writes
version 2 with normal atlas (same dims as albedo) after the albedo
bytes; `--normal-image` required for v2. Loader: accept v1 (no
normal) and v2 (trailing normal atlas, exact-size check); caps
`kCharMaxTris` 20,000, tex 2048 (loader, exporter, self-test sites
all listed). Descriptors: world descriptor set gains binding 1
(normal sampler); second `VkImage` upload; **both** world and mirror
layouts updated; v1 assets bind a 1×1 dummy normal texture
`(0.5, 0.5, 1.0)` so the v2 shader never fetches undefined memory.
Space consistency: add `mat4 model` to `WorldPush` (128→192 B,
≤256 limit), `world.vert` sets `vWorldPos = model * inPos` (identity
for world geometry), so Blinn view vector `camPos - vWorldPos` is
correct for the character. `world.frag`: tangent-free normal
perturbation (derivatives of `vWorldPos`/`vUv`, flat-normal fallback
on degenerate determinants) gated on `styleFlags > 0.5`; roughness
from normal-atlas alpha driving a small Blinn spec term for the
character only; emissive boost where albedo matches the visor cyan
range — **binary spike**: if any non-visor texel falls in the cyan
range, escalate to a reserved-UV-corner flag in the same task, do
not tune thresholds. Blob shadow: dedicated shadow pipeline clone
(alpha blending, depth-write off, `styleFlags = kStyleBlob` 0.5
dead zone: no texture, no grid) with a radial-falloff disc at ground
level (`y = 0`, does not follow `jumpHeight`), drawn with `charBuf`
in the reflection pass only. Headless `--closeup` flag: dedicated
camera 1.5 m from the player for the in-engine closeup gate (EEVEE
closeups lie; the character's final look must be seen in-engine).

**Verify**:
```bash
blender --background model_scratch/plane-demo/kess/kess.blend --python tools/blender/export_character.py -- --object kess --image kess_atlas --normal-image kess_normal --output games/plane-demo/assets/kess.pdm 2>&1 | grep -E 'TRIS|WROTE|FAIL'
cmake --build games/plane-demo/build && ./games/plane-demo/build/plane-demo --self-test
VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.x86_64.json ./games/plane-demo/build/plane-demo --headless --screenshot /tmp/plane-p3.ppm --z -5
VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.x86_64.json ./games/plane-demo/build/plane-demo --headless --screenshot /tmp/plane-p3-closeup.ppm --closeup
```
Expected: export prints version 2 + 2048 atlas; self-test all PASS;
**look at both PPMs** — mirror: visor glows, plate edges highlight,
character grounded by shadow disc, not flat. Closeup: normals/spec
read in-engine (not EEVEE), seams show no derivative streaks.
Record frame-time before/after in the tracker.

**Commit**: `[idtech][P3][T4][assets] PDM1 v2 with normals, emissive visor, blob shadow` — *tracker row in the same commit.*

### T5: Review packet and full gate

**File**: `tools/blender/make_review_packet.py`, `model_scratch/plane-demo/kess/review/`

**What to do**: Packet v2: paired closeups (new Blender 2048 vs
in-engine `--closeup`), paired distance shot (Blender 512 vs
in-engine gameplay camera), atlas + normal contact sheet, studio
strip. Consult neckbeard + hoodie on the packet; record verdict and
remaining gaps in the tracker. Run the full project gate (Rule A)
before committing.

**Verify**:
```bash
PYTHONDONTWRITEBYTECODE=1 python3 tools/blender/make_review_packet.py && test -s model_scratch/plane-demo/kess/review/paired_closeups.png
for preset in gcc-debug gcc-release clang-debug clang-tsan; do cmake --preset "$preset" && cmake --build --preset "$preset" && ctest --preset "$preset" || exit 1; done
./scripts/tests/build-engine.test.sh
```
Expected: packet on disk, **looked at**, reviewer verdict recorded,
gate green.

**Commit**: `[idtech][P3][T5][art] review packet for quality rework` — *tracker row in the same commit.*

---

## Critical Files

| File | Change | Priority |
|------|--------|----------|
| `tools/blender/build_kess.py` | Segmented rebuild: joints, hands, visor assembly, plates | P0 |
| `tools/blender/paint_kess_atlas.py` | 2048 atlas, normal+roughness bake, value-breakup paint | P0 |
| `tools/blender/export_character.py` | PDM1 v2 + normal atlas, caps 20k/2048 | P0 |
| `games/plane-demo/src/main.cpp` | v1+v2 loader, blob shadow, self-test | P0 |
| `games/plane-demo/shaders/world.frag` | Tangent-free normals, roughness spec, emissive visor | P0 |
| `tools/blender/make_review_packet.py` | Packet v2 (normal sheet, new closeups) | P1 |

---

## Open Questions / Risks

1. **Risk: normal bake fails headless / is blank.** *Mitigation*: T3 opens with a spike on the duplicate-mesh bevel bake; record in `context/distilled.md` before building the pipeline on it.
2. **Risk: 2048 + normals exceed mirror-pass budget on lavapipe.** *Mitigation*: T4 measures headless render time; normal fetch is one extra sample, no format bump beyond v2.
3. **Question: should the visor be emissive by albedo-match or a material flag?** *How we'll settle it*: T4 spike — albedo-match first (no format change); if false positives appear on trim, add a visor flag via a reserved UV corner texel.
4. **Risk: blob shadow with `styleFlags = 0.5` dead zone confuses future readers.** *Mitigation*: named constant `kStyleBlob` at both sites, comment in `world.frag` that 0.5 is deliberate (no texture, no grid) and only used by the dedicated shadow pipeline.

---

## Verification Checklist

- [x] T1: `KESS_SHAPED` 3,440 tris; clay turntable reviewed by neckbeard + hoodie (2 rounds, patch confirmed)
- [x] T2: closeups show hands/visor/plates as form; reviewed by neckbeard + hoodie (2 rounds, patch confirmed)
- [x] T3: `ATLAS_PAINTED` with real normal bake; 2048 closeups reviewed (2 rounds; cage bake NORMAL_STD 0.38->0.07)
- [x] T4: PDM1 v2 export + self-test; mirror PPM and in-engine `--closeup` PPM show normals/visor/shadow; frame time recorded (~50 ms v1 -> ~96 ms v2 headless wall, init-upload dominated)
- [x] T5: packet on disk and looked at; reviewer verdict recorded (conditional pass -> --closeup-head re-shoot -> both confirm); full gate passes
- [ ] All: the project gate (Rule A) passes on the final commit
- [ ] All: findings harvested into `context/` (Rule D) — bytes on disk, re-read
- [ ] All: plan + tracker `git mv`'d to `completed/`, `SERIES.md` marked done (Rule C)
