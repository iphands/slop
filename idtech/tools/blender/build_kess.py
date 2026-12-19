#!/usr/bin/env python3
"""Plan 02 T2/T3: Kess as a subdivision cage (stylized-heroic blockout).

One joined mesh, Z-up, feet at z=0, facing -Y. Parts are ring lofts built
from proportions.md constants. Subsurf level 2 stays LIVE -- detail is
built into the cage. Pose is ring data (torso shear, stepped leg, bent
forearm, neck/head offset); the visor carries the head turn (a loft of
revolution cannot show yaw). Visor, feet and the antenna fin are creased
so subsurf keeps them crisp.

Prints KESS_SHAPED (after the evaluated loop_total <= 4 and tris <= 10000
asserts pass, before nothing is saved on failure).
"""
import math
import sys

import bpy
import bmesh

HULL, DARK, VISOR, TRIM = 0, 1, 2, 3
MAX_TRIS = 10000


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
    share seg. Single n-gon caps (bottom reversed, top forward); subsurf
    quads-ifies them in the evaluated mesh. Returns the ring rows so the
    caller can crease a ring (elbow articulation)."""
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


def main():
    bpy.ops.wm.read_factory_settings(use_empty=True)
    mesh = bpy.data.meshes.new("kess")
    bm = bmesh.new()
    crease_pairs = []

    # Torso loft: hip / waist / mid / shoulder / collar. Support rings
    # (0.99, 1.34, 1.52) keep the waist and shoulder rings interior --
    # terminal rings collapse inward under subsurf. Bottom-ring shear
    # cx -0.03 toward the planted (left) leg = contrapposto.
    loft(bm, [
        (0.95, 0.20, 0.15, -0.03, 0.0, 8),
        (0.99, 0.19, 0.165, -0.02, 0.0, 8),
        (1.08, 0.17, 0.17, -0.02, 0.0, 8),
        (1.26, 0.255, 0.20, 0.0, 0.0, 8),
        (1.34, 0.33, 0.21, 0.01, 0.0, 8),
        (1.44, 0.36, 0.21, 0.02, 0.0, 8),
        (1.52, 0.24, 0.19, 0.02, 0.0, 8),
    ], HULL)
    box(bm, (0.0, 0.32, 1.22), (0.48, 0.18, 0.56), DARK)  # backpack

    # Left leg planted; right leg stepped forward (cy -0.04).
    for sx, cy in ((-1, 0.0), (1, -0.04)):
        x = sx * 0.13
        loft(bm, [
            (0.12, 0.12, 0.12, x, cy, 8),
            (0.55, 0.12, 0.12, x, cy, 8),
            (0.75, 0.105, 0.105, x, cy, 8),
            (0.95, 0.11, 0.11, x, cy, 8),
        ], HULL)
        crease_pairs += box(bm, (x, cy - 0.05, 0.08), (0.29, 0.43, 0.16),
                            DARK, crease=True)  # foot, creased, top embeds
        box(bm, (x, cy - 0.115, 0.35), (0.12, 0.03, 0.22), DARK)  # shin

    # Arms: left hangs; right swings forward, bent over 3 forearm rings.
    rows = loft(bm, [
        (1.48, 0.084, 0.084, -0.37, 0.0, 8),
        (0.82, 0.069, 0.069, -0.38, -0.02, 8),
    ], HULL)
    box(bm, (-0.38, -0.02, 0.92), (0.13, 0.17, 0.14), DARK)  # hand, embedded
    rows = loft(bm, [
        (1.48, 0.084, 0.084, 0.37, 0.0, 8),
        (1.12, 0.076, 0.076, 0.39, -0.07, 8),
        (1.00, 0.072, 0.072, 0.39, -0.15, 8),
        (0.85, 0.069, 0.069, 0.38, -0.24, 8),
    ], HULL)
    crease_pairs += ring_creases(rows[1])  # elbow articulation
    box(bm, (0.38, -0.26, 0.92), (0.13, 0.17, 0.14), DARK)  # hand, embedded

    for sx in (-1, 1):
        # Pauldron: inner edge (0.33 - 0.17 = 0.16) well inside the
        # shoulder ring (0.36) -- attached, not floating.
        loft(bm, [
            (1.38, 0.17, 0.17, sx * 0.30, 0.0, 8),
            (1.54, 0.16, 0.16, sx * 0.30, 0.0, 8),
        ], DARK)

    # Neck: 3 rings, top follows the head offset.
    loft(bm, [
        (1.45, 0.085, 0.085, 0.02, 0.0, 8),
        (1.48, 0.085, 0.085, 0.02, -0.005, 8),
        (1.52, 0.085, 0.085, 0.02, -0.01, 8),
    ], DARK)
    # Helmet volume around the visor (upper rings nudged for the turn).
    loft(bm, [
        (1.51, 0.12, 0.125, 0.0, 0.0, 12),
        (1.65, 0.12, 0.13, 0.01, -0.01, 12),
        (1.78, 0.115, 0.125, 0.02, -0.02, 12),
    ], HULL)
    # Visor: eye height (1.62), flat forward, creased. Emission kept
    # low (0.8): at 3.0 EEVEE blows it to white and the cyan albedo
    # never reads (T4 image review).
    crease_pairs += box(bm, (0.0, -0.12, 1.62), (0.12, 0.04, 0.08),
                        VISOR, crease=True, rot=0.0)
    # Antenna fin: creased box embedded in the backpack (y 0.34-0.38,
    # well inside the backpack's 0.23-0.41 even after subsurf rounding;
    # top pokes 5 cm above the backpack). At y=0.40 it floated visibly
    # from the side (T6 packet review).
    crease_pairs += box(bm, (0.14, 0.36, 1.40), (0.05, 0.04, 0.30),
                        TRIM, crease=True)

    # Chest detail: two plates, one merged grill, two trim strips.
    # y positions sit ON the elliptical torso surface (surface y falls
    # off with |x|), proud by ~0.02 -- never floating.
    for sx in (-1, 1):
        box(bm, (sx * 0.14, -0.185, 1.30), (0.16, 0.03, 0.28), DARK)
        box(bm, (sx * 0.20, -0.135, 1.28), (0.03, 0.02, 0.30), TRIM)
    box(bm, (0.0, -0.185, 1.13), (0.22, 0.02, 0.08), DARK)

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
    sub.levels = 2
    sub.render_levels = 2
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
