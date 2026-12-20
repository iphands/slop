# Plan 03 — Kess quality rework — Tracker

## Overview

- Status: 100% complete (5/5 tasks)
- Start date: 2026-12-19
- Plan: `context/plans/03_kess_quality_rework.md`
- Evidence: `model_scratch/plane-demo/kess/` (form spec, clay turntables, closeups, `review/` packet), headless PPMs in `/tmp/plane-*.ppm` (looked at, not just written), `--self-test` output. Headless environment: lavapipe `VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.x86_64.json`, Blender 5.3.1.

## Resume Instructions

1. Read the project's root `AGENTS.md`/`CLAUDE.md` (and the parent's, in a sub-project), `context/plans/RULES.md` (in full), then `context/plans/03_kess_quality_rework.md`.
2. Environment: Blender 5.3.1 (CLI on PATH), Vulkan SDK (`glslc`), SDL2, lavapipe ICD, Python 3.12 with PIL. Every Verify runs via `blender --background` + committed scripts; modelling must be reproducible from `tools/blender/build_kess.py` (no live-MCP-only geometry).
3. Ordering: form (T1–T2) gates texture (T3), which gates engine (T4), then packet (T5). Per user directive: do not ask the human for approvals — neckbeard and hoodie review rendered images at every gate.
4. Commit per task as `[idtech][P3][T<n>][<topic>] <summary>`, with **this tracker's row in the same commit**. Never push; stage explicit paths only.

## Open Unknowns

- Whether Cycles `type='NORMAL'` bake works headless on a bevel+subsurf duplicate — spike in T3, record in `context/distilled.md`.
- Whether 2048 albedo + normal in the mirror pass hurts lavapipe frame time — measure in T4.

## Progress

| # | Task | File / Module | Status | Notes |
|---|------|---------------|--------|-------|
| 1 | T1: Form spec and clay blockout | `tools/blender/build_kess.py`, `model_scratch/plane-demo/kess/form_spec.md` | done | 3,440 tris, 1.768 m, subsurf level 1. Gate round 1: elbow dip 3 mm, floating fingers, neck void, fin sliver. Patch: elbow 0.062, fused hands, collar neck, fin y 0.33, calf bulge, stronger bend. Round 2: both reviewers confirm, proceed to T2. Carried to T2: fin area (spike→fin), chest plate shrink+rim, foot length, hip pinch |
| 2 | T2: Detail geometry and closeups | `tools/blender/build_kess.py` | done | 3,920 tris. Gate round 1: rim slabs intersected, clavicle pillows, fin spike, vents as horns. Patch: stepped rim, flattened clavicle, fin 0.10×0.42, vents mid-back. Round 2: both confirm (hoodie needed a fresh 1024 back view — turntable_04 read stale) |
| 3 | T3: 2048 atlas, normal + roughness bake, repaint | `tools/blender/paint_kess_atlas.py` | done | 114 islands, AO_MIN=0.300, NORMAL_STD=0.0713 (cage bake). Round 1: speckle blamed on noise — root cause was uncaged NORMAL bake (interiors 52% flat). Round 2: both confirm. Yellow fin = intentional TRIM asymmetry |
| 4 | T4: PDM1 v2, tangent-free normals, emissive visor, blob shadow | `tools/blender/export_character.py`, `games/plane-demo/src/main.cpp`, `games/plane-demo/shaders/world.frag` | done | Export 3920 tris 2048 v2; self-test 25 PASS; in-engine closeup confirmed. Blob 0.75/0.75 (0.55/0.55 drew but invisible). Wall time init+3 frames ~50 ms (v1) -> ~96 ms (v2, upload-dominated) |
| 5 | T5: Review packet and full gate | `tools/blender/make_review_packet.py`, `model_scratch/plane-demo/kess/review/` | done | Packet v2: paired closeups/distance, atlas+normal sheet, studio strip. Round 1 conditional pass (engine closeup full-body); added --closeup-head 0.55m, re-shot, both confirm. Full gate green |

**Status values**: `pending` | `in-progress` | `done` | `blocked` | `skipped` | `invalid` —
the last three always carry a reason in the row's Notes cell.

## Evidence

| Date | What ran (command / build / input) | Result | Runs | Spread / notes |
|------|------------------------------------|--------|------|----------------|
| 2026-12-19 | T1: `build_kess.py` + clay turntable 8 + `--self-test` (asset unchanged) | KESS_SHAPED tris=3440 height=1.768; 8 turntables; all PASS | 2 | Round 1 reviewers: elbow dip 3 mm (spec ≥1 cm), fingers unwelded, neck void, fin sliver. Patch landed; round 2 both confirm. Note: turntable index 02 is the pure side (sin/cos), 03 is back-three-quarter — earlier prompt mislabeled it |
| 2026-12-19 | T2: `build_kess.py` + clay turntable 8 + closeups + `--self-test` | KESS_SHAPED tris=3920 height=1.768; 8 turntables + 2 closeups; all PASS | 2 | Round 1: rim slabs, clavicle pillows, fin spike, vents as horns. Patch landed; hoodie initially read stale turntable_04 — fresh 1024 back check (render_back_check_1024.png) confirmed fin+vents. Carry: clavicle cage streak check before bake, fin-tip crest flare wants material break |
| 2026-12-19 | T3: normal-bake spike + `paint_kess_atlas.py` (2048) + 2 closeups | ATLAS_PAINTED islands=114 AO_MIN=0.300 AO_MEAN=0.513 ALBEDO_STD=0.1590 NORMAL_STD=0.0713 tris=3920 | 2 | Round 1 FIX: speckle + AO floor. Root cause: uncaged NORMAL bake (interiors 52% flat). Cage 0.002 -> interiors 100% flat, global 97.2%. Round 2: both confirm; specks = preview glints |
| 2026-12-19 | T4: exporter v2 + engine (WorldPush 192 B, tangent-free normals, visor emissive, blob, --closeup) | Export VERSION 2 2048; self-test 25 PASS; mirror + closeup PPMs looked at | 2 | Cyan spike linear-domain: only visor polys hit. Closeup via mirror failed (virtual camera faces away) -> direct main-pass camera. Blob 0.55/0.55 invisible -> 0.75/0.75 confirmed. Thigh streaks = bevel-edge normals (albedo clean) |
| 2026-12-19 | T5: packet v2 + full gate (4 presets, plane-demo, self-test, build-engine) | Packet 4 sheets on disk + looked at; all presets 100% tests passed; self-test 25 PASS; build-engine tests passed | 2 | Round 1 conditional pass: engine closeup full-body, visor obstructed. Added --closeup-head 0.55m, re-shot, both confirm packet v2 |

## Notes / Deviations

- Plan 02 verdict (neckbeard + hoodie + user, 2026-12-19): coherent stylized indie at game distance, prototype-grade in closeup. This plan reworks **form and PBR**, not proportions (1.78 m, 1:6.5 kept).
- White specks in renders are EEVEE specular glints, not atlas texels (kess.pdm max lum 0.775) — do not chase. Orange neck triangle is the intentional antenna fin (T6 reseat).
- Packet v2 accepted with recorded gaps (not blockers): paired closeups match on subject, not camera azimuth (Blender ¾ dark studio vs engine frontal daylight); thigh bevel-edge streaks verified albedo-clean (perturbation edge detail, accepted); fin sliver island spans atlas edge (texel-density note for future re-bake); static neutral stance — no contrapposto pose yet (animation/pose follow-up).

## Follow-ups

| Follow-up | Why | Lands in |
|-----------|-----|----------|
| Animation / rigging | Still static pose; biggest remaining "AAA" gap | Later plan |
| Dynamic shadows / HDR / bloom | Blob shadow is a cheat; visor emissive unbloomed | Later plan (lighting upgrade) |
| Height/parallax | No height source in PDM1 v2 | Later plan |
