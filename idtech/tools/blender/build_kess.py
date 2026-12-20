#!/usr/bin/env python3
"""Plan 03 T1: Kess clay blockout (segmented form, see form_spec.md).

One joined mesh, Z-up, feet at z=0, facing -Y. Ring lofts + boxes,
Subsurf level 1 stays LIVE. Pose is ring data (contrapposto, stepped
right leg, bent right forearm, head offset). Materials are clay
placeholders (T3 paints); indices HULL=0, DARK=1, VISOR=2, TRIM=3
are the texture contract.

Prints KESS_SHAPED only after the evaluated loop_total <= 4 and
tris <= 20000 asserts pass.
"""
import math
import sys

import bpy
import bmesh

HULL, DARK, VISOR, TRIM = 0, 1, 2, 3
MAX_TRIS = 20000


def mat(name, color, metallic=0.0, rough=0.8, emission=0.0):
    m = bpy.data.materials.new(name)
    m.use_nodes = True
    b = m.node_tree.nodes["Principled BSDF"]
    b.inputs["Base Color"].default_value = (*color, 1.0)
    b.inputs["Metallic"].default_value = metallic
    b.inputs["Roughness"].default_value = rough
    if emission:
        b.inputs["Emission Color"].default_value = (*color, 1.0)
        b.inputs["Emission Strength"].default_value = emission
    return m


def loft(bm, rings, m):
    """Closed loft from rings: (z, rx, ry, cx, cy, seg). All rings must
    share seg. Single n-gon caps (bottom reversed, top forward).
    Returns the ring rows so the caller can crease a ring."""
    segs = {r[5] for r in rings}
    if len(segs) != 1:
        raise ValueError(f"loft rings must share seg, got {sorted(segs)}")
    rows = []
    for z, rx, ry, cx, cy, seg in rings:
        rows.append([bm.verts.new((cx + rx * math.cos(2 * math.pi * i / seg),
                                   cy + ry * math.sin(2 * math.pi * i / seg), z))
                     for i in range(seg)])
    for a, b in zip(rows, rows[1:]):
        for i in range(len(a)):
            j = (i + 1) % len(a)
            bm.faces.new([a[i], a[j], b[j], b[i]]).material_index = m
    bm.faces.new(list(reversed(rows[0]))).material_index = m
    bm.faces.new(list(rows[-1])).material_index = m
    return rows


def ring_creases(row):
    """Vertex-index pairs around a ring, for mesh.edges crease setting."""
    return [(row[i].index, row[(i + 1) % len(row)].index)
            for i in range(len(row))]


def box(bm, c, dims, m, crease=False, rot=0.0):
    """Axis-aligned box, optionally rotated about Z through its centre.
    Returns crease vertex-index pairs when crease=True."""
    x, y, z = c
    dx, dy, dz = (d / 2 for d in dims)
    co, si = math.cos(rot), math.sin(rot)
    v = []
    for px, py, pz in [(-dx, -dy, -dz), (dx, -dy, -dz), (dx, dy, -dz),
                       (-dx, dy, -dz), (-dx, -dy, dz), (dx, -dy, dz),
                       (dx, dy, dz), (-dx, dy, dz)]:
        v.append(bm.verts.new((x + px * co - py * si, y + px * si + py * co,
                               z + pz)))
    for f in [(0, 1, 2, 3), (4, 7, 6, 5), (0, 4, 5, 1), (1, 5, 6, 2),
              (2, 6, 7, 3), (3, 7, 4, 0)]:
        bm.faces.new([v[i] for i in f]).material_index = m
    if crease:
        return [(v[a].index, v[b].index) for a, b in
                [(0, 1), (1, 2), (2, 3), (3, 0), (4, 5), (5, 6), (6, 7),
                 (7, 4), (0, 4), (1, 5), (2, 6), (3, 7)]]
    return []


def hand(bm, x, y, z, flip):
    """Fused hand: palm block whose top embeds in the forearm and whose
    fingers embed in its bottom (no tangent faces), thumb on the
    inner side. flip mirrors the thumb side (right hand)."""
    cp = []
    cp += box(bm, (x, y, z), (0.12, 0.13, 0.14), DARK, crease=True)  # palm
    for i in range(4):
        cp += box(bm, (x - 0.045 + 0.03 * i, y, z - 0.09),
                  (0.028, 0.04, 0.11), DARK, crease=True)  # fingers
    tx = x + (0.065 if flip else -0.065)
    cp += box(bm, (tx, y - 0.02, z - 0.05), (0.035, 0.045, 0.09),
              DARK, crease=True)  # thumb
    return cp


def main():
    bpy.ops.wm.read_factory_settings(use_empty=True)
    mesh = bpy.data.meshes.new("kess")
    bm = bmesh.new()
    crease_pairs = []

    # Torso loft: hip / waist / mid / shoulder / collar. Support rings
    # keep waist and shoulder rings interior under subsurf. Bottom-ring
    # shear cx -0.03 toward the planted (left) leg = contrapposto.
    loft(bm, [
        (0.95, 0.22, 0.15, -0.03, 0.0, 8),
        (0.99, 0.21, 0.165, -0.02, 0.0, 8),
        (1.08, 0.17, 0.17, -0.02, 0.0, 8),
        (1.26, 0.255, 0.20, 0.0, 0.0, 8),
        (1.34, 0.33, 0.21, 0.01, 0.0, 8),
        (1.44, 0.36, 0.21, 0.02, 0.0, 8),
        (1.52, 0.24, 0.19, 0.02, 0.0, 8),
    ], HULL)
    # Backpack: front face y=0.18 is INSIDE the torso back surface
    # (ry ~0.21 at z 1.22) -- intersecting, never floating.
    box(bm, (0.0, 0.28, 1.22), (0.46, 0.20, 0.56), DARK)  # backpack
    # Antenna fin: tall panel (real area, silhouette), embedded in the
    # backpack (y 0.31-0.35), top pokes 13 cm above it.
    crease_pairs += box(bm, (0.10, 0.33, 1.42), (0.10, 0.04, 0.42),
                        TRIM, crease=True)
    # Backpack vents: shallow slots on the back panel (proud 1 cm),
    # mid-back so they read as vents, not horns.
    for vx in (-0.12, 0.12):
        box(bm, (vx, 0.375, 1.15), (0.08, 0.03, 0.18), TRIM)
    # Chest armor plate: base + inset front panel -- the base border is
    # the rim (stepped, no intersecting slabs).
    box(bm, (0.0, -0.20, 1.32), (0.35, 0.03, 0.26), HULL)
    box(bm, (0.0, -0.215, 1.32), (0.29, 0.015, 0.20), HULL)
    box(bm, (0.0, -0.185, 1.13), (0.22, 0.02, 0.08), DARK)  # belt plate
    # Clavicle mass bridging torso top to the pauldrons (flattened).
    box(bm, (0.0, 0.0, 1.49), (0.52, 0.13, 0.06), HULL)

    # Legs: thigh + knee dip + shin + ankle, heel/toe foot blocks.
    # Left planted; right stepped forward (cy steps -0.06, shin -0.10).
    for sx, hip_cy, shin_cy in ((-1, 0.0, 0.0), (1, -0.06, -0.10)):
        x = sx * 0.14
        rows = loft(bm, [
            (0.95, 0.12, 0.12, x, hip_cy, 8),
            (0.55, 0.12, 0.12, x, hip_cy, 8),
            (0.52, 0.095, 0.095, x, hip_cy, 8),   # knee dip
            (0.46, 0.11, 0.11, x, shin_cy, 8),    # calf bulge below knee
            (0.14, 0.100, 0.100, x, shin_cy, 8),
            (0.12, 0.085, 0.085, x, shin_cy, 8),  # ankle
        ], HULL)
        crease_pairs += ring_creases(rows[2])  # knee articulation
        box(bm, (x, hip_cy - 0.10, 0.52), (0.14, 0.03, 0.12), DARK)  # knee
        crease_pairs += box(bm, (x, shin_cy - 0.02, 0.07),
                            (0.15, 0.22, 0.14), DARK, crease=True)  # heel
        crease_pairs += box(bm, (x, shin_cy - 0.15, 0.04),
                            (0.15, 0.28, 0.08), DARK, crease=True)  # toe
        box(bm, (x, shin_cy - 0.115, 0.35), (0.13, 0.03, 0.22), DARK)  # shin

    # Arms: upper arm + elbow dip + forearm + hand. Left hangs; right
    # swings forward with the forearm bent (cy steps forward).
    rows = loft(bm, [
        (1.48, 0.084, 0.084, -0.37, 0.0, 8),
        (1.10, 0.075, 0.075, -0.43, -0.01, 8),
        (1.08, 0.062, 0.062, -0.43, -0.01, 8),   # elbow dip (>=1 cm)
        (1.04, 0.070, 0.070, -0.42, -0.02, 8),
        (0.82, 0.068, 0.068, -0.41, -0.02, 8),
    ], HULL)
    crease_pairs += ring_creases(rows[2])  # elbow articulation
    box(bm, (-0.43, -0.072, 1.08), (0.11, 0.03, 0.10), DARK)  # elbow pad
    box(bm, (-0.415, -0.09, 0.95), (0.12, 0.03, 0.18), DARK)  # forearm
    crease_pairs += hand(bm, -0.41, -0.02, 0.78, flip=False)
    rows = loft(bm, [
        (1.48, 0.084, 0.084, 0.37, 0.0, 8),
        (1.10, 0.076, 0.076, 0.43, -0.06, 8),
        (1.08, 0.062, 0.062, 0.43, -0.08, 8),   # elbow dip (>=1 cm)
        (1.04, 0.070, 0.070, 0.42, -0.12, 8),
        (0.82, 0.068, 0.068, 0.40, -0.30, 8),
    ], HULL)
    crease_pairs += ring_creases(rows[2])  # elbow articulation
    box(bm, (0.43, -0.142, 1.08), (0.11, 0.03, 0.10), DARK)  # elbow pad
    box(bm, (0.412, -0.26, 0.95), (0.12, 0.03, 0.18), DARK)  # forearm
    crease_pairs += hand(bm, 0.40, -0.30, 0.78, flip=True)

    for sx in (-1, 1):
        # Pauldron: inner edge (0.30 - 0.17 = 0.13) inside the shoulder
        # ring (0.37 - 0.084 = 0.286) -- attached, not floating.
        loft(bm, [
            (1.36, 0.17, 0.17, sx * 0.30, 0.0, 8),
            (1.52, 0.16, 0.16, sx * 0.30, 0.0, 8),
        ], DARK)

    # Neck: wider column + collar ring so the helmet sits on it (no
    # thin-column float from the side).
    loft(bm, [
        (1.45, 0.10, 0.10, 0.02, 0.0, 8),
        (1.48, 0.10, 0.10, 0.02, -0.005, 8),
        (1.50, 0.11, 0.11, 0.02, -0.01, 8),  # collar
    ], DARK)
    loft(bm, [
        (1.50, 0.12, 0.125, 0.0, 0.0, 12),
        (1.65, 0.12, 0.13, 0.01, -0.01, 12),
        (1.78, 0.115, 0.125, 0.02, -0.02, 12),
    ], HULL)
    # Visor assembly: frame (raised border) + inset lens, eye height.
    crease_pairs += box(bm, (0.0, -0.125, 1.62), (0.19, 0.02, 0.11),
                        DARK, crease=True)  # frame
    crease_pairs += box(bm, (0.0, -0.135, 1.62), (0.16, 0.02, 0.09),
                        VISOR, crease=True)  # lens

    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    bm.normal_update()
    bm.to_mesh(mesh)
    bm.free()
    for e in mesh.edges:
        if (e.vertices[0], e.vertices[1]) in crease_pairs or \
            (e.vertices[1], e.vertices[0]) in crease_pairs:
            e.crease = 1.0
    for p in mesh.polygons:
        p.use_smooth = True
    mesh.materials.append(mat("kess_hull", (0.35, 0.48, 0.40), 0.3, 0.7))
    mesh.materials.append(mat("kess_dark", (0.13, 0.16, 0.15), 0.4, 0.65))
    mesh.materials.append(mat("kess_visor", (0.45, 0.98, 1.0), 0.2, 0.2, emission=0.8))
    mesh.materials.append(mat("kess_trim", (1.0, 0.62, 0.15), 0.2, 0.4, emission=0.6))

    obj = bpy.data.objects.new("kess", mesh)
    bpy.context.scene.collection.objects.link(obj)
    sub = obj.modifiers.new("Subsurf", "SUBSURF")
    sub.levels = 1
    sub.render_levels = 1
    bpy.context.view_layer.objects.active = obj
    obj.select_set(True)
    bpy.ops.object.mode_set(mode="EDIT")
    bpy.ops.mesh.select_all(action="SELECT")
    # angle_limit is in radians (66 -> clamped to pi = no splitting).
    bpy.ops.uv.smart_project(angle_limit=math.radians(66),
                             island_margin=0.02)
    bpy.ops.object.mode_set(mode="OBJECT")
    # Atlas placeholder: kept alive via Roughness link + pack (pitfalls.md).
    img = bpy.data.images.new("kess_atlas", 1024, 1024)
    img.pixels[:] = [0.35, 0.48, 0.40, 1.0] * (1024 * 1024)
    img.update()
    hull = mesh.materials[0]
    tex = hull.node_tree.nodes.new("ShaderNodeTexImage")
    tex.image = img
    hull.node_tree.links.new(tex.outputs["Color"],
                             hull.node_tree.nodes["Principled BSDF"].inputs["Roughness"])
    img.pack()

    # Evaluated gates BEFORE saving: a failing run must not clobber the
    # tracked kess.blend, and KESS_SHAPED must not pass on bad geometry.
    bpy.context.view_layer.update()
    dg = bpy.context.evaluated_depsgraph_get()
    ev = obj.evaluated_get(dg)
    me = ev.to_mesh()
    if me is None:
        print("FAIL: evaluated mesh is None", file=sys.stderr)
        sys.exit(1)
    tris = sum(len(p.vertices) - 2 for p in me.polygons)
    height = max((ev.matrix_world @ v.co).z for v in me.vertices) - \
        min((ev.matrix_world @ v.co).z for v in me.vertices)
    bad = sum(1 for p in me.polygons if p.loop_total > 4)
    ev.to_mesh_clear()
    if bad:
        print(f"FAIL: {bad} evaluated polys with loop_total > 4",
              file=sys.stderr)
        sys.exit(1)
    if tris > MAX_TRIS:
        print(f"FAIL: evaluated tris {tris} > {MAX_TRIS}", file=sys.stderr)
        sys.exit(1)
    bpy.ops.wm.save_mainfile(
        filepath="model_scratch/plane-demo/kess/kess.blend")
    print(f"KESS_SHAPED tris={tris} height={height:.3f}")


if __name__ == "__main__":
    try:
        main()
    except SystemExit:
        raise
    except Exception as exc:
        import traceback
        traceback.print_exc()
        print(f"FAIL: {type(exc).__name__}: {exc}", file=sys.stderr)
        sys.exit(1)
