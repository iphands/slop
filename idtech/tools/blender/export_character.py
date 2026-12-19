#!/usr/bin/env python3
"""Export a plane-demo character .blend to the PDM1 binary (Plan 01, T6).

Run as:  blender --background <blend> --python tools/blender/export_character.py -- \
             --object kess --image kess_atlas --output games/plane-demo/assets/kess.pdm
         add --check for a dry run (validate + print summary, write nothing)

Format (model_scratch/plane-demo/README.md): header <4sIIIII magic/version/
vert_count/index_count/tex_w/tex_h, then per vertex float3 pos, float3 normal,
float2 uv; uint32 indices; raw RGBA8 atlas. Blender (x, y, z) -> (x, z, y)
with index winding reversed exactly once (reflection). image.pixels row 0 is
Blender's bottom row = v=0; dump as-is, NO row flip (shader samples raw uv).
The export normalises placement in memory only (feet z=0, bbox centre x=y=0,
same as render_views.py) and never saves the .blend.
"""

import argparse
import math
import os
import struct
import sys

import bpy
from mathutils import Vector

MAGIC = b"PDM1"
VERSION = 1
MAX_TRIS = 5000
MAX_TEX = 1024


def fail(msg):
    print(f"export_character: {msg}", file=sys.stderr)
    sys.exit(1)


def parse_args():
    argv = sys.argv[sys.argv.index("--") + 1:] if "--" in sys.argv else []
    p = argparse.ArgumentParser()
    p.add_argument("--object", required=True)
    p.add_argument("--image", required=True)
    p.add_argument("--output")
    p.add_argument("--check", action="store_true")
    p.add_argument("--max-tris", type=int, default=MAX_TRIS)
    return p.parse_args(argv)


def slot_color(mat_name):
    n = mat_name.lower()
    if any(k in n for k in ("visor", "lamp", "eye")):
        return (140, 230, 255, 255)
    if "trim" in n:
        return (255, 160, 40, 255)
    if "dark" in n:
        return (45, 55, 52, 255)
    return (90, 120, 100, 255)  # hull


def rasterize(buf, w, h, uv_tri, color):
    """Fill one UV triangle into the RGBA bytearray (uv space, v=0 bottom)."""
    (u0, v0), (u1, v1), (u2, v2) = [(u * (w - 1), v * (h - 1)) for u, v in uv_tri]
    min_x, max_x = int(math.floor(min(u0, u1, u2))), int(math.ceil(max(u0, u1, u2)))
    min_y, max_y = int(math.floor(min(v0, v1, v2))), int(math.ceil(max(v0, v1, v2)))
    denom = (v1 - v2) * (u0 - u2) + (u2 - u1) * (v0 - v2)
    if abs(denom) < 1e-12:
        return
    for py in range(max(0, min_y), min(h - 1, max_y) + 1):
        for px in range(max(0, min_x), min(w - 1, max_x) + 1):
            a = ((v1 - v2) * (px - u2) + (u2 - u1) * (py - v2)) / denom
            b = ((v2 - v0) * (px - u2) + (u0 - u2) * (py - v2)) / denom
            c = 1.0 - a - b
            if a >= -1e-9 and b >= -1e-9 and c >= -1e-9:
                i = (py * w + px) * 4
                buf[i:i + 4] = bytes(color)


def main():
    args = parse_args()
    obj = bpy.data.objects.get(args.object)
    if obj is None:
        meshes = [o.name for o in bpy.data.objects if o.type == "MESH"]
        fail(f"object {args.object!r} not found; meshes in file: {meshes}")
    if obj.type != "MESH":
        fail(f"object {args.object!r} is a {obj.type}, not a MESH")
    if obj.modifiers:
        fail(f"object {args.object!r} has modifiers {list(obj.modifiers)}; "
             "apply them first (static posed mesh only)")
    if obj.data.shape_keys:
        fail(f"object {args.object!r} has shape keys; static posed mesh only")
    # Uniform-scale check: basis-vector lengths of matrix_world must match.
    lengths = [obj.matrix_world.to_3x3().col[i].length for i in range(3)]
    if max(lengths) - min(lengths) > 1e-5:
        fail(f"object {args.object!r} has non-uniform scale {lengths}")
    mesh = obj.data
    if not mesh.polygons:
        fail(f"object {args.object!r} has no polygons")
    if not mesh.uv_layers:
        fail(f"object {args.object!r} has no UV layer; run smart_project "
             "or name the UV map 'UVMap'")
    if len(mesh.uv_layers) > 1:
        print(f"WARNING: {len(mesh.uv_layers)} UV layers; using active "
              f"{mesh.uv_layers.active.name!r}", file=sys.stderr)
    uv_layer = mesh.uv_layers.active.data

    img = bpy.data.images.get(args.image)
    if img is None:
        fail(f"image {args.image!r} not found; images: "
             f"{[i.name for i in bpy.data.images]}")
    if img.channels != 4:
        fail(f"image {args.image!r} has {img.channels} channels, need RGBA (4)")
    w, h = img.size[0], img.size[1]  # bpy_prop_array in Blender 5.x
    if w > MAX_TEX or h > MAX_TEX:
        fail(f"image {args.image!r} is {w}x{h}, exceeds {MAX_TEX} limit")

    # Normalise placement in memory (feet z=0, bbox centre x=y=0).
    mesh.calc_loop_triangles()
    corners = [obj.matrix_world @ v.co for v in mesh.vertices]
    mins = Vector((min(c.x for c in corners), min(c.y for c in corners),
                   min(c.z for c in corners)))
    maxs = Vector((max(c.x for c in corners), max(c.y for c in corners),
                   max(c.z for c in corners)))
    center = (mins + maxs) * 0.5
    obj.location = (obj.location.x - center.x, obj.location.y - center.y,
                    obj.location.z - mins.z)
    bpy.context.view_layer.update()
    mw = obj.matrix_world
    rot = mw.to_3x3()

    verts = []   # (pos, normal, uv) in plane-demo space
    indices = []
    tris = 0
    for poly in mesh.polygons:
        if poly.loop_total < 3:
            fail(f"polygon {poly.index} has {poly.loop_total} loops (< 3)")
        loop_verts = []
        for li in range(poly.loop_start, poly.loop_start + poly.loop_total):
            loop = mesh.loops[li]
            pos = mw @ mesh.vertices[loop.vertex_index].co
            nrm = (rot @ loop.normal).normalized()
            uv = uv_layer[li].uv  # bpy_prop_array: index [0]=u, [1]=v
            if not (-1e-3 <= uv[0] <= 1.0 + 1e-3 and -1e-3 <= uv[1] <= 1.0 + 1e-3):
                fail(f"UV {tuple(uv)} out of [0,1] at loop {li}")
            # Blender (x, y, z) -> plane-demo (x, z, y); normals same swap.
            verts.append(((pos.x, pos.z, pos.y),
                          (nrm.x, nrm.z, nrm.y), (uv[0], uv[1])))
            loop_verts.append(len(verts) - 1)
        # Fan, then reverse winding exactly once (reflection).
        for k in range(1, len(loop_verts) - 1):
            indices.extend((loop_verts[0], loop_verts[k + 1], loop_verts[k]))
            tris += 1
    if tris > args.max_tris:
        fail(f"{tris} triangles exceeds --max-tris {args.max_tris}")

    # Paint atlas zones per material slot (rough winner; T9 paints properly).
    buf = bytearray(w * h * 4)
    for poly in mesh.polygons:
        mat = mesh.materials[poly.material_index] if poly.material_index < len(mesh.materials) else None
        color = slot_color(mat.name if mat else "hull")
        uvs = [tuple(uv_layer[li].uv) for li in range(poly.loop_start,
                                                      poly.loop_start + poly.loop_total)]
        for k in range(1, len(uvs) - 1):
            rasterize(buf, w, h, (uvs[0], uvs[k + 1], uvs[k]), color)

    print(f"TRIS {tris} VERTS {len(verts)} INDICES {len(indices)} "
          f"ATLAS {w}x{h}")
    if args.check:
        print("CHECK OK (dry run, nothing written)")
        return
    if not args.output:
        fail("--output is required unless --check")
    parent = os.path.dirname(os.path.abspath(args.output))
    os.makedirs(parent, exist_ok=True)
    with open(args.output, "wb") as f:
        f.write(struct.pack("<4sIIIII", MAGIC, VERSION, len(verts),
                            len(indices), w, h))
        for pos, nrm, uv in verts:
            f.write(struct.pack("<8f", *pos, *nrm, *uv))
        f.write(struct.pack(f"<{len(indices)}I", *indices))
        f.write(bytes(buf))
    print(f"WROTE {args.output}: {len(verts)} verts, {len(indices)} indices, "
          f"{w}x{h}, {tris} tris")


if __name__ == "__main__":
    try:
        main()
    except SystemExit:
        raise
    except Exception as exc:  # Blender --background exits 0 on exceptions
        fail(f"{type(exc).__name__}: {exc}")
