# Kess — target proportions (Plan 02 T1)

Landmark reference for the T2 subsurf-cage blockout. The dummy in
`tools/blender/build_proportions_sheet.py` is built from the constants
below; `proportions_sheet.png` renders it black-on-white with a 0.1 m
grid, head-unit ticks and landmark labels. **This sheet is a measurement
contract, not a form target** — silhouette feel is judged at T2's
clay/silhouette gates.

## Reference

No single fetched image. Measurements derive from humanoid powered-armor
concept conventions (broad pauldrons, tapered waist, helmet volume around
the visor) and the stylized-heroic head-unit canon below. Logged as a
Deviation in the Plan 02 tracker (T1) — the plan asked for one recorded
source; conventions-only was chosen over inventing a citation.

## Numbers

- **Total height**: 1.78 m (feet at z=0, head top at z=1.78)
- **Head unit**: 1:6.5 — head = 0.274 m (1.78 / 6.5)
- Coordinate contract: Z-up, feet at origin, facing **−Y**, one mesh
  named `kess`, x=0 centred.

| Landmark | z (m) | Note |
|---|---|---|
| ankle | 0.12 | foot top |
| knee | 0.55 | ~2 head-units |
| hip | 0.95 | pelvis centreline |
| waist | 1.08 | narrowest |
| shoulder | 1.44 | shoulder line |
| neck | 1.46–1.51 | transition, not a slab |
| head | 1.51–1.78 | helmet volume |

| Width (x × y, m) | hip | waist | shoulder | head |
|---|---|---|---|---|
| | 0.40 × 0.30 | 0.34 × 0.34 | 0.72 × 0.42 | 0.26 × 0.28 |

- Legs at x = ±0.13. Arms hang at x = ±0.42 (sheet pose).
- Pauldrons: r = 0.13 at x = ±0.42, z = 1.44 — inner edge (0.29)
  overlaps the torso edge (0.36 at shoulder): **attached, never floating**.

## Silhouette rules (Gate 0)

1. Shoulders (0.72) > hips (0.40) > waist (0.34) — a bold V-taper.
2. Helmet is a volume (0.26 × 0.28) around the visor, not a cap on a slab.
3. Pauldrons connect to the torso; arms connect at the shoulder joint.
4. Neck is a transition between chest and helmet.

## Cage convention (for T2)

Subsurf rounds inward: build the cage ~**×1.12 oversize** on widths and
heights so the evaluated mesh lands on the numbers above. T2's
evaluated-mesh TRIS/HEIGHT_M gate checks the smoothed result, not the
cage. The sheet dummy itself is NOT oversized — it shows the target.
