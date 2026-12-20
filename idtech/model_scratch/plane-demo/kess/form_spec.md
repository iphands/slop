# Kess form spec (Plan 03)

Supersedes the Plan 02 proportions for **form** only. Proportions are
kept: 1.78 m, head 1:6.5, hip 0.40. The Plan 02 failure was form:
smooth single lofts, painted seams, box visor, floating backpack.

## Rules

1. **No smooth tubes.** Every limb is upper segment + joint break +
   lower segment. Joint rings dip in radius (≥1 cm) and are creased;
   elbows/knees must read as hinges in clay, not shading.
2. **Hands and feet are parts.** Palm + 4 fingers + thumb; heel block
   + toe block + ankle gap. No single-box hands or feet.
3. **Visor is an assembly.** Helmet shell + raised frame + inset lens
   (proud ≤ 2 mm). Never a lone box on the shell.
4. **Armor is geometry.** Plates are raised ≥1 cm off surfaces with
   beveled edges. Panel lines in texture only along real plate edges
   (sharp dihedrals) — no freehand seams.
5. **Everything intersects.** Backpack front face inside the torso
   back surface; pauldron inner edge inside the shoulder ring; fin
   embedded in the backpack. No part may float at any subsurf level.
6. **Subsurf level 1** for the export mesh. Detail is base geometry,
   not subdivision. Cap: 20,000 evaluated tris, `loop_total ≤ 4`.
7. **Pose**: contrapposto (left leg planted, right stepped forward),
   right forearm bent forward, head turned slightly. Pose is ring data.

## Landmarks (metres, Blender Z-up, feet z=0, facing -Y)

| Part | z range | Notes |
|---|---|---|
| Helmet | 1.51–1.78 | rx 0.12–0.13, 12 seg |
| Visor lens | 1.62 | 0.16 × 0.09, inset in frame |
| Neck | 1.45–1.52 | rx 0.085 |
| Shoulder / pauldron | 1.36–1.54 | inner edge x 0.13 |
| Upper arm | 1.48–1.10 | rx 0.084→0.075 |
| Elbow | 1.08 | rx dip 0.072, creased |
| Forearm | 1.04–0.82 | rx 0.07 |
| Hand | 0.68–0.82 | palm + fingers + thumb |
| Torso | 0.95–1.52 | rx 0.20–0.36, ry 0.15–0.21 |
| Backpack | 0.94–1.50 | y 0.18–0.38 (intersects torso) |
| Thigh | 0.95–0.55 | rx 0.115 |
| Knee | 0.52 | rx dip 0.10, creased |
| Shin | 0.48–0.14 | rx 0.105 |
| Foot | 0.00–0.12 | heel + toe blocks, ankle gap |
