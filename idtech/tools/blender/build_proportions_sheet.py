#!/usr/bin/env python3
"""Plan 02 T1: render the Kess target proportions as black-on-white
front/side silhouettes at grid scale.

The dummy is built SOLELY from the constants in proportions.md (one block
below, kept in exact agreement with the doc). It is a landmark/measurement
reference, not a form target -- silhouette feel is T2's clay gate.

Renders two 512x512 ortho PNGs into a temp dir, then subprocesses
`composite_proportions_sheet.py` (plain python3 + PIL, since PIL is not
importable inside blender --background) to draw the 0.1 m grid, head-unit
ticks and landmark labels. Output:
model_scratch/plane-demo/kess/proportions_sheet.png

Coordinate contract (same as T2): Z-up, feet at z=0, facing -Y, x=0 centred.
Grid frame: ortho_scale 2.2, target z=0.9 -> frame z in [-0.2, 2.0],
so the 0.1 m grid is phase-aligned with the frame.
"""
import math
import os
import shutil
import subprocess
import sys
import tempfile

import bpy
from mathutils import Vector

# --- Proportions (proportions.md). Single source of truth for the dummy. ---
TOTAL_H = 1.78
HEAD_UNIT = TOTAL_H / 6.5          # 0.274 m
LANDMARKS = {  # name -> z (m)
    "ankle": 0.12, "knee": 0.55, "hip": 0.95,
    "waist": 1.08, "shoulder": 1.44, "head_top": TOTAL_H,
}
WIDTHS = {  # name -> (x width, y depth) at the landmark
    "hip": (0.40, 0.30), "waist": (0.34, 0.34), "shoulder": (0.72, 0.42),
    "head": (0.26, 0.28),
}
LEG_X = 0.13
NECK_Z = (1.46, 1.51)
HEAD_Z = (1.51, TOTAL_H)
PAULDRON_X = 0.42
PAULDRON_R = 0.13

ORTO_SCALE = 2.2
TARGET_Z = 0.9
RES = 512


def fail(msg):
    print(f"FAIL: {msg}", file=sys.stderr)
    sys.exit(1)


def black_material():
    m = bpy.data.materials.new("prop_black")
    m.use_nodes = True
    nt = m.node_tree
    nt.nodes.clear()
    out = nt.nodes.new("ShaderNodeOutputMaterial")
    emis = nt.nodes.new("ShaderNodeEmission")
    emis.inputs["Color"].default_value = (0.0, 0.0, 0.0, 1.0)
    emis.inputs["Strength"].default_value = 1.0
    nt.links.new(emis.outputs["Emission"], out.inputs["Surface"])
    return m


def set_world(scene, rgb=(1.0, 1.0, 1.0), strength=1.0):
    world = bpy.data.worlds.new("PS_World") if not scene.world else scene.world
    scene.world = world
    world.use_nodes = True
    bg = world.node_tree.nodes.get("Background")
    if bg is None:
        bg = world.node_tree.nodes.new("ShaderNodeBackground")
        world.node_tree.links.new(
            bg.outputs["Background"],
            world.node_tree.nodes["World Output"].inputs["Surface"])
    bg.inputs[0].default_value = (*rgb, 1.0)
    bg.inputs[1].default_value = strength


def select_engine(scene):
    # Same EEVEE->Workbench fallback as render_views.py:54-63.
    prop = scene.render.bl_rna.properties["engine"]
    for item in prop.enum_items:
        if "EEVEE" in item.identifier:
            scene.render.engine = item.identifier
            return item.identifier
    print("WARNING: no EEVEE engine found, falling back to Workbench",
          file=sys.stderr)
    scene.render.engine = "BLENDER_WORKBENCH"
    return scene.render.engine


def box(mat, center, dims):
    bpy.ops.mesh.primitive_cube_add(size=1.0, location=center)
    o = bpy.context.active_object
    o.scale = (dims[0], dims[1], dims[2])
    o.data.materials.append(mat)
    return o


def cyl(mat, center, radius, depth, verts=16):
    bpy.ops.mesh.primitive_cylinder_add(
        vertices=verts, radius=radius, depth=depth, location=center)
    o = bpy.context.active_object
    o.data.materials.append(mat)
    return o


def taper_box(mat, z_bottom, z_top, w_bottom, d_bottom, w_top, d_top):
    """Box tapering between two z levels (x/y widths at bottom/top)."""
    # Manual 8-vertex mesh; vertices carry absolute z, so the object
    # itself must sit at the origin (no operator-cube location/scale).
    import bmesh
    mesh = bpy.data.meshes.new("taper")
    bm = bmesh.new()
    wb, db = w_bottom / 2, d_bottom / 2
    wt, dt = w_top / 2, d_top / 2
    verts = [bm.verts.new((x, y, z)) for x, y, z in [
        (-wb, -db, z_bottom), (wb, -db, z_bottom), (wb, db, z_bottom),
        (-wb, db, z_bottom), (-wt, -dt, z_top), (wt, -dt, z_top),
        (wt, dt, z_top), (-wt, dt, z_top)]]
    for f in [(0, 1, 2, 3), (4, 7, 6, 5), (0, 4, 5, 1), (1, 5, 6, 2),
              (2, 6, 7, 3), (3, 7, 4, 0)]:
        bm.faces.new([verts[i] for i in f])
    bm.to_mesh(mesh)
    bm.free()
    mesh.materials.append(mat)
    o = bpy.data.objects.new("taper", mesh)
    bpy.context.scene.collection.objects.link(o)
    return o


def build_dummy(mat):
    for sx in (-1, 1):
        x = sx * LEG_X
        # Foot (toe toward -Y), shin, thigh.
        box(mat, (x, -0.05, 0.06), (0.24, 0.36, 0.12))
        cyl(mat, (x, 0.0, (0.12 + LANDMARKS["knee"]) / 2),
            0.10, LANDMARKS["knee"] - 0.12)
        cyl(mat, (x, 0.0, (LANDMARKS["knee"] + LANDMARKS["hip"]) / 2),
            0.11, LANDMARKS["hip"] - LANDMARKS["knee"])
        # Upper arm + forearm, hanging straight (sheet pose, not a stance).
        cyl(mat, (sx * 0.42, 0.0, (1.44 + 1.12) / 2), 0.07, 0.32)
        cyl(mat, (sx * 0.42, 0.0, (1.12 + 0.82) / 2), 0.065, 0.30)
        box(mat, (sx * 0.42, 0.0, 0.76), (0.11, 0.14, 0.12))
        # Pauldron, overlapping the torso edge (attached, not floating).
        cyl(mat, (sx * PAULDRON_X, 0.0, 1.44), PAULDRON_R, 0.12, verts=24)
    # Pelvis, waist taper, chest taper.
    box(mat, (0.0, 0.0, (LANDMARKS["hip"] + 0.07 + LANDMARKS["waist"] - 0.06) / 2),
        (WIDTHS["hip"][0], WIDTHS["hip"][1], 0.14))
    taper_box(mat, LANDMARKS["waist"] - 0.06, LANDMARKS["waist"] + 0.06,
              WIDTHS["hip"][0], WIDTHS["hip"][1],
              WIDTHS["waist"][0], WIDTHS["waist"][1])
    taper_box(mat, LANDMARKS["waist"] + 0.06, LANDMARKS["shoulder"],
              WIDTHS["waist"][0], WIDTHS["waist"][1],
              WIDTHS["shoulder"][0], WIDTHS["shoulder"][1])
    # Neck + helmet volume.
    cyl(mat, (0.0, 0.0, sum(NECK_Z) / 2), 0.07, NECK_Z[1] - NECK_Z[0])
    box(mat, (0.0, 0.0, sum(HEAD_Z) / 2),
        (WIDTHS["head"][0], WIDTHS["head"][1], HEAD_Z[1] - HEAD_Z[0]))


def add_camera(scene, name, location, rotation):
    data = bpy.data.cameras.new(name)
    data.type = "ORTHO"
    data.ortho_scale = ORTO_SCALE
    data.clip_end = 50.0
    cam = bpy.data.objects.new(name, data)
    cam.location = location
    cam.rotation_euler = rotation
    scene.collection.objects.link(cam)
    return cam


def main():
    bpy.ops.wm.read_factory_settings(use_empty=True)
    scene = bpy.context.scene
    select_engine(scene)
    scene.render.resolution_x = RES
    scene.render.resolution_y = RES
    scene.render.resolution_percentage = 100
    scene.render.film_transparent = False
    scene.render.image_settings.file_format = "PNG"
    scene.render.image_settings.color_mode = "RGB"
    # Default AgX crushes a white world to grey; Standard keeps it white.
    scene.view_settings.view_transform = "Standard"
    set_world(scene)
    build_dummy(black_material())

    tmp = tempfile.mkdtemp(prefix="props_sheet_")
    try:
        front = os.path.join(tmp, "front.png")
        side = os.path.join(tmp, "side.png")
        scene.camera = add_camera(scene, "PS_Front", (0.0, -3.0, TARGET_Z),
                                  (math.pi / 2, 0.0, 0.0))
        scene.render.filepath = front
        bpy.ops.render.render(write_still=True)
        scene.camera = add_camera(scene, "PS_Side", (3.0, 0.0, TARGET_Z),
                                  (math.pi / 2, 0.0, math.pi / 2))
        scene.render.filepath = side
        bpy.ops.render.render(write_still=True)
        for p in (front, side):
            if not os.path.isfile(p) or os.path.getsize(p) == 0:
                fail(f"render did not produce {p}")
        py = shutil.which("python3")
        if not py:
            fail("python3 not on PATH for the PIL composite pass")
        out = os.path.join("model_scratch", "plane-demo", "kess",
                           "proportions_sheet.png")
        os.makedirs(os.path.dirname(out), exist_ok=True)
        r = subprocess.run(
            [py, os.path.join("tools", "blender",
                              "composite_proportions_sheet.py"),
             front, side, out, str(TOTAL_H), str(HEAD_UNIT), str(ORTO_SCALE),
             str(TARGET_Z), str(RES)],
            check=False)
        if r.returncode != 0:
            fail(f"composite_proportions_sheet.py exited {r.returncode}")
        if not os.path.isfile(out) or os.path.getsize(out) == 0:
            fail(f"composite did not produce {out}")
        print(f"PROPORTIONS_SHEET {out} total_h={TOTAL_H} head_unit={HEAD_UNIT:.3f}")
    finally:
        shutil.rmtree(tmp, ignore_errors=True)


if __name__ == "__main__":
    try:
        main()
    except SystemExit:
        raise
    except Exception as exc:  # blender --background exits 0 on exceptions
        fail(f"{type(exc).__name__}: {exc}")
