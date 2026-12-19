#!/usr/bin/env python3
"""Refine Kess (Plan 01 T9): pushed shoulder wedge, beveled hull edges,
brighter visor, 3 emissive trim strips, simplified one-slab backpack,
right arm reaching forward across the body axis (toward the viewmodel
rifle). One mesh, Z-up, feet z=0, facing -Y. Overwrites kess.blend."""
import math
import bpy
import bmesh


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


HULL, DARK, VISOR, TRIM = 0, 1, 2, 3


def box(bm, c, dims, m, taper_top=None):
    x, y, z = c
    dx, dy, dz = (d / 2 for d in dims)
    sx, sy = taper_top if taper_top else (1.0, 1.0)
    verts = [
        (x - dx, y - dy, z - dz), (x + dx, y - dy, z - dz),
        (x + dx, y + dy, z - dz), (x - dx, y + dy, z - dz),
        (x - dx * sx, y - dy * sy, z + dz), (x + dx * sx, y - dy * sy, z + dz),
        (x + dx * sx, y + dy * sy, z + dz), (x - dx * sx, y + dy * sy, z + dz),
    ]
    v = [bm.verts.new(p) for p in verts]
    for f in [(0, 1, 2, 3), (4, 7, 6, 5), (0, 4, 5, 1), (1, 5, 6, 2),
              (2, 6, 7, 3), (3, 7, 4, 0)]:
        bm.faces.new([v[i] for i in f]).material_index = m


def cyl(bm, c, r, h, m, seg=16, r_top=None):
    rt = r if r_top is None else r_top
    bot = [bm.verts.new((c[0] + r * math.cos(2 * math.pi * i / seg),
                         c[1] + r * math.sin(2 * math.pi * i / seg), c[2] - h / 2))
           for i in range(seg)]
    top = [bm.verts.new((c[0] + rt * math.cos(2 * math.pi * i / seg),
                         c[1] + rt * math.sin(2 * math.pi * i / seg), c[2] + h / 2))
           for i in range(seg)]
    bm.faces.new(bot[::-1]).material_index = m
    bm.faces.new(top).material_index = m
    for i in range(seg):
        j = (i + 1) % seg
        bm.faces.new([bot[i], bot[j], top[j], top[i]]).material_index = m


def main():
    bpy.ops.object.select_all(action="SELECT")
    bpy.ops.object.delete()
    mesh = bpy.data.meshes.new("kess")
    bm = bmesh.new()
    # Weight-shift: left leg planted, right leg stepped well forward.
    box(bm, (-0.17, 0.0, 0.42), (0.22, 0.26, 0.84), HULL, taper_top=(0.8, 0.9))
    box(bm, (0.17, -0.26, 0.40), (0.22, 0.26, 0.80), HULL, taper_top=(0.8, 0.9))
    box(bm, (-0.17, 0.02, 0.06), (0.26, 0.44, 0.12), DARK)
    box(bm, (0.17, -0.28, 0.06), (0.26, 0.44, 0.12), DARK)
    # Narrow waist, broad shoulders (wedge pushed).
    box(bm, (0.0, 0.0, 0.92), (0.40, 0.32, 0.18), DARK)
    box(bm, (0.0, -0.01, 1.22), (0.70, 0.42, 0.62), HULL, taper_top=(1.30, 1.08))
    box(bm, (0.0, -0.26, 1.28), (0.32, 0.05, 0.36), DARK)   # chest plate
    # Emissive trim strips: chest centre + both torso sides (thicker).
    box(bm, (0.0, -0.29, 1.22), (0.05, 0.04, 0.50), TRIM)
    box(bm, (-0.38, -0.05, 1.22), (0.04, 0.07, 0.48), TRIM)
    box(bm, (0.38, -0.05, 1.22), (0.04, 0.07, 0.48), TRIM)
    # One clean backpack slab + antenna (asymmetry kept).
    box(bm, (0.0, 0.32, 1.22), (0.48, 0.18, 0.56), DARK)
    cyl(bm, (0.17, 0.36, 1.62), 0.015, 0.32, TRIM, seg=8)
    # Left arm hangs; right arm reaches forward across the body axis.
    cyl(bm, (-0.46, 0.0, 1.44), 0.13, 0.16, DARK)
    box(bm, (-0.48, 0.0, 1.10), (0.15, 0.18, 0.52), HULL)
    box(bm, (-0.48, 0.0, 0.74), (0.16, 0.19, 0.36), DARK)
    cyl(bm, (0.46, -0.02, 1.44), 0.13, 0.16, DARK)
    box(bm, (0.44, -0.22, 1.18), (0.15, 0.20, 0.50), HULL, taper_top=(0.9, 1.35))
    box(bm, (0.18, -0.42, 1.02), (0.34, 0.16, 0.16), DARK)  # forearm across axis
    # Helmet + larger, brighter mono visor.
    cyl(bm, (0.0, 0.0, 1.56), 0.20, 0.30, HULL, seg=16, r_top=0.17)
    box(bm, (0.0, -0.185, 1.56), (0.32, 0.04, 0.11), VISOR)
    box(bm, (0.0, 0.0, 1.74), (0.10, 0.10, 0.04), DARK)
    # Bevel every silhouette edge.
    bmesh.ops.bevel(bm, geom=list(bm.edges), offset=0.015, segments=2, profile=0.5)
    bm.normal_update()
    bm.to_mesh(mesh)
    bm.free()
    mesh.materials.append(mat("kess_hull", (0.35, 0.48, 0.40), 0.3, 0.6))
    mesh.materials.append(mat("kess_dark", (0.13, 0.16, 0.15), 0.4, 0.5))
    mesh.materials.append(mat("kess_visor", (0.45, 0.98, 1.0), 0.2, 0.2, emission=3.0))
    mesh.materials.append(mat("kess_trim", (1.0, 0.62, 0.15), 0.2, 0.4, emission=1.8))

    obj = bpy.data.objects.new("kess", mesh)
    bpy.context.scene.collection.objects.link(obj)
    bpy.context.view_layer.objects.active = obj
    obj.select_set(True)
    bpy.ops.object.mode_set(mode="EDIT")
    bpy.ops.mesh.select_all(action="SELECT")
    bpy.ops.uv.smart_project(angle_limit=66, island_margin=0.02)
    bpy.ops.object.mode_set(mode="OBJECT")
    img = bpy.data.images.new("kess_atlas", 1024, 1024)
    img.pixels[:] = [0.35, 0.48, 0.40, 1.0] * (1024 * 1024)
    img.update()
    hull = mesh.materials[0]
    tex = hull.node_tree.nodes.new("ShaderNodeTexImage")
    tex.image = img
    # Link to Roughness (not Base Color): the image stays a used datablock
    # for the exporter, but renders use the hull's direct Base Color.
    hull.node_tree.links.new(tex.outputs["Color"],
                             hull.node_tree.nodes["Principled BSDF"].inputs["Roughness"])
    img.pack()  # generated-image pixels are not persisted on save without packing
    bpy.ops.wm.save_mainfile(filepath="model_scratch/plane-demo/kess/kess.blend")
    print(f"KESS_REFINED tris={sum(len(p.vertices) - 2 for p in mesh.polygons)}")


main()
