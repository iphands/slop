#!/usr/bin/env python3
"""Shared review-render rig for plane-demo character prototypes (Plan 01, T1).

Run as:  blender --background <blend> --python tools/blender/render_views.py -- \
             --object <name> --out-dir <dir> [--resolution 512|full]

Produces render_front / render_threequarter / render_side / render_back /
render_inscene / render_beauty.png in --out-dir.

Rules (frozen in model_scratch/plane-demo/README.md):
- NEVER save the .blend: backdrop objects and RV_* lights/cameras are
  in-memory only. A saved backdrop mesh would corrupt the <=10000 tri-count
  verify (Plan 02 raised the cap; counted on the evaluated mesh).
- Studio views (front/threequarter/side/back/beauty) frame by bounding
  sphere at ~60% of frame height. Inscene uses a FIXED camera (no
  normalisation) so the 1.8 m reference keeps scale honest.
- Exactly one mesh object named <name>, Blender Z-up, origin at feet,
  facing -Y.
"""

import argparse
import math
import os
import sys

import bpy
from mathutils import Vector


def parse_args():
    # Everything after Blender's own `--` separator is ours.
    argv = sys.argv[sys.argv.index("--") + 1:] if "--" in sys.argv else []
    p = argparse.ArgumentParser()
    p.add_argument("--object", required=True)
    p.add_argument("--out-dir", required=True)
    p.add_argument("--resolution", choices=("512", "full"), default="512")
    p.add_argument("--gate", choices=("clay", "silhouette"), default=None,
                   help="Plan 02 gate modes: single-material override, "
                        "renders render_<gate>_<view>.png, then returns")
    p.add_argument("--turntable", type=int, default=0,
                   help="Gate mode only: N cameras around the subject, "
                        "render_turntable_%%02d.png")
    p.add_argument("--closeup", action="store_true",
                   help="Gate mode only: head + shoulder closeups at res")
    args = p.parse_args(argv)
    if (args.turntable or args.closeup) and not args.gate:
        p.error("--turntable/--closeup require --gate")
    return args


def world_bbox(obj):
    """Evaluated-mesh bbox + tri count. A live Subsurf modifier means
    obj.data is only the cage; gates must measure what renders."""
    bpy.context.view_layer.update()
    dg = bpy.context.evaluated_depsgraph_get()
    ev = obj.evaluated_get(dg)
    me = ev.to_mesh()
    if me is None:
        print("FAIL: evaluated mesh is None", file=sys.stderr)
        sys.exit(1)
    corners = [ev.matrix_world @ v.co for v in me.vertices]
    tris = sum(len(p.vertices) - 2 for p in me.polygons)
    ev.to_mesh_clear()
    mins = Vector((min(c.x for c in corners), min(c.y for c in corners),
                   min(c.z for c in corners)))
    maxs = Vector((max(c.x for c in corners), max(c.y for c in corners),
                   max(c.z for c in corners)))
    center = (mins + maxs) * 0.5
    radius = max((center - c).length for c in corners)
    return mins, maxs, center, radius, tris


def select_engine(scene):
    prop = scene.render.bl_rna.properties["engine"]
    for item in prop.enum_items:
        if "EEVEE" in item.identifier:
            scene.render.engine = item.identifier
            return item.identifier
    print("WARNING: no EEVEE engine found, falling back to Workbench",
          file=sys.stderr)
    scene.render.engine = "BLENDER_WORKBENCH"
    return scene.render.engine


def set_world(scene, rgb, strength=1.0):
    world = bpy.data.worlds.new("RV_World") if not scene.world else scene.world
    scene.world = world
    world.use_nodes = True
    bg = world.node_tree.nodes.get("Background")
    if bg is None:
        bg = world.node_tree.nodes.new("ShaderNodeBackground")
        world.node_tree.links.new(bg.outputs["Background"],
                                  world.node_tree.nodes["World Output"].inputs["Surface"])
    bg.inputs[0].default_value = (*rgb, 1.0)
    bg.inputs[1].default_value = strength
    return world


def make_light(name, energy, travel_dir, hide=False):
    data = bpy.data.lights.new(name, "SUN")
    data.energy = energy
    obj = bpy.data.objects.new(name, data)
    bpy.context.scene.collection.objects.link(obj)
    # `travel_dir` is where the light GOES: the sun's -Z (emission axis)
    # is aligned to it, so the source sits at -travel_dir. E.g. a rim
    # from behind-top (front = -Y) travels (-0.3, -1.0, -0.8).
    d = Vector(travel_dir).normalized()
    obj.rotation_euler = d.to_track_quat("-Z", "Y").to_euler()
    obj.hide_render = hide
    return obj


def make_camera(scene, name, pos, target, lens=35.0):
    data = bpy.data.cameras.new(name)
    data.lens = lens
    data.sensor_width = 36.0
    obj = bpy.data.objects.new(name, data)
    bpy.context.scene.collection.objects.link(obj)
    obj.location = pos
    obj.rotation_euler = (Vector(target) - Vector(pos)).to_track_quat("-Z", "Y").to_euler()
    scene.camera = obj
    return obj


def render_view(scene, out_dir, view, res, prefix=""):
    suffix = "_full" if res == 2048 else ""
    path = os.path.join(out_dir, f"render_{prefix}{view}{suffix}.png")
    scene.render.filepath = path
    bpy.ops.render.render(write_still=True)
    if not os.path.isfile(path) or os.path.getsize(path) <= 4096:
        print(f"FAIL: render_{view}.png missing or empty", file=sys.stderr)
        sys.exit(1)
    print(f"WROTE {path} ({os.path.getsize(path)} bytes)")
    return path


def main():
    args = parse_args()
    obj = bpy.data.objects.get(args.object)
    if obj is None or obj.type != "MESH":
        print(f"FAIL: --object {args.object!r} is not a mesh object",
              file=sys.stderr)
        sys.exit(1)
    os.makedirs(args.out_dir, exist_ok=True)

    # Place the subject in memory: feet at z=0, bbox centre at x=y=0.
    mins, maxs, center, _, _ = world_bbox(obj)
    obj.location = (obj.location.x - center.x, obj.location.y - center.y,
                    obj.location.z - mins.z)
    mins, maxs, center, radius, tris = world_bbox(obj)
    height = maxs.z - mins.z
    print(f"TRIS {tris}")
    print(f"HEIGHT_M {height:.3f}")

    scene = bpy.context.scene
    select_engine(scene)
    res = 2048 if args.resolution == "full" else 512
    scene.render.resolution_x = res
    scene.render.resolution_y = res
    scene.render.resolution_percentage = 100
    scene.render.film_transparent = False
    try:
        scene.eevee.taa_render_samples = 32
    except AttributeError:
        pass

    # Identical lighting for every character: hide scene lights, add RV_*.
    for other in scene.objects:
        if other.type == "LIGHT":
            other.hide_render = True
    key = make_light("RV_Key", 3.0, (-0.5, -1.0, 0.8))
    fill = make_light("RV_Fill", 0.6, (1.0, 0.4, 0.3))
    # Rim: source behind-top (travels front-down), edges the silhouette
    # against the dark world. 1.5 stays below the key for clay gates.
    rim = make_light("RV_Rim", 1.5, (-0.3, -1.0, -0.8))
    set_world(scene, (0.05, 0.05, 0.05))

    fov = 2.0 * math.atan(18.0 / 35.0)
    dist = radius / (0.6 * math.tan(fov / 2.0))
    aim = (0.0, 0.0, height * 0.5)
    studio = {
        "front": Vector((0.0, -1.0, 0.12)),
        "threequarter": Vector((-0.707, -0.707, 0.25)),
        "side": Vector((1.0, 0.0, 0.12)),
        "back": Vector((0.0, 1.0, 0.15)),
    }
    if args.gate:
        # Gate modes (Plan 02): one neutral material for the whole mesh via
        # the view-layer override -- slot colours must not leak through.
        gate_mat = bpy.data.materials.new(f"RV_Gate_{args.gate}")
        gate_mat.use_nodes = True
        if args.gate == "clay":
            bsdf = gate_mat.node_tree.nodes["Principled BSDF"]
            bsdf.inputs["Base Color"].default_value = (0.5, 0.5, 0.5, 1.0)
            bsdf.inputs["Roughness"].default_value = 0.9
        else:  # silhouette: black emission on white, AgX-safe
            nt = gate_mat.node_tree
            nt.nodes.clear()
            out = nt.nodes.new("ShaderNodeOutputMaterial")
            emis = nt.nodes.new("ShaderNodeEmission")
            emis.inputs["Color"].default_value = (0.0, 0.0, 0.0, 1.0)
            emis.inputs["Strength"].default_value = 1.0
            nt.links.new(emis.outputs["Emission"], out.inputs["Surface"])
            set_world(scene, (1.0, 1.0, 1.0))
            scene.view_settings.view_transform = "Standard"
            scene.view_settings.look = "None"
        bpy.context.view_layer.material_override = gate_mat
        if args.turntable:
            for i in range(args.turntable):
                a = 2.0 * math.pi * i / args.turntable
                d = Vector((math.sin(a), -math.cos(a), 0.12)).normalized()
                make_camera(scene, f"RV_Cam_turntable_{i:02d}",
                            Vector(aim) + d * dist, aim)
                render_view(scene, args.out_dir, f"turntable_{i:02d}", res)
        if args.closeup:
            for name, z in (("head", 1.63), ("shoulder", 1.44)):
                aim_c = Vector((0.0, 0.0, z))
                d_c = 0.9
                make_camera(scene, f"RV_Cam_closeup_{name}",
                            aim_c + Vector((-0.6, -0.8, 0.15)).normalized() * d_c,
                            aim_c)
                render_view(scene, args.out_dir, f"closeup_{name}", res)
        if not (args.turntable or args.closeup):
            for view, direction in studio.items():
                pos = Vector(aim) + direction.normalized() * dist
                make_camera(scene, f"RV_Cam_gate_{view}", pos, aim)
                render_view(scene, args.out_dir, view, res,
                            prefix=f"{args.gate}_")
        return

    for view, direction in studio.items():
        pos = Vector(aim) + direction.normalized() * dist
        make_camera(scene, f"RV_Cam_{view}", pos, aim)
        render_view(scene, args.out_dir, view, res)

    # Inscene: FIXED camera, no normalisation. Hangar floor, back wall,
    # marked mirror plane, 1.8 m reference box. All in-memory.
    def box(name, loc, dims, rgb, emission=0.0):
        mesh = bpy.data.meshes.new(name)
        verts = [(-0.5, -0.5, -0.5), (0.5, -0.5, -0.5), (0.5, 0.5, -0.5),
                 (-0.5, 0.5, -0.5), (-0.5, -0.5, 0.5), (0.5, -0.5, 0.5),
                 (0.5, 0.5, 0.5), (-0.5, 0.5, 0.5)]
        faces = [(0, 1, 2, 3), (4, 7, 6, 5), (0, 4, 5, 1),
                 (1, 5, 6, 2), (2, 6, 7, 3), (3, 7, 4, 0)]
        mesh.from_pydata(verts, [], faces)
        mesh.update()
        mat = bpy.data.materials.new(name)
        mat.use_nodes = True
        bsdf = mat.node_tree.nodes["Principled BSDF"]
        bsdf.inputs["Base Color"].default_value = (*rgb, 1.0)
        if emission:
            bsdf.inputs["Emission Strength"].default_value = emission
            bsdf.inputs["Emission Color"].default_value = (*rgb, 1.0)
        mesh.materials.append(mat)
        o = bpy.data.objects.new(name, mesh)
        o.location = loc
        o.dimensions = dims
        bpy.context.scene.collection.objects.link(o)
        return o

    obj.location = (-0.7, 0.0, obj.location.z)  # step aside from the marker
    box("RV_Floor", (0.0, 0.0, -0.05), (12.0, 12.0, 0.1), (0.18, 0.2, 0.23))
    box("RV_BackWall", (0.0, 3.5, 1.5), (12.0, 0.1, 3.0), (0.12, 0.13, 0.15))
    box("RV_Mirror", (-0.7, 2.8, 1.55), (4.4, 0.05, 2.4), (0.85, 0.95, 1.0),
        emission=0.35)
    box("RV_Reference_1_8m", (1.2, 0.0, 0.9), (0.3, 0.3, 1.8),
        (1.0, 0.55, 0.1), emission=0.25)
    make_camera(scene, "RV_Cam_inscene", (1.8, -5.0, 1.7), (-0.2, 0.0, 0.9))
    render_view(scene, args.out_dir, "inscene", res)

    # Beauty: key + rim, brighter neutral world.
    fill.hide_render = True
    set_world(scene, (0.15, 0.15, 0.15))
    make_camera(scene, "RV_Cam_beauty", Vector(aim) + Vector((-0.707, -0.707, 0.25)).normalized() * dist, aim)
    render_view(scene, args.out_dir, "beauty", res)


if __name__ == "__main__":
    try:
        main()
    except Exception:
        # blender --background exits 0 on Python exceptions; fail loudly.
        import traceback
        traceback.print_exc()
        sys.exit(1)
