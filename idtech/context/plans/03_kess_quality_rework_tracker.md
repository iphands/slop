# Plan 03 — Kess quality rework — Tracker

## Overview

- Status: 0% complete (0/5 tasks)
- Start date: —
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
| 1 | T1: Form spec and clay blockout | `tools/blender/build_kess.py`, `model_scratch/plane-demo/kess/form_spec.md` | pending | Clay turntable gate, reviewed by neckbeard + hoodie |
| 2 | T2: Detail geometry and closeups | `tools/blender/build_kess.py` | pending | Hands, visor assembly, beveled plates; ≤20,000 tris |
| 3 | T3: 2048 atlas, normal + roughness bake, repaint | `tools/blender/paint_kess_atlas.py` | pending | Normal-bake spike first |
| 4 | T4: PDM1 v2, tangent-free normals, emissive visor, blob shadow | `tools/blender/export_character.py`, `games/plane-demo/src/main.cpp`, `games/plane-demo/shaders/world.frag` | pending | Loader accepts v1+v2; caps 20k/2048 |
| 5 | T5: Review packet and full gate | `tools/blender/make_review_packet.py`, `model_scratch/plane-demo/kess/review/` | pending | Reviewer verdict recorded; full gate before commit |

**Status values**: `pending` | `in-progress` | `done` | `blocked` | `skipped` | `invalid` —
the last three always carry a reason in the row's Notes cell.

## Evidence

| Date | What ran (command / build / input) | Result | Runs | Spread / notes |
|------|------------------------------------|--------|------|----------------|

## Notes / Deviations

- Plan 02 verdict (neckbeard + hoodie + user, 2026-12-19): coherent stylized indie at game distance, prototype-grade in closeup. This plan reworks **form and PBR**, not proportions (1.78 m, 1:6.5 kept).
- White specks in renders are EEVEE specular glints, not atlas texels (kess.pdm max lum 0.775) — do not chase. Orange neck triangle is the intentional antenna fin (T6 reseat).

## Follow-ups

| Follow-up | Why | Lands in |
|-----------|-----|----------|
| Animation / rigging | Still static pose; biggest remaining "AAA" gap | Later plan |
| Dynamic shadows / HDR / bloom | Blob shadow is a cheat; visor emissive unbloomed | Later plan (lighting upgrade) |
| Height/parallax | No height source in PDM1 v2 | Later plan |
