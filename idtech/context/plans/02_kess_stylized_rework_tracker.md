# Plan 02 — Kess stylized rework — Tracker

## Overview

- Status: 100% complete (6/6 tasks)
- Start date: 2026-12-19
- Plan: `context/plans/02_kess_stylized_rework.md`
- Evidence: `model_scratch/plane-demo/kess/` (proportions sheet, silhouette/clay renders, closeups, `review/` packet), headless PPMs in `/tmp/plane-*.ppm` (looked at, not just written), `--self-test` output. Headless environment: lavapipe `VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.x86_64.json`, Blender 5.3.1.

## Resume Instructions

1. Read the project's root `AGENTS.md`/`CLAUDE.md` (and the parent's, in a sub-project), `context/plans/RULES.md` (in full), then `context/plans/02_kess_stylized_rework.md`.
2. Environment: Blender 5.3.1 (live MCP + CLI on PATH), Vulkan SDK (`glslc`), SDL2, lavapipe ICD, Python 3.12 with PIL. Every Verify runs via `blender --background` + committed scripts; modelling may use MCP but must be reproducible from `tools/blender/build_kess.py`.
3. Ordering: waves in order — design/blockout (T1–T2, Gates 0–2), form (T3), texture (T4, bake spike first), engine/presentation (T5–T6). Per user directive (2026-12-19): do not ask the human for approvals — neckbeard and hoodie review the rendered images instead (silhouette, clay, closeups, mirror PPM), and findings are acted on in the same task. One task per commit; tracker row in the same commit.
4. Commit per task as `[idtech][P2][T<n>][<topic>] <summary>`, with **this tracker's row in the same commit**. Never push; stage explicit paths only.

## Open Unknowns

- Whether `bpy.ops.object.bake` works headless on this machine — spike in T4, record in `context/distilled.md`.
- Whether AO-in-alpha reads at mirror distance — settle in T5; if not, normal-map v2 stays a Follow-up.

## Progress

| # | Task | File / Module | Status | Notes |
|---|------|---------------|--------|-------|
| 1 | T1: Archive v1, proportions and silhouette sheet | `tools/blender/build_kess_v1.py`, `model_scratch/plane-demo/kess/proportions.md` | done | Gate 0/1 approved by human 2026-12-19; v1 archived byte-identical (diff -q), not run (would clobber tracked kess.blend) |
| 2 | T2: Subsurf-cage blockout | `tools/blender/build_kess.py`, `model_scratch/plane-demo/kess/kess.blend` | done | Gates approved by human 2026-12-19; 9,920 tris, 1.767 m evaluated. Premise corrected: ×1.12 oversize rejected (closed lofts preserve extents; support rings fix terminal collapse) |
| 3 | T3: Shape, detail and pose pass | `tools/blender/build_kess.py` | done | Gates approved by human 2026-12-19; 9,792 tris, 1.772 m; both asserts (loop_total ≤ 4, tris ≤ 10,000) before save. Detail boxes embedded on the elliptical torso surface; pauldron seg 12→8 funded detail |
| 4 | T4: UV islands, AO bake and painted atlas | `tools/blender/paint_kess_atlas.py` | done | Bake spike confirmed (distilled.md); ATLAS_PAINTED islands=200 AO_MEAN=0.384 ALBEDO_STD=0.1468 tris=9792. ANGLE_BASED + material seams + radial shell cuts (smart_project scatters subdivided shells). Image review by neckbeard/hoodie: visor/pauldron/trim fixes landed; T4 approved. AO-in-alpha NOT yet wired in `world.frag` (samples .rgb only) — that's T5. 1px white specks in preview renders are EEVEE specular glints (atlas has zero texels >0.85 lum; in-game shader diffuse-only). Single cyan visor strip by design |
| 5 | T5: Exporter dumps real atlas (AO in alpha), tri cap 10,000 | `tools/blender/export_character.py`, `games/plane-demo/src/main.cpp`, `games/plane-demo/shaders/world.frag` | done | Exporter dumps real `img.pixels` from evaluated mesh (to_mesh/to_mesh_clear, determinant + sRGB asserts, black-atlas guard); `world.frag` `base = t.rgb * t.a`; single `kCharMaxTris=10000`. Mirror PPM crop inspected (neckbeard + hoodie): painted texture + AO confirmed; front view only — flip not exhaustively proven |
| 6 | T6: Presentation harness and human review packet | `tools/blender/render_views.py`, `tools/blender/make_review_packet.py`, `model_scratch/plane-demo/kess/review/` | done | Rim 1.5 from behind-top (travel-vector semantics fixed in make_light); packet: paired closeups + atlas contact sheet (PDM1-extracted, flipped upright) + studio strip. Packet review: neckbeard PASS w/ follow-ups, hoodie conditional. Fin floated at y=0.40 (subsurf rounding) — reseated to y=0.36, re-verified at 1024 side. White cross = HUD crosshair (screen-space). Specks disproven: max texel lum in kess.pdm = 0.775, zero >0.85 (EEVEE glints only). AO depth + knee detail carried to Follow-ups |

**Status values**: `pending` | `in-progress` | `done` | `blocked` | `skipped` | `invalid` —
the last three always carry a reason in the row's Notes cell.

## Evidence

| Date | What ran (command / build / input) | Result | Runs | Spread / notes |
|------|------------------------------------|--------|------|----------------|
| 2026-12-19 | Pre-plan baseline: `--self-test` + current `kess.blend` probe | exit 0; 1,736 verts / 910 polys, no modifiers | 1 | v1 is box-assembled; human verdict "awful" (see plan Context) |
| 2026-12-19 | T1: `blender --background --python tools/blender/build_proportions_sheet.py` + Verify block + `--self-test` | PROPORTIONS_SHEET written; artifacts + gitignore checks pass; all PASS | 3 | 1st run: taper boxes double-offset off-frame + AgX grey bg (fixed: mesh-object origin, Standard view transform). Gate 0/1: **approved** by human |
| 2026-12-19 | T2: `build_kess.py` + `--gate silhouette/clay` renders + `--self-test` | KESS_BLOCKOUT tris=9920 height=1.767; 8 gate renders; all PASS | 4 | 1st build: ×1.12 cage → 13,248 tris / 1.983 m (closed lofts don't shrink; fan caps ×24 eval cost). Fixed: S=1.0, n-gon caps, support rings, pauldrons in. Gates: **approved** by human |
| 2026-12-19 | T3: `build_kess.py` + `--gate clay --turntable 8 --closeup` + `--self-test` | KESS_SHAPED tris=9792 height=1.772; 8 turntable + 2 closeups; all PASS | 3 | 1st shaped build: 10,688 tris (assert caught it pre-save). Trimmed leg shin ring + head ring. 1st render: chest detail floated off the ellipse — re-embedded. Gates: **approved** by human |
| 2026-12-19 | T4: AO bake spike + `paint_kess_atlas.py` + closeups + `--self-test` (exit 0, 23 PASS) | ATLAS_PAINTED islands=200 AO_MIN=0.000 AO_MEAN=0.384 ALBEDO_STD=0.1468 tris=9792; gate artifacts present | 6 | ANGLE_BASED failed on closed shells (23/23 unsolved); radial shell cuts fixed it. Stale `kess_atlas` image purge needed (images.new made .001 while materials kept old). Image review (neckbeard/hoodie, 2 rounds): visor emission 3.0→0.8 + reseat, trim strips reseated on torso ellipse, pauldron/hands embedded, roughness up — **T4 approved**. Plan Verify line omits the blend file the script requires |
| 2026-12-19 | T5: exporter `--check` + export + `cmake --build` + `--self-test` (exit 0, 23 PASS) + lavapipe headless screenshot `--z -5` | TRIS 9792, 19584 verts, 1024 atlas; mirror crop inspected (neckbeard + hoodie): painted texture + AO darkening confirmed, no flip/winding evidence, no double-decode | 2 | Exporter exports evaluated mesh (Subsurf applied on disk already, so evaluated == base; live-modifier path exercised only via code review). Front view only — flip not exhaustively proven; harsh AO specks noted as polish |
| 2026-12-19 | T6: rim light + `make_review_packet.py` + fin reseat (y 0.40→0.36) + rebuild/repaint/re-export + full project gate (4 presets ctest 100%, build-engine passed) + `--self-test` (23 PASS) | 6 studio views + 1024 side fin check + packet (paired/atlas/studio) written; fin emerges from backpack at 1024; kess.pdm max texel lum 0.775 (specks = preview glints) | 2 | Packet review: neckbeard PASS w/ follow-ups, hoodie conditional — fin fixed in this task; AO depth/knee detail deferred. Blender preview does not multiply AO (Base Color only), so Blender views read flatter than in-engine |

## Notes / Deviations

- This plan supersedes the numbering in Plan 01's Follow-ups ("Plan 02" for drones/shadows/hangar atlas/glTF/`main.cpp` split). The human scoped this plan to the single character (2026-12-19); those follow-ups remain open and land in a later plan — see Follow-ups below.
- Approach reviewed with neckbeard and hoodie (2026-12-19): AO-in-alpha over normal-map v2; tri cap 10,000; exporter must dump real pixels (flat `slot_color()`/`rasterize()` painting is the highest-risk line); `render_views.py` needs an exit-1-on-exception wrapper.
- **Deviation (T1)**: the plan asked T1 to "pick one industrial-mech reference (record the source)". No single image was fetched; `proportions.md` derives measurements from powered-armor concept conventions + the 1:6.5 stylized-heroic canon and says so. Recorded here per neckbeard's review instead of inventing a citation.
- T1 added `tools/blender/composite_proportions_sheet.py` (plain python3 + PIL): PIL is not importable inside `blender --background`, so the render script subprocesses the composite — matching the repo's `render_views.py` / `make_contact_sheet.py` split.
- **Premise corrected (T2)**: the ×1.12 cage-oversize convention (from hoodie's shrinkage estimate, recorded in proportions.md at T1) was measured wrong — closed lofts preserve extents under subsurf. Cage is built at target dims; terminal-ring collapse is fixed with support rings instead. See `proportions.md` "Cage convention".
- **Deviation (T4)**: paint script applies Subsurf then ANGLE_BASED-unwraps with material seams + a radial cut through every closed shell (ANGLE_BASED cannot solve a closed island; `smart_project` scatters subdivided shells into blob UVs). Overlap check runs at full 1024² (256² missed the visor island hiding inside a hull island). The plan's T4 Verify omits the blend file — the script requires `blender --background <kess.blend> --python ...`.
- **Carry to T5 (T4)**: AO lives in atlas alpha but `world.frag` samples only `.rgb` (neckbeard verified against code). T5 wires `vec4 t = texture(...); base = t.rgb * t.a;`. AO is NOT premultiplied into RGB.
- **Light convention (T6)**: `render_views.make_light`'s vector is a TRAVEL direction (sun -Z aligned to it; source at the opposite side) — a behind-top rim is `(-0.3, -1.0, -0.8)`, not `(0.3, 1.0, 0.8)`. Blender preview renders do not multiply AO alpha (Principled Base Color only), so studio views read flatter than the in-engine mirror — expected, not a texture defect.

## Follow-ups

| Follow-up | Why | Lands in |
|-----------|-----|----------|
| Normal-map v2 (exporter + loader + tangent decode) | Deferred by neckbeard/hoodie: no tangent basis, small payoff under one directional light | Later plan (with lighting upgrade) |
| Roughness/metallic variation | Invisible under diffuse+ambient shader | Later plan (with specular term) |
| Drones/enemies/pickups/gun re-texturing | Plan 01 follow-up; renumbered by this plan's scope | Later plan |
| Animation/skinning | No skeletal infrastructure exists | Later plan |
| One static shadow map + hangar texture atlas | Plan 01 follow-up; renumbered | Later plan |
| Half-resolution reflection pass | Candidate perf mitigation, needs measurement | Later plan |
| glTF/GLB import + vendored PNG decoder | Industry format when a second consumer appears | Later plan |
| `src/main.cpp` split into TUs | Only if it earns its place | Later plan |
