# Plan 01 — plane-demo AAA character — Tracker

## Overview

- Status: 100% complete (10/10 tasks)
- Start date: 2026-12-19
- Plan: `context/plans/completed/01_plane_demo_aaa_character.md`
- Evidence: `model_scratch/plane-demo/` (bios, renders, contact/winner sheets), `games/plane-demo/assets/<winner>.pdm`, headless PPMs in `/tmp/plane-*.ppm` (looked at, not just written), `--self-test` output. Headless environment: lavapipe `VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.x86_64.json`.

## Resume Instructions

1. Read the project's root `AGENTS.md`/`CLAUDE.md` (and the parent's, in a sub-project), `context/plans/RULES.md` (in full), then `context/plans/01_plane_demo_aaa_character.md`.
2. Environment: Blender 5.3.1 (live MCP + CLI on PATH), Vulkan SDK (`glslc`), SDL2, lavapipe ICD, Python 3.12 with PIL (contact sheet only). Blender modelling may use the MCP; every Verify must run via `blender --background` + committed scripts.
3. Ordering: waves in order — W1 prototypes (T1–T5, no pick → no T6), W2 engine path on the rough winner (T6–T8), W3 refinement (T9), W4 lighting (T10). One task per commit; tracker row in the same commit.
4. Commit per task as `[idtech][P1][T<n>][<topic>] <summary>`, with **this tracker's row in the same commit**. Never push; stage explicit paths only.

## Open Unknowns

- ~~Which prototype wins~~ — RESOLVED (T5, 2026-12-19): **kess** (neckbeard + hoodie unanimous). Reasons recorded in the Progress Notes and `model_scratch/plane-demo/README.md`.
- Whether lavapipe's `maxPushConstantSize` / `maxImageSamplerCount` leave headroom — confirm in T7.
- Whether half-resolution reflection is worth it — deferred candidate; decide from measurement in T8/T9, record in Follow-ups either way.

## Progress

| # | Task | File / Module | Status | Notes |
|---|------|---------------|--------|-------|
| 1 | T1: Export contract, budgets, scratch hygiene | `.gitignore`, `model_scratch/plane-demo/README.md` | done | Render rig smoke-tested on default Cube (6 PNGs, TRIS 12, HEIGHT_M 2.000); started state flipped |
| 2 | T2: Prototype 1 — Kess (humanoid/mech) | `model_scratch/plane-demo/kess/` | done | 368 tris, HEIGHT_M 1.750; front/three-quarter looked at — broad-shoulder taper + visor read |
| 3 | T3: Prototype 2 — Sable (quadruped/drone-creature) | `model_scratch/plane-demo/sable/` | done | 380 tris, HEIGHT_M 1.400 (stalk tip); side view looked at — low quadruped reads |
| 4 | T4: Prototype 3 — Ferryman (tall/slender) | `model_scratch/plane-demo/ferryman/` | done | 284 tris, HEIGHT_M 2.380; first build had floating head/cap — fixed heights, re-rendered |
| 5 | T5: Review packet and pick | `tools/blender/make_contact_sheet.py`, `model_scratch/plane-demo/contact-sheet.png` | done | WINNER: kess (neckbeard + hoodie unanimous). T9 warnings: downscale legibility of asymmetry/taper, visor brightest, lift value/rim, rifle-hand reconciliation |
| 6 | T6: Binary export script | `tools/blender/export_character.py`, `games/plane-demo/assets/kess.pdm` | done | Export: 672 verts, 1104 idx, 368 tris, 1024 atlas. 1st run: atlas image purged on save (fixed by wiring into material) + prop_array `.x` bug — see pitfalls.md |
| 7 | T7: Loader, vertex format, texture/descriptor plumbing | `games/plane-demo/src/main.cpp`, `shaders/world.vert`, `shaders/world.frag` | done | Lavapipe limits 256/32768; headless smoke exit 0; missing asset self-test exit 1. Character uploaded, not yet drawn |
| 8 | T8: Draw rough winner in mirror pass | `games/plane-demo/src/main.cpp`, `shaders/world.frag`, `shaders/world.vert`, `games/plane-demo/README.md` | done | Mirror PPM looked at: green Kess + visor/trim read. White cross = HUD crosshair at screen centre (confirmed at yaw 90). First build had all-(0,0) UVs (smart_project needs a selection) — fixed, re-exported |
| 9 | T9: Refine winner to AAA quality | `model_scratch/plane-demo/kess/`, `games/plane-demo/assets/kess.pdm` | done | 3388 tris (bevels), HEIGHT_M 1.780; front/three-quarter + refined mirror looked at — wedge/visor/trim read. Generated-image pixels need img.pack() (see pitfalls) |
| 10 | T10: Hemisphere ambient lighting | `games/plane-demo/shaders/world.frag` | done | Ambient PPM looked at vs refined — floor/walls/shoulder tops lifted. Full gate: 4/4 presets + build-engine tests passed |

**Status values**: `pending` | `in-progress` | `done` | `blocked` | `skipped` | `invalid` —
the last three always carry a reason in the row's Notes cell.

## Evidence

| Date | What ran (command / build / input) | Result | Runs | Spread / notes |
|------|------------------------------------|--------|------|----------------|
| 2026-12-19 | `./games/plane-demo/build/plane-demo --self-test` (pre-plan baseline) | exit 0, 18× `PASS:` | 1 | Player is box-built (`part()` at `src/main.cpp:637+`) — see plan Context |
| 2026-12-19 | Blender MCP probe (`execute_blender_code`) | Blender 5.3.1, default scene, EEVEE | 1 | `blender` CLI also on PATH |
| 2026-12-19 | `blender --background --python tools/blender/render_views.py -- --object Cube --out-dir /tmp/opencode/rv-smoke --resolution 512` (T1 smoke) | exit 0, 6 PNGs 121–201 KB, TRIS 12, HEIGHT_M 2.000 | 1 | Looked at three-quarter + inscene: framing/mirror/1.8 m reference read correctly |
| 2026-12-19 | Kess build + 512/full renders via render_views.py (T2) | exit 0, TRIS 368, HEIGHT_M 1.750, 12 PNGs | 1 | Looked at front + three-quarter: shoulder taper, visor, asymmetric arm read |
| 2026-12-19 | Sable build + 512/full renders via render_views.py (T3) | exit 0, TRIS 380, HEIGHT_M 1.400, 12 PNGs | 1 | Looked at side: low quadruped + stalk + cables read |
| 2026-12-19 | Ferryman build + 512/full renders via render_views.py (T4) | exit 0, TRIS 284, HEIGHT_M 2.380, 12 PNGs | 2 | 1st build: floating head/cap in front view — fixed heights, re-rendered; tall/slender + headlamp read |
| 2026-12-19 | `python3 tools/blender/make_contact_sheet.py` + reviewer pick (T5) | exit 0, contact-sheet.png 344 KB; neckbeard + hoodie both pick kess | 1 | Looked at contact sheet: three silhouettes distinct at thumbnail size |
| 2026-12-19 | `export_character.py --check` + export to `games/plane-demo/assets/kess.pdm` (T6) | exit 0, TRIS 368 VERTS 672 INDICES 1104 ATLAS 1024x1024, header parse OK | 2 | 1st run failed loudly (atlas purged on save); fixed + re-ran |
| 2026-12-19 | T7 build + `--self-test` + lavapipe headless smoke + mv-asset-away test | build clean; 23× PASS; limits 256/32768; smoke exit 0; missing asset exit 1, restored exit 0 | 1 | Box player still drawn; character uploaded only |
| 2026-12-19 | T8 build + headless mirror shots (z=6, -2, -5, yaw 90) | exit 0; mirror shows textured Kess (green hull, cyan visor, orange trim) | 2 | 1st export: all-UV-(0,0) -> black character; fixed selection + re-exported. White cross = HUD crosshair |
| 2026-12-19 | T9 refined Kess: bevels + wedge + trim + pose, re-export, refined mirror (z=-5) | exit 0, TRIS 3388, HEIGHT_M 1.780; winner-sheet.png written | 2 | 1st refined build rendered black hull (image pixels lost on save); fixed with img.pack() + Roughness link, re-rendered |
| 2026-12-19 | T10 hemisphere ambient + full gate (4 presets, build-engine tests) | ambient PPM looked at vs refined; 4/4 presets 100% passed; build-engine tests passed | 1 | No push-constant change needed |

## Notes / Deviations

- Wave order corrected before drafting: neckbeard/hoodie review (2026-12-19) rejected refining the winner before the engine asset path exists — "AAA" must be measurable in the headless screenshot (Rule A.4). Order is now prototypes → engine path on the rough winner → refinement.
- Format corrected: custom minimal binary + committed export script, not glTF/OBJ — zero third-party libraries today; glTF is the documented upgrade path.
- Draft-review corrections applied before commit (neckbeard + hoodie, 2026-12-19): tri-count Verify now counts triangles with an exit-code gate; T1 adds the shared `render_views.py` rig and the Blender Z-up → Y-up axis conversion (y/z swap + winding flip); T7 defines `--assets` and proves GPU paths with a headless smoke; T8 uses `world.vert` + `pc.styleFlags` and updates `README.md`; T9's `--winner-sheet` mode is specified in T5, not improvised.
- Kess carries 4 clay material slots vs the contract's "up to 3" — process drift, not a blocker: export drops materials and paints atlas zones by slot name (T6). Single-material export target applies at T9.
- `bpy.ops.uv.smart_project` with no selection does nothing (UVs stay (0,0)) — select all first. Caught by the T8 mirror shot being all-black, not by any Verify.
- Generated image pixels are not persisted on `.blend` save unless `img.pack()` is called (T9 hull rendered black after reload). Link the image to a non-colour node (Roughness) so renders use the direct Base Color while the image stays a used datablock for the exporter. Both pitfalls recorded in `context/pitfalls.md`.

## Follow-ups

| Follow-up | Why | Lands in |
|-----------|-----|----------|
| Drones/enemies/pickups/gun re-texturing | Plan 01 is player-body only by design | Plan 02 |
| Animation/skinning | No skeletal infrastructure exists | Plan 02+ |
| One static shadow map + hangar texture atlas | Deferred by neckbeard/hoodie scope review | Plan 02 |
| Half-resolution reflection pass | Candidate perf mitigation, needs measurement first | Plan 02 (decide in T8/T9) |
| glTF/GLB import + vendored PNG decoder | Industry format when a second consumer appears | Plan 02+ |
| `src/main.cpp` split into TUs | Only if it earns its place after asset work lands | Plan 02 |
