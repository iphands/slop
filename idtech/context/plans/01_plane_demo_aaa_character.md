# Plan 01 — plane-demo AAA character

> **Status**: in-progress
> **Created**: 2026-12-19
> **Depends on**: N/A
> **Goal**: One Blender-made, textured character renders correctly in `plane-demo` — including in the mirror reflection — replacing the box-built player body, with the prototype choice recorded on evidence.
> **Agent**: implementation agent

---

> **Before writing any code, re-read `context/plans/RULES.md` in full.**
> For historical context, completed plans live in `context/plans/completed/`.

---

## TL;DR

**What**: Take `plane-demo` from all-procedural-boxes / flat vertex colours toward "AAA graphics" in the one place it already needs a character — the mirror player model — by modelling three prototype characters in Blender, picking one on renders, proving a Blender→Vulkan asset path with the rough winner, then refining the winner and re-exporting it in-game.

**Deliverables**:
1. Three invented prototype characters under `model_scratch/plane-demo/<name>/` (`.blend`, bio, fixed-name render set), a contact sheet, and a recorded pick (T1–T5).
2. A committed, scriptable Blender→binary export path (`tools/blender/export_character.py`, `blender --background`, no MCP dependency) and an engine loader that draws the rough winner textured in the mirror pass (T6–T8).
3. The winning character refined to the plan's budgets (≤5k tris, one 1024×1024 atlas) and re-exported in-game, with a before/after sheet (T9).
4. Hemisphere ambient lighting polish in `world.frag`, verified by headless screenshot (T10).

**Estimated effort**: Large (3 days). W1–W2 are the de-risking core; T9 refinement is the only open-ended art task.

---

## Scope

**In**: `games/plane-demo/` (renderer, one shader), `tools/blender/` (new), `model_scratch/plane-demo/` (new), `.gitignore`.
**Out**: drones/enemies/pickups/gun re-texturing, animation/skinning (no skeletal infrastructure exists — every mesh here is a **static posed mesh**), shadows, HDR/tone-mapping, post-processing (SSAO/bloom), environment-prop modelling, a second character, and any `idtech45` engine work. If a task needs to cross this line, **stop** and record a blocker / Follow-up in the tracker instead of expanding scope. "AAA" in this plan means the observable deliverable above — a textured, refined character in the live mirror — not a general graphics overhaul.

---

## Context

Today every mesh in `plane-demo` is axis-aligned boxes with flat vertex colours lit by one directional light (`games/plane-demo/src/main.cpp:514-659`, `shaders/world.frag`). The demo's one genuine visual feature is the planar-reflection mirror, and the player body exists **only** as a box assembly drawn in that reflection pass (`src/main.cpp:576-580, 626-649`) — the smallest-blast-radius place to put a real character. The user asked for Blender-modelled prototype characters with invented bios, a reviewer pick, refinement to AAA quality, and artifacts kept in `./model_scratch/<game>/<name>/` for inspection. Approach was reviewed with neckbeard and hoodie on 2026-12-19 (see tracker Notes / Deviations for the wave-order correction: engine path *before* refinement).

### Pre-Identified Bug/Issue

No bug — a feature. Today's behaviour: the player seen in the mirror is 13 boxes, and the gate passes on that.

```bash
$ ./games/plane-demo/build/plane-demo --self-test
PASS: reflectPoint mirrors across plane
PASS: reflectVector flips forward direction
PASS: projective mirror sampling: mirror point projects to same NDC as world point
PASS: projective mirror sampling: world point in front of virtual camera
PASS: matModel(-yaw) maps local -z to Game::forward()
PASS: matModel(-yaw) maps local -z to Game::forward()
PASS: matModel(-yaw) maps local -z to Game::forward()
PASS: matModel(-yaw) maps local -z to Game::forward()
PASS: visor is on screen, in front of the virtual camera, above the mirror plane
PASS: instance mvp order: viewProj * model projects the origin to screen centre
PASS: player start is free
PASS: mirror backer blocks movement
PASS: interior wall blocks movement
PASS: LOS blocked by mirror backer
PASS: LOS open in free space
PASS: forward input moves player toward mirror
PASS: firing spawns a plasma bolt
PASS: bolt damages a drone
$ grep -n 'part(' games/plane-demo/src/main.cpp | head -3
637:    part(-0.16f, 0.12f, 0.78f, 0.0f, 0.22f, 0.26f, armor);       // legs
638:    part(0.16f, 0.12f, 0.78f, 0.0f, 0.22f, 0.26f, armor);
639:    part(-0.16f, 0.0f, 0.12f, -0.05f, 0.24f, 0.42f, armorDark);  // boots
```

### Why [Approach]

**Waves in order: prototypes → engine asset path on the rough winner → refinement → lighting polish.** The rejected alternative was refining the winner in Blender first: "AAA" would then be judged only in Blender renders the project gate cannot see (Rule A.4), and polish could be wasted on things the pipeline cannot consume (e.g. tangent-space normal maps with no tangent attribute). Exporting the rough winner through the real pipeline first makes every later refinement measurable in the headless screenshot.

**Custom minimal binary asset format + committed Blender export script** (rejected: glTF/GLB and OBJ+PNG). The codebase has zero third-party libraries (`games/plane-demo/CMakeLists.txt:11-15,47` — only Vulkan, SDL2, `glslc`, `xxd`) and one 2258-line translation unit. GLB would mean hand-rolling a JSON parser plus vendoring a PNG decoder; OBJ+PNG needs an MTL parser, a PNG decoder, and still has no embedded textures. A ~50-line `bpy` script writing a header + pos/normal/uv + indices + raw RGBA atlas blob matches `WorldVertex`'s needs exactly, needs no new dependency, and is runnable as `blender --background --python tools/blender/export_character.py` — so no task's Verify depends on a live MCP session. glTF is the documented upgrade path (Follow-up) when a second consumer appears. The binary the engine loads lives tracked under `games/plane-demo/assets/`; `model_scratch/` is only the working/review area.

### Key Facts

| Fact | Value | How confirmed |
|---|---|---|
| All geometry is procedural boxes; no asset loader | `addBox`/`addVmBox` only; `WorldVertex{pos, normal, color}` at `src/main.cpp:500-502` | `grep -n` on `src/main.cpp`, 2026-12-19 |
| Single directional light, no textures/PBR/shadows | `world.frag`: `0.38 + 0.62*diff`, procedural panel lines + fog | Read `shaders/world.frag`, 2026-12-19 |
| Player body drawn only in reflection pass | Dedicated `playerVerts` buffer, `src/main.cpp:576-580`; mirror pass re-draws world + player, `:1885-1886` | Read `src/main.cpp`, 2026-12-19 |
| `WorldPush` is exactly 128 bytes; device limits never queried | `static_assert(sizeof(WorldPush) == 128)` at `src/main.cpp:887`; no `VkPhysicalDeviceLimits` query | `grep` on `src/main.cpp`, 2026-12-19 |
| Descriptor plumbing is pipeline-specific | `worldLayout` has no descriptor set (push constants only); HUD has `hudSet`; reflection uses separate `worldRefPipe` | Read `src/main.cpp:940-944`, 2026-12-19 |
| A texture upload path exists (HUD font) | `vkCreateSampler` / font texture at `src/main.cpp:1542` | Reviewer verification, 2026-12-19 |
| Player convention | Origin at feet, facing `-z`, visor ~1.6 m; `matModel` yaw CCW-positive vs game yaw CW-positive (`src/main.cpp:626-649, 1851-1852`) | Read `src/main.cpp`, 2026-12-19 |
| Gate passes today | `--self-test` exit 0, all 18 `PASS:` lines | Ran `./games/plane-demo/build/plane-demo --self-test`, 2026-12-19 |
| Blender reachable | Live MCP: Blender 5.3.1, default scene, EEVEE; `blender` CLI on PATH | `execute_blender_code` probe + `blender --version`, 2026-12-19 |
| `model_scratch/` does not exist; `.gitignore` covers only `/vendor/`, `/build/`, `games/plane-demo/build/` | — | `ls` / `cat .gitignore`, 2026-12-19 |
| Python 3.12 with PIL 13 available (contact-sheet script only) | `python3 -c "import PIL"` → `PIL 13.0.0` | Ran, 2026-12-19 |
| Asset-path / CWD resolution, lavapipe limits, half-res reflection benefit | unconfirmed — confirm in T7 / T8 | — |

### Rejected Claims

- **"The mirror pass needs instancing work for a character."** No — drones are drawn per-instance with per-draw push constants (`src/main.cpp:1786-1799`); the player body is one dedicated buffer. A static character needs no instancing change.
- **"Reflection clipping/fog will be correct for free on a textured character."** `world.vert` sets `vWorldPos = inPos` (local space) for model-transformed draws (`src/main.cpp:1872-1877` wart). The character inherits this artifact; do not "fix" it inside T8/T9 — record it and keep the scope.

---

## Step-by-Step Tasks

**Wave 1 — Prototypes.** Exit gate: three characters with bios + fixed-name render sets, a contact sheet, and a recorded pick in the tracker.
**Wave 2 — Engine asset path.** Exit gate: rough winner drawn textured in the mirror headless screenshot, gate green.
**Wave 3 — Refinement.** Exit gate: refined winner re-exported, in-game, before/after sheet.
**Wave 4 — Polish.** Exit gate: hemisphere ambient verified in screenshot.

**Gate per task (Rule A.1/B.5)**: T1–T5 touch no build component — `--self-test` sanity only, stated in each Verify. T6–T9 run the plane-demo gate steps (configure/build, `--self-test`, headless screenshot where applicable). T10 runs the full project gate (all four safety-probe presets + build-engine tests) before commit.

### T1: Export contract, budgets, and scratch hygiene

**File**: `.gitignore`, `model_scratch/plane-demo/README.md` (new), `tools/blender/render_views.py` (new)

**What to do**: Write the contract the whole plan obeys, in `model_scratch/plane-demo/README.md`:
- Binary format: magic + version, vertex count, index count, texture dims (header order: `magic(4s) version(I) vert_count(I) index_count(I) tex_w(I) tex_h(I)`); per vertex `float3 pos, float3 normal, float2 uv`; `uint32` indices; one raw RGBA8 atlas blob (no mips in Plan 01). Little-endian, `struct.pack`-written.
- Coordinate contract: plane-demo is metres, Y-up, origin at feet, facing `-z`. Blender is **Z-up** by default, so the export script converts on export: `(x, y, z)_Blender → (x, z, y)` (Y-up, facing `-z`) and **reverses index winding** (the y/z swap is a reflection, so unflipped faces would be inside-out). All transforms applied before conversion. The one-liner for re-rendering review views goes in the scratch README.
- Shared render rig: one committed `tools/blender/render_views.py` used by T2–T4 and T9 for all six views — fixed FOV, subject normalised to ~60% of frame height, one key + one fill light, neutral background, identical for every character (the contact sheet must compare designs, not framing). T2–T4 render through this script, not ad-hoc MCP calls.
- Budgets (acceptance criteria, not targets): ≤5,000 triangles per character; one 1024×1024 atlas; one material; static posed mesh only (no rig/armature in the export).
- Review layout per character: `model_scratch/plane-demo/<name>/` with `bio.md`, `<name>.blend`, and fixed-name renders `render_front.png`, `render_threequarter.png`, `render_side.png`, `render_back.png`, `render_inscene.png` (hangar + mirror + 1.8 m scale reference), `render_beauty.png` (single key light, fog mood). Tracked: `bio.md` + 512 px renders. Gitignored: `*.blend` and full-res renders (add entries to `.gitignore`; the winner's `.blend` gets an explicit negation in T5).

**Before**: `.gitignore` is only `/vendor/`, `/build/`, `games/plane-demo/build/`.

**Verify**:
```bash
git check-ignore -v model_scratch/plane-demo/kess/render_front_full.png   # → ignored (full-res)
grep -q 'model_scratch' .gitignore && test -f model_scratch/plane-demo/README.md  # → exit 0
blender --background --python tools/blender/render_views.py -- --object Cube --out-dir /tmp/opencode/rv-smoke --resolution 512  # → 6 non-empty PNGs, TRIS/HEIGHT_M/WROTE printed
./games/plane-demo/build/plane-demo --self-test   # → all PASS (unchanged)
```
Expected: contract + ignore rules on disk, self-test unaffected.

**Commit**: `[idtech][P1][T1][scratch] freeze character export contract and budgets` — *commit before marking done (Rule B), tracker row in the same commit.*

### T2: Prototype 1 — Kess (humanoid/mech)

**File**: `model_scratch/plane-demo/kess/` (new)

**What to do**: Model in Blender (MCP for interactive work) a broad-shouldered, tapered-waist maintenance mech-pilot suit, ~1.74 m, mono-visor, asymmetric backpack + antenna. Bio: *Kess is a hangar maintenance mech-pilot who never takes the suit off — the visor is the only part of her that ever gets cleaned.* Write `bio.md` (name, one-line hook, 3-sentence bio, silhouette family, "look at this one thing"). Render the six fixed-name views via `tools/blender/render_views.py` at 512 px (tracked) plus full-res (gitignored), staying inside the T1 budgets. Clay/EEVEE renders: 2–3 material slots (matte hull, glossy visor, emissive trim), action pose, never T-pose.

**Verify**:
```bash
for f in model_scratch/plane-demo/kess/bio.md model_scratch/plane-demo/kess/render_{front,threequarter,side,back,inscene,beauty}.png; do test -s "$f" || exit 1; done
blender --background model_scratch/plane-demo/kess/kess.blend --python-expr "import bpy,sys; t=sum(sum(len(p.vertices)-2 for p in o.data.polygons) for o in bpy.data.objects if o.type=='MESH'); print('TRIS',t); sys.exit(0 if t<=5000 else 1)"
./games/plane-demo/build/plane-demo --self-test   # → all PASS (unchanged)
```
Expected: six non-empty renders, tri count ≤5,000 (exit 0 enforces it), self-test unaffected. **Look at the renders** — silhouette must read in `render_front.png` alone.

**Commit**: `[idtech][P1][T2][art] prototype character Kess (humanoid/mech)` — *tracker row in the same commit.*

### T3: Prototype 2 — Sable (quadruped/drone-creature)

**File**: `model_scratch/plane-demo/sable/` (new)

**What to do**: Model a low, long-bodied four-legged scavenger drone-creature with a sensor-eye stalk and dragging rear cables, ~0.9 m at the shoulder. Bio: *Sable was built to find dropped bolts in the hangar and learned to find things the crew would rather lose.* Same `bio.md` shape and six fixed-name renders via `tools/blender/render_views.py` as T2, same budgets, clay/EEVEE, action pose.

**Verify**: same shape as T2, substituting `sable` — `test -s` on all six renders + bio, tri-count expr exits 0 (≤5,000), `--self-test` all PASS. **Look at the renders** — the quadruped silhouette must not read as "Kess on all fours".

**Commit**: `[idtech][P1][T3][art] prototype character Sable (quadruped/drone-creature)` — *tracker row in the same commit.*

### T4: Prototype 3 — The Ferryman (tall/slender non-humanoid)

**File**: `model_scratch/plane-demo/ferryman/` (new)

**What to do**: Model a ~2.4 m tall, slender, inverted-proportion figure with elongated limbs, coat-like overlapping plates, and a single headlamp — deliberately the non-humanoid contrast. Bio: *The Ferryman carries failed drones to the scrap bay and never explains why he walks so slowly beside them.* Same `bio.md` shape and six fixed-name renders via `tools/blender/render_views.py` as T2, same budgets, clay/EEVEE, action pose.

**Verify**: same shape as T2, substituting `ferryman` — `test -s` on all six renders + bio, tri-count expr exits 0 (≤5,000), `--self-test` all PASS. **Look at the renders** — height/slender silhouette must be obvious against the 1.8 m scale reference in `render_inscene.png`.

**Commit**: `[idtech][P1][T4][art] prototype character Ferryman (tall/slender)` — *tracker row in the same commit.*

### T5: Review packet and pick

**File**: `tools/blender/make_contact_sheet.py` (new), `model_scratch/plane-demo/contact-sheet.png` (new), `.gitignore`

**What to do**: Write a PIL script that grids the three characters' `render_front.png`, `render_threequarter.png`, and `render_inscene.png` images at identical size into `contact-sheet.png` (front is included: T2's decisive view). Give it a `--winner-sheet` mode that grids a rough vs refined pair into `winner-sheet.png` for T9 — T9 must not hand-assemble a sheet. Consult neckbeard and hoodie on the three bios + renders (send snippets/paths, not whole files); record the pick and reasons as a tracker row and in `model_scratch/plane-demo/README.md`. Add a `.gitignore` negation so the winner's `.blend` is tracked (source of truth for re-export).

**Verify**:
```bash
python3 tools/blender/make_contact_sheet.py && test -s model_scratch/plane-demo/contact-sheet.png
git check-ignore -v model_scratch/plane-demo/<winner>/<winner>.blend   # → no output (tracked)
grep -i 'winner' model_scratch/plane-demo/README.md   # → pick recorded
```
Expected: contact sheet exists and **looks** like a fair same-camera comparison; pick is on disk, not just in chat.

**Commit**: `[idtech][P1][T5][art] review packet and pick winning prototype` — *tracker row in the same commit.*

### T6: Binary export script

**File**: `tools/blender/export_character.py` (new), `games/plane-demo/assets/<winner>.pdm` (new, generated)

**What to do**: Write a `bpy` script (stdlib `struct` only) that takes the winner `.blend` + `--object <mesh name> --image <atlas image name> --output <path>` (explicit names — selection/"active" state is not guaranteed in `--background` mode) and writes the T1 binary: apply transforms, convert axes `(x, y, z) → (x, z, y)` and reverse index winding per the T1 contract, export pos/normal/uv + `uint32` indices, pack the named atlas image as raw RGBA8. Must fail loudly on missing mesh/UV/image. Export the rough winner.

**Verify**:
```bash
blender --background model_scratch/plane-demo/<winner>/<winner>.blend --python tools/blender/export_character.py -- --object <winner> --image <winner>_atlas --output games/plane-demo/assets/<winner>.pdm
python3 -c "import struct,sys; d=open('games/plane-demo/assets/<winner>.pdm','rb').read(24); magic,ver,verts,idx,w,h=struct.unpack('<4sIIIII', d); print(magic,ver,verts,idx,w,h); sys.exit(0 if idx<=15000 and w<=1024 and h<=1024 else 1)"
cmake --build games/plane-demo/build && ./games/plane-demo/build/plane-demo --self-test   # → all PASS (unchanged)
```
Expected: exit 0, header parses (magic + version 1), index count ≤15,000 (= 5,000 tris), atlas ≤1024×1024.

**Commit**: `[idtech][P1][T6][assets] Blender binary export script + rough winner asset` — *tracker row in the same commit.*

### T7: Loader, vertex format, texture/descriptor plumbing

**File**: `games/plane-demo/src/main.cpp`, `games/plane-demo/CMakeLists.txt`

**What to do**: (a) Query `VkPhysicalDeviceLimits` and print/record `maxPushConstantSize` and `maxImageSamplerCount`; assert `WorldPush` fits before use. (b) Extend `WorldVertex` with `uv` (vertex data — `WorldPush` size is unaffected; if any push constant is ever added, pad per the std140 vec3 rule at `src/main.cpp:873-887`). (c) Add a loader parsing the T6 binary into vertex/index buffers and uploading the atlas as `VK_FORMAT_R8G8B8A8_SRGB` (albedo only). (d) Add a `VkDescriptorSetLayout` (note: `worldPipe` and `worldRefPipe` already share `worldLayout` — the real hazard is forgetting to *bind* the set in `drawPlayerModel`/mirror draws, not the layout itself). (e) Define asset resolution here: `--assets <dir>` flag defaulting relative to the executable; `--self-test` and `--headless` both use it. Self-test additions: parse the asset and assert magic/version, tri count ≤5,000, atlas dims ≤1024×1024, all uv in `[0,1]`; missing file must fail loudly. Do **not** draw the character yet — the existing box player stays.

**Verify**:
```bash
cmake -S games/plane-demo -B games/plane-demo/build -G Ninja -DCMAKE_BUILD_TYPE=Debug && cmake --build games/plane-demo/build
./games/plane-demo/build/plane-demo --self-test   # → new asset checks PASS, all PASS
VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.x86_64.json ./games/plane-demo/build/plane-demo --headless --screenshot /tmp/t7-smoke.ppm  # → exit 0 (proves device init, limits assert, pipeline/descriptor creation on GPU path; character not drawn yet)
mv games/plane-demo/assets/<winner>.pdm /tmp/ && ./games/plane-demo/build/plane-demo --self-test; echo "exit:$?"  # → non-zero, FAIL loudly; restore asset
```
Expected: limits printed and asserted; headless smoke exits 0; self-test passes only with a valid asset present.

**Commit**: `[idtech][P1][T7][renderer] character asset loader, uv vertex format, descriptors` — *tracker row in the same commit.*

### T8: Draw the rough winner in the mirror pass

**File**: `games/plane-demo/src/main.cpp`, `games/plane-demo/shaders/world.vert`, `games/plane-demo/shaders/world.frag`, `games/plane-demo/README.md`

**What to do**: Replace the box `playerVerts` assembly with the loaded character (origin at feet, facing `-z`, `matModel(-yaw)` as today). Pass `uv` through `world.vert` into `world.frag` (the frag has no uv input today) and sample the atlas **only when `pc.styleFlags` is 1** — the player draw already sets it (`src/main.cpp:1867`), which is the natural gate keeping world geometry on the flat-colour path; do not break panel lines/fog. Asset resolution (`--assets`, T7) is already in place; update the gate commands and `games/plane-demo/README.md` in this commit (observable behaviour change, Rule B.6) to state the mirror now shows the textured character and the expected gate observation. Missing/corrupt asset → non-zero exit in both `--self-test` and `--headless` modes. Keep the reflection-pass-local-space wart as-is (see Rejected Claims).

**Verify**:
```bash
cmake --build games/plane-demo/build && ./games/plane-demo/build/plane-demo --self-test
VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.x86_64.json ./games/plane-demo/build/plane-demo --headless --screenshot /tmp/plane-rough.ppm
cp /tmp/plane-rough.ppm model_scratch/plane-demo/rough-mirror.ppm   # durable "before" for T9 (/tmp is not)
file /tmp/plane-rough.ppm   # → P6, 640x360
```
Expected: **look at the PPM** — the mirror shows a textured character facing the player, not boxes and not a blank/black mirror; self-test all PASS.

**Commit**: `[idtech][P1][T8][renderer] draw exported character as mirror player model` — *tracker row in the same commit.*

### T9: Refine the winner to AAA quality

**File**: `model_scratch/plane-demo/<winner>/`, `games/plane-demo/assets/<winner>.pdm` (regenerated), `model_scratch/plane-demo/winner-sheet.png` (new)

**What to do**: Refine in Blender (MCP) within the T1 budgets. Checks, not adjectives — all four must be visible in the renders: (1) bevels on every hull silhouette edge; (2) 2–3 emissive trim strips following the silhouette, readable in `render_front.png` alone; (3) weight-shift pose with at least one limb crossing the body axis (never T-pose); (4) asymmetric detail on one side only. Proportions/silhouette pass and 2–3 material zones (matte hull / glossy visor / emissive trim) painted into the single 1024 atlas. Re-export with the T6 script (no hand-editing of the `.pdm`), rebuild, and generate `winner-sheet.png` via `make_contact_sheet.py --winner-sheet` (rough = `model_scratch/plane-demo/rough-mirror.ppm` from T8 vs refined, same camera).

**Verify**:
```bash
blender --background model_scratch/plane-demo/<winner>/<winner>.blend --python-expr "import bpy,sys; t=sum(sum(len(p.vertices)-2 for p in o.data.polygons) for o in bpy.data.objects if o.type=='MESH'); print('TRIS',t); sys.exit(0 if t<=5000 else 1)"
blender --background model_scratch/plane-demo/<winner>/<winner>.blend --python tools/blender/export_character.py -- --object <winner> --image <winner>_atlas --output games/plane-demo/assets/<winner>.pdm
cmake --build games/plane-demo/build && ./games/plane-demo/build/plane-demo --self-test
VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.x86_64.json ./games/plane-demo/build/plane-demo --headless --screenshot /tmp/plane-refined.ppm
python3 tools/blender/make_contact_sheet.py --winner-sheet && test -s model_scratch/plane-demo/winner-sheet.png
```
Expected: tri count still ≤5,000; **look at both PPMs** — refined character reads as textured/posed in the mirror, no washed-out sRGB artefact, no missing texture. Record rough vs refined observation in the tracker Evidence table.

**Commit**: `[idtech][P1][T9][art] refine winning character to AAA quality` — *tracker row in the same commit.*

### T10: Hemisphere ambient lighting polish

**File**: `games/plane-demo/shaders/world.frag`

**What to do**: Add a cheap hemispherical ambient term (sky/ground colour by `normal.y`) under the existing directional light, so single-light flatness is reduced without a shadow system. Keep panel lines, hazard stripes, fog, and the character texture path untouched. No push-constant change unless measured necessary — if one is needed, re-check the T7 limits assertion.

**Verify**:
```bash
cmake --build games/plane-demo/build && ./games/plane-demo/build/plane-demo --self-test
VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.x86_64.json ./games/plane-demo/build/plane-demo --headless --screenshot /tmp/plane-ambient.ppm
```
Expected: **look at the PPM** — hangar and mirror character show softer, less flat shading vs `/tmp/plane-refined.ppm`; self-test all PASS. Then run the full project gate (Rule A: all four safety-probe presets + build-engine tests) before commit.

**Commit**: `[idtech][P1][T10][renderer] hemisphere ambient lighting` — *tracker row in the same commit.*

---

## Critical Files

| File | Change | Priority |
|------|--------|----------|
| `games/plane-demo/src/main.cpp` | Loader, `WorldVertex` uv, descriptor sets, limits query, draw loaded character | P0 |
| `games/plane-demo/shaders/world.frag` | Atlas sampling + hemisphere ambient | P0 |
| `tools/blender/export_character.py` | New: scriptable Blender→binary export | P0 |
| `model_scratch/plane-demo/<name>/` | New: 3 prototypes (bio, .blend, renders) + contact/winner sheets | P0 |
| `games/plane-demo/assets/<winner>.pdm` | New: tracked engine asset, generated by T6 script | P0 |
| `.gitignore` | Scratch ignore rules + winner `.blend` negation | P1 |
| `tools/blender/make_contact_sheet.py` | New: PIL contact-sheet generator | P1 |
| `games/plane-demo/CMakeLists.txt` | Only if asset/flag handling needs it | P2 |

---

## Open Questions / Risks

1. **Risk: 5k tris / 1024 atlas cannot read as "AAA".** *Mitigation*: silhouette + material zones + emissive trim are the cheap wins; if the refined winner still reads flat in-game, record it as a tracker deviation and defer texture resolution (not the pipeline) to Plan 02 — do not silently raise the caps mid-plan.
2. **Risk: MCP drops mid-plan.** *Mitigation*: modelling may use MCP, but every task's Verify runs through `blender --background` + committed scripts. If MCP is unavailable, fall back to Blender Python scripts written to disk.
3. **Risk: reflection-pass double cost with a textured character.** *Mitigation*: character is reflection-pass-only (current player-body behaviour), so main-pass cost is unchanged. Half-resolution reflection is a deferred candidate (Follow-up) — decide from measured behaviour, not vibes.
4. **Risk: push-constant / descriptor regression breaks the mirror.** *Mitigation*: T7 queries device limits; `worldPipe`/`worldRefPipe` already share `worldLayout`, so T7's headless smoke proves the set is bound in both draw paths; T8's gate is a looked-at PPM, not just `--self-test`.
5. **Question: which prototype wins?** *How we'll settle it*: T5 — neckbeard + hoodie review of bios/renders + contact sheet, pick recorded in the tracker. No pick, no T6.
6. **Question: asset path convention.** *How we'll settle it*: T7/T8 — `--assets` flag defaulting relative to the executable; gate commands updated in the same commit (Rule A.5).

---

## Verification Checklist

- [x] T1: `git check-ignore` ignores full-res renders; `model_scratch/plane-demo/README.md` states format, coordinate contract, and caps
- [x] T2: six renders + bio for Kess exist; tri count ≤5,000; `--self-test` all PASS
- [ ] T3: six renders + bio for Sable exist; tri count ≤5,000; `--self-test` all PASS
- [ ] T4: six renders + bio for Ferryman exist; tri count ≤5,000; `--self-test` all PASS
- [ ] T5: `contact-sheet.png` exists and is a same-camera comparison; winner recorded in tracker + README
- [ ] T6: `blender --background` export produces a parseable `<winner>.pdm` (magic + version 1)
- [ ] T7: device limits asserted; self-test asset checks PASS with asset, FAIL loudly without it
- [ ] T8: headless PPM shows the textured rough winner in the mirror (looked at, not just written)
- [ ] T9: refined winner ≤5,000 tris, re-exported by script, in-game PPM looked at, before/after sheet on disk
- [ ] T10: ambient PPM looked at vs refined PPM; self-test all PASS
- [ ] All: the project gate (Rule A) passes on the final commit
- [ ] All: findings harvested into `context/` (Rule D) — bytes on disk, re-read
- [ ] All: plan + tracker `git mv`'d to `completed/`, `SERIES.md` marked done (Rule C)
