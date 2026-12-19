# Plan 02 — Kess stylized rework

> **Status**: in-progress
> **Created**: 2026-12-19
> **Depends on**: Plan 1
> **Goal**: Replace the box-assembled Kess with a subdivision-cage, stylized-heroic character whose silhouette, proportions, and painted/AO-baked texture read as a well-made game character in Blender renders and in the plane-demo mirror.
> **Agent**: implementation agent

---

> **Before writing any code, re-read `context/plans/RULES.md` in full.**
> For historical context, completed plans live in `context/plans/completed/`.

---

## TL;DR

**What**: Rebuild the single character Kess from scratch as a stylized-heroic mech — subdivision cage instead of boxes, marked-seam UV islands, procedurally painted albedo with baked AO — using silhouette/proportions/clay gates the human sees on every iteration, and ship it through the existing PDM1 pipeline with a real-pixel exporter.

**Deliverables**:
1. Archived v1 (build scripts committed, `kess_v1.blend` backup) and a reference-driven proportions/silhouette sheet (T1).
2. A subsurf-cage blockout and a shaped/detail/posed character passing silhouette, clay, and closeup gates (T2–T3).
3. UV islands with baked AO and a procedurally painted 1024 atlas (real pixels, not flat slot colours) (T4).
4. An exporter that dumps the real atlas (AO in alpha), a 10,000-tri cap enforced everywhere, and the reworked Kess drawn in the mirror (T5).
5. A 3-point + rim presentation harness with head/shoulder closeups and a paired Blender/in-engine review packet (T6).

**Estimated effort**: Large (3 days). Form (T2–T3) and texture (T4) are the art core; gates are cheap and mandatory.

---

## Scope

**In**: `model_scratch/plane-demo/kess/`, `tools/blender/` (new/changed scripts), `games/plane-demo/shaders/world.frag` and `games/plane-demo/src/main.cpp` **only** for AO-in-alpha sampling and the tri-cap constant, `games/plane-demo/assets/kess.pdm` (regenerated).
**Out**: world/NPC/drone/gun texturing, animation/skinning, shadows, HDR/bloom, normal maps, roughness/metallic maps, PDM1 v2, glTF, a second character. Normal-map decoding and roughness variation are Follow-ups for the plan that also upgrades lighting — they are invisible under the current one-directional-light shader. If a task needs to cross this line, **stop** and record a blocker / Follow-up in the tracker instead of expanding scope. "Stylized-heroic" is the style bar (bold silhouette, subsurf-smoothed armor, procedural wear); photoreal anatomy is explicitly not the target.

---

## Context

Plan 01 shipped a Kess built from bmesh boxes + cylinders with a 0.015 bevel and a flat slot-colour atlas (four constant RGBA values rasterized over smart-projected UVs). The human's verdict, 2026-12-19: "looks AWEFUL, nothing like the beautifully meshed and textured characters we see in a real AAA game". Neckbeard and hoodie diagnosed the same failure independently: primitive assembly with no form/design, zero surface information (no AO, no normal relief, no value variation), broken proportions, and a parts-bin pose. Tri count was never the problem (3,388 tris). The export pipeline itself re-paints flat colours over any painted atlas (`export_character.py:154-162`), so texture work would be invisible in-game until T5 fixes it. The rework is scoped to the single character only; Plan 01's other follow-ups (drones, shadows, hangar atlas, glTF, `main.cpp` split) are renumbered out of "Plan 02" by this plan's existence and remain open for a later plan — recorded in this plan's tracker Follow-ups.

### Pre-Identified Bug/Issue

No bug — a quality failure, reproduced visually. Today's Kess in the mirror (Plan 01, T8/T9):

```bash
$ VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.x86_64.json \
    ./games/plane-demo/build/plane-demo --headless --screenshot /tmp/plane-ambient.ppm --z -5
Screenshot written to /tmp/plane-ambient.ppm (640x360)
```

Looked at: green box-torso, floating arms, sticker visor, flat faces — the silhouette test fails at thumbnail size (see `model_scratch/plane-demo/kess/render_front.png`, `render_threequarter.png`). The build scripts that produced it live only in `/tmp/opencode/build_kess*.py` (not committed), so the current asset is not reproducible from the repo.

### Why [Approach]

**Subsurf cage + baked AO + painted albedo, gated by silhouette/clay/closeup renders the human sees each iteration.** The rejected alternatives: (a) more bevels/greebles on the box assembly — bevel is a finish, not a form, and the diagnosis says the failure is design/form/surface data; (b) photoreal sculpting via blind vertex math — neckbeard and hoodie agree scripted organic anatomy cannot reach AAA, and the human chose stylized-heroic; (c) normal maps now — no tangent basis exists in `WorldVertex` (44 B, `static_assert`) and the payoff is small under one directional light; AO-in-alpha is free and visible today. Gates 0–2 on every iteration, not a final beauty sheet: the Plan 01 failure mode was shipping the whole pipeline and revealing quality only at the end.

### Key Facts

| Fact | Value | How confirmed |
|---|---|---|
| Current Kess | 1,736 verts / 910 polys, no modifiers, 4 material slots, beveled boxes+cylinders | `blender --background … --python-expr`, 2026-12-19 |
| Build scripts uncommitted | `/tmp/opencode/build_kess.py`, `build_kess_refined.py` only | `ls`, 2026-12-19 |
| Exporter paints flat colours | `slot_color()` + `rasterize()` at `tools/blender/export_character.py:48,59,154-162` | Read, 2026-12-19 |
| Loader version-locked | `version != 1` rejected at `games/plane-demo/src/main.cpp:964`; exact-size check `:969-974` | Read, 2026-12-19 |
| Shader albedo-only | `texture(characterTex, vUv).rgb` gated by `pc.styleFlags > 0.5`, `world.frag:45`; alpha unused | Read, 2026-12-19 |
| Tri cap enforced in 3 places | `export_character.py` `MAX_TRIS=5000` + `--max-tris`; loader hard reject; self-test check | Read, 2026-12-19 |
| Render harness | key 3.0 + fill 0.6 SUNs, no rim, `taa_render_samples=32`, never saves `.blend` | `tools/blender/render_views.py:152-153`, 2026-12-19 |
| `blender --background` exits 0 on Python exceptions | `render_views.py` has no exit-1 wrapper (unlike `export_character.py:184-190`) | Read + `context/pitfalls.md`, 2026-12-19 |
| AO bake headless on this machine | unconfirmed — confirm in T4 spike | — |
| Exporter rejects modifiers | `export_character.py:85-87` fails on non-empty `obj.modifiers` | Read, 2026-12-19 |

### Rejected Claims

- **"Raise the triangle count to fix quality."** No — 3,388 tris is already in shipped-AAA character budget; the failure is form + surface data. The cap rises to 10,000 as a sanity rail only.
- **"The character looks bad because the renderer is flat."** Partly true, but the silhouette/proportions fail in Blender's own renders too. Renderer work in this plan is limited to AO-in-alpha; the model must pass clay gates first.
- **"Smart-project UVs are good enough."** No — one pass over a joined mesh gives stretch and no seam control, and bake margins need deliberate island packing. T4 uses marked seams.

---

## Step-by-Step Tasks

**Wave 1 — Design + blockout.** Exit gate: proportions sheet approved on shape alone; blockout passes silhouette (black-on-white) and clay gates.
**Wave 2 — Form + detail.** Exit gate: shaped/posed character passes clay turntable and closeup gates.
**Wave 3 — Texture.** Exit gate: painted atlas with baked AO passes 1024 px closeup gates.
**Wave 4 — Engine + presentation.** Exit gate: reworked Kess in the mirror, paired Blender/in-engine review packet, human review recorded.

**Gate per task (Rule A.1/B.5)**: T1–T4 touch no build component — `--self-test` sanity only, stated in each Verify. T5 runs the plane-demo gate steps (configure/build, `--self-test`, headless screenshot). T6 runs the full project gate (all four safety-probe presets + build-engine tests) before commit. **Every Blender task's Verify runs through `blender --background` + committed scripts** — no task may depend on a live MCP session.

### T1: Archive v1, proportions and silhouette sheet

**File**: `tools/blender/build_kess_v1.py` (new, archived from `/tmp/opencode/build_kess_refined.py`), `tools/blender/build_proportions_sheet.py` (new), `model_scratch/plane-demo/kess/proportions.md` (new), `model_scratch/plane-demo/kess/kess_v1.blend` (backup, gitignored)

**What to do**: Commit the v1 build script verbatim (so the shipped asset is reproducible), copy the current `kess.blend` to `kess_v1.blend`, and write `proportions.md`: pick one industrial-mech reference (record the source), head-unit proportions (target ~1:6.5 stylized-heroic), shoulder/waist/head/leg measurements, and the silhouette rules (broad shoulders, tapered waist, helmet volume around the visor, pauldrons attached — not floating). `build_proportions_sheet.py` renders the target proportions as a black-on-white front/side silhouette sheet at grid scale (`proportions_sheet.png`). Show the human Gates 0/1 and record their verdict as a tracker Evidence row in this commit.

**Verify**:
```bash
test -s tools/blender/build_kess_v1.py && test -s model_scratch/plane-demo/kess/proportions.md
test -s model_scratch/plane-demo/kess/proportions_sheet.png
git check-ignore model_scratch/plane-demo/kess/kess_v1.blend
./games/plane-demo/build/plane-demo --self-test   # → all PASS (unchanged)
```
Expected: v1 script committed, backup ignored, proportions sheet on disk with measurements. **Look at the silhouette sheet** — proportions must read before any detail work; verdict recorded in the tracker.

**Commit**: `[idtech][P2][T1][art] archive Kess v1 and proportions sheet` — *commit before marking done (Rule B), tracker row in the same commit.*

### T2: Subsurf-cage blockout

**File**: `tools/blender/build_kess.py` (new), `tools/blender/render_views.py` (evaluated-mesh tri count, exit-1 wrapper, `--gate` modes), `model_scratch/plane-demo/kess/kess.blend` (regenerated, tracked)

**What to do**: Rebuild Kess as a subdivision cage: tapered torso with loop cuts at waist/chest/shoulders, 8-sided limb cylinders with knee/elbow shaping, a real helmet volume around the visor, shoulder pauldrons attached to the torso. `shade_smooth` everywhere. **Keep the Subsurf modifier live** (detail in T3 is built into the cage, then smoothed) — `render_views.py` counts triangles from the *evaluated* mesh (`evaluated_depsgraph_get`) so the gate counts real geometry, and it gains the exit-1-on-exception wrapper plus `--gate clay|silhouette` modes (uniform grey / black-on-white material override, in memory). Keep the T1 coordinate contract (Z-up, feet at origin, facing -Y, one mesh object named `kess`). Render silhouette + clay views and show the human both before proceeding; record the verdict in the tracker.

**Verify**:
```bash
blender --background --python tools/blender/build_kess.py 2>&1 | grep -E 'KESS_BLOCKOUT|Error|Traceback'
blender --background model_scratch/plane-demo/kess/kess.blend --python tools/blender/render_views.py -- --object kess --out-dir model_scratch/plane-demo/kess --resolution 512 --gate silhouette 2>&1 | grep -E 'TRIS|HEIGHT_M|FAIL'
blender --background model_scratch/plane-demo/kess/kess.blend --python tools/blender/render_views.py -- --object kess --out-dir model_scratch/plane-demo/kess --resolution 512 --gate clay 2>&1 | grep -E 'TRIS|FAIL'
test -s model_scratch/plane-demo/kess/render_silhouette_front.png && test -s model_scratch/plane-demo/kess/render_clay_threequarter.png
./games/plane-demo/build/plane-demo --self-test   # → all PASS (unchanged)
```
Expected: TRIS ≤10,000 (evaluated), HEIGHT_M ≈1.78. **Look at silhouette + clay front/three-quarter** — smooth continuous forms, no floating arms, helmet reads as a volume. If the silhouette fails, fix shape here — no detail work yet.

**Commit**: `[idtech][P2][T2][art] subsurf-cage blockout of Kess` — *tracker row in the same commit.*

### T3: Shape, detail and pose pass

**File**: `tools/blender/build_kess.py` (updated), `model_scratch/plane-demo/kess/kess.blend` (regenerated)

**What to do**: Add form and detail **into the cage** (Subsurf stays live; detail at cage resolution, smoothed by the modifier): bevel/inset armor plates as design elements (not smoothing band-aids), panel-line insets, vents/bolts/greebles at shoulder, chest and shin, a real neck transition. Pose it: strong contrapposto — weight on one leg with hip drop, counter-rotated shoulders, head turned a few degrees, one arm forward/bent (not A-frame). The build script asserts `loop_total <= 4` on the evaluated mesh **before** printing `KESS_SHAPED`, so the Verify marker cannot pass on concave N-gons. Render a clay turntable (8 angles) + head/shoulder closeups via `render_views.py --turntable 8 --gate clay` and show the human; record the verdict in the tracker.

**Verify**:
```bash
blender --background --python tools/blender/build_kess.py 2>&1 | grep -E 'KESS_SHAPED|Error|Traceback'
test -s model_scratch/plane-demo/kess/render_turntable_00.png && test -s model_scratch/plane-demo/kess/render_turntable_04.png
./games/plane-demo/build/plane-demo --self-test   # → all PASS (unchanged)
```
Expected: `KESS_SHAPED` printed (only after the N-gon assert passes); clay turntable shows weight shift and attached limbs. **Look at the turntable and closeups** — detail must read as form, not texture.

**Commit**: `[idtech][P2][T3][art] shape, detail and pose pass` — *tracker row in the same commit.*

### T4: UV islands, AO bake and painted atlas

**File**: `tools/blender/paint_kess_atlas.py` (new), `model_scratch/plane-demo/kess/kess.blend` (regenerated)

**What to do**: First, a 5-minute bake spike: bake one AO pass on a test cube headless, record the result in `context/distilled.md`, and make the spike checkable (`grep -q 'AO bake' context/distilled.md` in Verify). Then: mark UV seams per part and unwrap into islands with ≥48 px padding at 1024 (bake margin set explicitly to 16 px in the script); bake AO **directly on the static game mesh** (never add a modifier for the bake) into a node-referenced image named `kess_atlas` — **T4 owns this image**: albedo in RGB, AO in the alpha channel, packed with `img.pack()`. Paint the albedo procedurally into real pixels (per-panel value variation, panel-line darkening, edge wear, visor/trim kept as the brightest accents); save an AO-alone diagnostic `kess_ao.png` alongside. The script prints `AO_MIN`/`AO_MEAN`/`ALBEDO_STD` sampled from the packed image and fails if `AO_MEAN > 0.95` (blank bake) or albedo std is near-flat. Render head/shoulder closeups at 1024 px from the paint script. Time-box the paint recipe: ≤3 script iterations; if the closeup gate still fails, simplify to value variation + panel lines only and record the cut in the tracker.

**Before**:
```python
# export_character.py (current): paints flat slot colours, ignoring any painted image
color = slot_color(mat.name if mat else "hull")
```

**Verify**:
```bash
grep -q 'AO bake' context/distilled.md
blender --background --python tools/blender/paint_kess_atlas.py 2>&1 | grep -E 'ATLAS_PAINTED|AO_MIN|AO_MEAN|Error|Traceback'
test -s model_scratch/plane-demo/kess/kess_ao.png && test -s model_scratch/plane-demo/kess/render_closeup_head.png && test -s model_scratch/plane-demo/kess/render_closeup_shoulder.png
./games/plane-demo/build/plane-demo --self-test   # → all PASS (unchanged)
```
Expected: AO stats prove real occlusion (mean < 0.95); closeups show panel lines, wear and AO grime (not flat colour). **Look at the 1024 px closeups and `kess_ao.png`** — this is the texture gate; flat colour here means the task is not done.

**Commit**: `[idtech][P2][T4][art] UV islands, AO bake and painted atlas` — *tracker row in the same commit.*

### T5: Exporter dumps the real atlas (AO in alpha), tri cap 10,000

**File**: `tools/blender/export_character.py`, `games/plane-demo/src/main.cpp`, `games/plane-demo/shaders/world.frag`, `games/plane-demo/assets/kess.pdm` (regenerated)

**What to do**: Delete the flat `slot_color()`/`rasterize()` painting; dump the atlas image's actual pixels (`img.pixels`, row 0 = v=0, no flip) — T4 already baked AO into the alpha channel, so T5 only samples it: one fetch `vec4 t = texture(characterTex, vUv); base = t.rgb * t.a;` in `world.frag` (styleFlags-gated, as today) — no format bump. Export from the **evaluated** mesh (`evaluated_depsgraph_get` + `to_mesh`) so the live Subsurf modifier is honoured instead of rejected. Raise the tri cap to 10,000 in all three enforcement places (exporter `MAX_TRIS` default, loader hard reject, self-test check) and update the cap statements in `model_scratch/plane-demo/README.md` and `context/distilled.md`. Re-export Kess and re-shoot the mirror.

**Verify**:
```bash
blender --background model_scratch/plane-demo/kess/kess.blend --python tools/blender/export_character.py -- --object kess --image kess_atlas --output games/plane-demo/assets/kess.pdm
cmake --build games/plane-demo/build && ./games/plane-demo/build/plane-demo --self-test
VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.x86_64.json ./games/plane-demo/build/plane-demo --headless --screenshot /tmp/plane-rework.ppm --z -5
```
Expected: export prints TRIS ≤10,000; **look at the mirror PPM** — the reworked Kess reads with painted texture and AO darkening, not flat slot colours.

**Commit**: `[idtech][P2][T5][assets] exporter dumps real atlas with AO in alpha` — *tracker row in the same commit.*

### T6: Presentation harness and human review packet

**File**: `tools/blender/render_views.py`, `tools/blender/make_review_packet.py` (new), `model_scratch/plane-demo/kess/review/` (new)

**What to do**: Add a rim light behind the subject to the harness (exit-1 wrapper already landed in T2; keep studio lighting frozen across iterations), keeping 1024 px head/shoulder closeups produced in T4 as the harness standard. `make_review_packet.py` (PIL) composes the paired packet in `model_scratch/plane-demo/kess/review/`: Blender closeups next to the in-engine mirror screenshot (recorded as "matching framing" — the mirror camera is fixed in `main.cpp`, not a matched transform), plus the atlas contact sheet. Consult neckbeard and hoodie on the packet, record the verdict and any remaining quality gaps as a tracker Evidence row, and run the full project gate before committing.

**Verify**:
```bash
blender --background model_scratch/plane-demo/kess/kess.blend --python tools/blender/render_views.py -- --object kess --out-dir model_scratch/plane-demo/kess --resolution 512 2>&1 | grep -E 'WROTE|FAIL'
PYTHONDONTWRITEBYTECODE=1 python3 tools/blender/make_review_packet.py && test -s model_scratch/plane-demo/kess/review/paired_closeups.png
for preset in gcc-debug gcc-release clang-debug clang-tsan; do cmake --preset "$preset" && cmake --build --preset "$preset" && ctest --preset "$preset" || exit 1; done
./scripts/tests/build-engine.test.sh
```
Expected: six studio views + closeups written; **look at the paired packet** — Blender and in-engine reads agree. Reviewer verdict recorded in the tracker.

**Commit**: `[idtech][P2][T6][art] 3-point presentation harness and review packet` — *tracker row in the same commit.*

---

## Critical Files

| File | Change | Priority |
|------|--------|----------|
| `tools/blender/build_kess.py` | New: subsurf-cage build (replaces uncommitted /tmp scripts) | P0 |
| `tools/blender/paint_kess_atlas.py` | New: UV islands, AO bake, procedural albedo paint | P0 |
| `tools/blender/export_character.py` | Dump real atlas pixels; tri cap 10,000 | P0 |
| `games/plane-demo/src/main.cpp` | Tri-cap constant; AO-in-alpha note | P1 |
| `games/plane-demo/shaders/world.frag` | Sample atlas alpha as AO (styleFlags-gated) | P1 |
| `tools/blender/render_views.py` | Exit-1 wrapper, rim light, closeups | P1 |
| `model_scratch/plane-demo/kess/` | Reworked `kess.blend`, renders, `proportions.md`, `review/` | P0 |
| `games/plane-demo/assets/kess.pdm` | Regenerated from reworked mesh | P0 |
| `tools/blender/build_kess_v1.py` | Archived v1 build (reproducibility) | P2 |

---

## Open Questions / Risks

1. **Risk: AO bake fails headless on this machine.** *Mitigation*: T4 opens with a 5-minute cube spike and records the result in `distilled.md` before building the pipeline on it.
2. **Risk: subsurf cage collapses at poles / non-manifold verts.** *Mitigation*: clay gate (T2) catches it before detail work; keep cage loops clean, no open edges except where intended.
3. **Risk: bake margin bleeds across UV islands.** *Mitigation*: ≥32 px island padding at 1024; closeup gate (T4) is where bleed shows.
4. **Question: does AO-in-alpha read enough in the mirror?** *How we'll settle it*: T5 mirror gate vs T4 closeups; if AO is invisible in-engine, record it and carry normal-map v2 as the Follow-up — do not block T6 on it.
5. **Risk: tri cap raise splits enforcement.** *Mitigation*: T5 changes exporter, loader, self-test and docs in one commit; Verify runs all three paths.

---

## Verification Checklist

- [x] T1: v1 build script committed; `kess_v1.blend` backed up (ignored); proportions sheet with measurements on disk
- [x] T2: blockout passes silhouette (black-on-white) and clay gates; TRIS ≤10,000; `--self-test` all PASS
- [x] T3: no polygons with `loop_total > 4`; clay turntable shows weight shift, attached limbs, pose
- [x] T4: AO bake spike recorded in `distilled.md`; 1024 px closeups show panel lines/wear/AO, not flat colour (image review approved by neckbeard + hoodie; AO-in-alpha wiring carried to T5)
- [x] T5: exporter dumps real atlas pixels; tri cap 10,000 in exporter + loader + self-test; mirror PPM shows painted, AO-darkened Kess (front view only — flip not exhaustively proven)
- [x] T6: rim light + closeups in harness; paired review packet on disk; reviewer verdict recorded (neckbeard PASS w/ follow-ups, hoodie conditional — fin reseat landed); full project gate passes
- [x] All: the project gate (Rule A) passes on the final commit (4 presets ctest 100%, build-engine tests passed, 2026-12-19)
- [ ] All: findings harvested into `context/` (Rule D) — bytes on disk, re-read
- [ ] All: plan + tracker `git mv`'d to `completed/`, `SERIES.md` marked done (Rule C)
