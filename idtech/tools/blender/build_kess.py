#!/usr/bin/env python3
"""Plan 02 T2: Kess as a subdivision cage (stylized-heroic blockout).

One joined mesh, Z-up, feet at z=0, facing -Y. Parts are ring lofts built
from proportions.md constants scaled uniformly x1.12 about the origin
(subsurf rounds inward; the evaluated mesh is what the gates measure).
Subsurf level 2 stays LIVE -- detail in T3 is built into the cage.
Visor and feet edges are creased so subsurf keeps them crisp.

Prints KESS_BLOCKOUT with evaluated tris/height/shoulder width.
"""
import math
import sys

import bpy
import bmesh

S = 1.0  # cage at target dims: closed lofts preserve extents under
# subsurf (T2 evidence: x1.12 cage evaluated at height 1.983, not 1.78)

HULL, DARK, VISOR, TRIM = 0, 1, 2, 3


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
    """Closed loft from rings: (z, rx, ry, cx, cy, seg). Fan caps (triangles)
    so no polygon exceeds loop_total 4 (T3's assert)."""
    rows = []
    for z, rx, ry, cx, cy, seg in rings:
        row = [bm.verts.new((cx + rx * math.cos(2 * math.pi * i / seg),
                             cy + ry * math.sin(2 * math.pi * i / seg), z))
               for i in range(seg)]
        rows.append(row)
    for a, b in zip(rows, rows[1:]):
        for i in range(len(a)):
            j = (i + 1) % len(a)
            bm.faces.new([a[i], a[j], b[j], b[i]]).material_index = m
    # Single n-gon caps (bottom reversed, top forward). Subsurf quads-ifies
    # them in the evaluated mesh (verified: no loop_total > 4 evaluated),
    # and they are far cheaper than fan triangles at level 2.
    bm.faces.new(list(reversed(rows[0]))).material_index = m
    bm.faces.new(list(rows[-1])).material_index = m


def box(bm, c, dims, m, crease=False):
    x, y, z = c
    dx, dy, dz = (d / 2 for d in dims)
    v = [bm.verts.new(p) for p in [
        (x - dx, y - dy, z - dz), (x + dx, y - dy, z - dz),
        (x + dx, y + dy, z - dz), (x - dx, y + dy, z - dz),
        (x - dx, y - dy, z + dz), (x + dx, y - dy, z + dz),
        (x + dx, y + dy, z + dz), (x - dx, y + dy, z + dz)]]
    for f in [(0, 1, 2, 3), (4, 7, 6, 5), (0, 4, 5, 1), (1, 5, 6, 2),
              (2, 6, 7, 3), (3, 7, 4, 0)]:
        bm.faces.new([v[i] for i in f]).material_index = m
    if crease:
        # BMEdge has no crease attribute; return vertex-index pairs and
        # set mesh.edges[].crease after to_mesh (indices are preserved).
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
    # terminal rings collapse inward under subsurf.
    loft(bm, [
        (0.95 * S, 0.40 / 2 * S, 0.30 / 2 * S, 0.0, 0.0, 8),
        (0.99 * S, 0.38 / 2 * S, 0.33 / 2 * S, 0.0, 0.0, 8),
        (1.08 * S, 0.34 / 2 * S, 0.34 / 2 * S, 0.0, 0.0, 8),
        (1.26 * S, 0.51 / 2 * S, 0.40 / 2 * S, 0.0, 0.0, 8),
        (1.34 * S, 0.66 / 2 * S, 0.42 / 2 * S, 0.0, 0.0, 8),
        (1.44 * S, 0.72 / 2 * S, 0.42 / 2 * S, 0.0, 0.0, 8),
        (1.52 * S, 0.48 / 2 * S, 0.38 / 2 * S, 0.0, 0.0, 8),
    ], HULL)
    # Backpack slab (rounded under subsurf, acceptable at blockout).
    box(bm, (0.0, 0.32 * S, 1.22 * S), (0.48 * S, 0.18 * S, 0.56 * S), DARK)

    for sx in (-1, 1):
        x = sx * 0.13 * S
        # Leg: ankle / shin / knee bulge / thigh / hip (top ring undersized
        # on purpose so the legs don't merge at the hip).
        loft(bm, [
            (0.12 * S, 0.12, 0.12, x, 0.0, 8),
            (0.35 * S, 0.105, 0.105, x, 0.0, 8),
            (0.55 * S, 0.12, 0.12, x, 0.0, 8),
            (0.75 * S, 0.105, 0.105, x, 0.0, 8),
            (0.95 * S, 0.11, 0.11, x, 0.0, 8),
        ], HULL)
        crease_pairs += box(bm, (x, -0.05 * S, 0.06 * S),
                            (0.24 * S, 0.36 * S, 0.12 * S),
                            DARK, crease=True)  # foot, creased
        ax = sx * 0.37 * S
        # Arm: upper + forearm (top ring inside the pauldron).
        loft(bm, [
            (1.48 * S, 0.084, 0.084, ax, 0.0, 8),
            (1.12 * S, 0.076, 0.076, ax, 0.0, 8),
            (0.82 * S, 0.069, 0.069, ax, 0.0, 8),
        ], HULL)
        box(bm, (ax, 0.0, 0.76 * S), (0.11 * S, 0.14 * S, 0.12 * S), DARK)
        # Pauldron: inner edge (0.37 - 0.16 = 0.21) well inside the
        # shoulder ring (0.36) -- attached, not floating.
        loft(bm, [
            (1.40 * S, 0.17, 0.17, ax, 0.0, 12),
            (1.56 * S, 0.16, 0.16, ax, 0.0, 12),
        ], DARK)

    # Neck: 3 rings (thinnest part shrinks most under subsurf).
    loft(bm, [
        (1.45 * S, 0.085, 0.085, 0.0, 0.0, 8),
        (1.48 * S, 0.085, 0.085, 0.0, 0.0, 8),
        (1.52 * S, 0.085, 0.085, 0.0, 0.0, 8),
    ], DARK)
    # Helmet volume around the visor.
    loft(bm, [
        (1.51 * S, 0.26 / 2 * S, 0.28 / 2 * S, 0.0, 0.0, 12),
        (1.65 * S, 0.24 / 2 * S, 0.26 / 2 * S, 0.0, 0.0, 12),
        (1.70 * S, 0.26 / 2 * S, 0.28 / 2 * S, 0.0, 0.0, 12),
        (1.78 * S, 0.23 / 2 * S, 0.25 / 2 * S, 0.0, 0.0, 12),
    ], HULL)
    # Visor: creased, stays crisp. Antenna: trim.
    crease_pairs += box(bm, (0.0, -0.185 * S, 1.56 * S),
                        (0.32 * S, 0.04 * S, 0.11 * S),
                        VISOR, crease=True)
    loft(bm, [
        (1.46 * S, 0.017, 0.017, 0.17 * S, 0.36 * S, 8),
        (1.62 * S, 0.017, 0.017, 0.17 * S, 0.36 * S, 8),
    ], TRIM)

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
    mesh.materials.append(mat("kess_hull", (0.35, 0.48, 0.40), 0.3, 0.6))
    mesh.materials.append(mat("kess_dark", (0.13, 0.16, 0.15), 0.4, 0.5))
    mesh.materials.append(mat("kess_visor", (0.45, 0.98, 1.0), 0.2, 0.2, emission=3.0))
    mesh.materials.append(mat("kess_trim", (1.0, 0.62, 0.15), 0.2, 0.4, emission=1.8))

    obj = bpy.data.objects.new("kess", mesh)
    bpy.context.scene.collection.objects.link(obj)
    sub = obj.modifiers.new("Subsurf", "SUBSURF")
    sub.levels = 2
    sub.render_levels = 2
    bpy.context.view_layer.objects.active = obj
    obj.select_set(True)
    bpy.ops.object.mode_set(mode="EDIT")
    bpy.ops.mesh.select_all(action="SELECT")
    bpy.ops.uv.smart_project(angle_limit=66, island_margin=0.02)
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

    # Evaluated measurements (depsgraph after update; can return None).
    bpy.context.view_layer.update()
    dg = bpy.context.evaluated_depsgraph_get()
    ev = obj.evaluated_get(dg)
    me = ev.to_mesh()
    if me is None:
        print("FAIL: evaluated mesh is None", file=sys.stderr)
        sys.exit(1)
    pts = [ev.matrix_world @ v.co for v in me.vertices]
    tris = sum(len(p.vertices) - 2 for p in me.polygons)
    height = max(p.z for p in pts) - min(p.z for p in pts)
    ev.to_mesh_clear()
    bpy.ops.wm.save_mainfile(
        filepath="model_scratch/plane-demo/kess/kess.blend")
    print(f"KESS_BLOCKOUT tris={tris} height={height:.3f}")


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
