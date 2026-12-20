#!/usr/bin/env python3
"""Export a plane-demo character .blend to the PDM1 binary (Plan 03, T4).

Run as:  blender --background <blend> --python tools/blender/export_character.py -- \
             --object kess --image kess_atlas --normal-image kess_normal \
             --output games/plane-demo/assets/kess.pdm
         add --check for a dry run (validate + print summary, write nothing)

Format (model_scratch/plane-demo/README.md): header <4sIIIII magic/version/
vert_count/index_count/tex_w/tex_h, then per vertex float3 pos, float3 normal,
float2 uv; uint32 indices; raw RGBA8 albedo atlas; then (version 2 only) a
second raw RGBA8 normal atlas of the same dims, appended directly after the
albedo bytes. Normal atlas is TANGENT-space (Cycles NORMAL bake default)
with roughness packed in alpha; the game perturbs normals tangent-free
from screen-space derivatives, so no tangent attribute is stored.
Blender (x, y, z) -> (x, z, y) with index winding reversed exactly once
(reflection). image.pixels row 0 is Blender's bottom row = v=0; dump as-is,
NO row flip (shader samples raw uv). The export normalises placement in
memory only (feet z=0, bbox centre x=y=0, same as render_views.py) and
never saves the .blend. Geometry comes from the EVALUATED mesh, so live
modifiers (e.g. Subsurf) are honoured; the atlas bytes are dumped from the
image's actual pixels (albedo RGB, AO in alpha).
"""

import argparse
import array
import os
import struct
import sys

import bpy
from mathutils import Vector

MAGIC = b"PDM1"
VERSION = 2
MAX_TRIS = 20000
MAX_TEX = 2048


def fail(msg):
    print(f"export_character: {msg}", file=sys.stderr)
    sys.exit(1)


def parse_args():
    argv = sys.argv[sys.argv.index("--") + 1:] if "--" in sys.argv else []
    p = argparse.ArgumentParser()
    p.add_argument("--object", required=True)
    p.add_argument("--image", required=True)
    p.add_argument("--normal-image", required=True)
    p.add_argument("--output")
    p.add_argument("--check", action="store_true")
    p.add_argument("--max-tris", type=int, default=MAX_TRIS)
    return p.parse_args(argv)


def dump_pixels(img, w, h):
    """Real atlas pixels as RGBA8 bytes (float*255, clamped). Row 0 of
    img.pixels is v=0 (bottom); dump as-is, NO row flip."""
    img.update()
    px = array.array("f", [0.0]) * (w * h * 4)
    img.pixels.foreach_get(px)
    if len(px) != w * h * 4:
        fail(f"image {img.name!r}: got {len(px)} pixel floats, want {w * h * 4}")
    buf = bytearray(min(255, max(0, int(v * 255.0 + 0.5))) for v in px)
    if not any(buf):
        fail(f"image {img.name!r} is entirely zero; bake/pack the atlas "
             "into the .blend first")
    return bytes(buf)


def main():
    args = parse_args()
    obj = bpy.data.objects.get(args.object)
    if obj is None:
        meshes = [o.name for o in bpy.data.objects if o.type == "MESH"]
        fail(f"object {args.object!r} not found; meshes in file: {meshes}")
    if obj.type != "MESH":
        fail(f"object {args.object!r} is a {obj.type}, not a MESH")
    if obj.data.shape_keys:
        fail(f"object {args.object!r} has shape keys; static posed mesh only")
    # Uniform-scale check: basis-vector lengths of matrix_world must match.
    lengths = [obj.matrix_world.to_3x3().col[i].length for i in range(3)]
    if max(lengths) - min(lengths) > 1e-5:
        fail(f"object {args.object!r} has non-uniform scale {lengths}")
    if obj.matrix_world.determinant() < 0:
        fail(f"object {args.object!r} has a mirrored transform "
             "(determinant < 0); that is a second reflection on top of "
             "the axis swap, and winding would flip twice")

    img = bpy.data.images.get(args.image)
    if img is None:
        fail(f"image {args.image!r} not found; images: "
             f"{[i.name for i in bpy.data.images]}")
    if img.channels != 4:
        fail(f"image {args.image!r} has {img.channels} channels, need RGBA (4)")
    if img.colorspace_settings.name != "sRGB":
        fail(f"image {args.image!r} colorspace is "
             f"{img.colorspace_settings.name!r}, need 'sRGB' (the game "
             "texture is R8G8B8A8_SRGB; a non-sRGB tag double-decodes)")
    w, h = img.size[0], img.size[1]  # bpy_prop_array in Blender 5.x
    if w > MAX_TEX or h > MAX_TEX:
        fail(f"image {args.image!r} is {w}x{h}, exceeds {MAX_TEX} limit")
    nimg = bpy.data.images.get(args.normal_image)
    if nimg is None:
        fail(f"normal image {args.normal_image!r} not found; images: "
             f"{[i.name for i in bpy.data.images]}")
    if nimg.channels != 4:
        fail(f"normal image {args.normal_image!r} has {nimg.channels} "
             f"channels, need RGBA (4)")
    if nimg.colorspace_settings.name != "Non-Color":
        fail(f"normal image {args.normal_image!r} colorspace is "
             f"{nimg.colorspace_settings.name!r}, need 'Non-Color' "
             f"(normals are data; an sRGB tag double-decodes them)")
    if nimg.size[0] != w or nimg.size[1] != h:
        fail(f"normal image {args.normal_image!r} is "
             f"{nimg.size[0]}x{nimg.size[1]}, albedo {args.image!r} is "
             f"{w}x{h}; v2 normal atlas must match the albedo dims")

    def evaluated():
        deps = bpy.context.evaluated_depsgraph_get()
        ev = obj.evaluated_get(deps)
        return ev, ev.to_mesh()

    # Export the EVALUATED mesh so live modifiers (Subsurf) are honoured.
    # Normalise placement from the evaluated bbox (feet z=0, centre
    # x=y=0), then re-evaluate so the depsgraph sees the shifted origin.
    ev, mesh = evaluated()
    try:
        corners = [obj.matrix_world @ v.co for v in mesh.vertices]
        mins = Vector((min(c.x for c in corners), min(c.y for c in corners),
                       min(c.z for c in corners)))
        maxs = Vector((max(c.x for c in corners), max(c.y for c in corners),
                       max(c.z for c in corners)))
        center = (mins + maxs) * 0.5
        obj.location = (obj.location.x - center.x,
                        obj.location.y - center.y, obj.location.z - mins.z)
        bpy.context.view_layer.update()
        ev.to_mesh_clear()
        ev, mesh = evaluated()
        if not mesh.polygons:
            fail(f"object {args.object!r} has no polygons (evaluated)")
        if not mesh.uv_layers:
            fail(f"object {args.object!r} has no UV layer; run smart_project "
                 "or name the UV map 'UVMap'")
        if len(mesh.uv_layers) > 1:
            print(f"WARNING: {len(mesh.uv_layers)} UV layers; using active "
                  f"{mesh.uv_layers.active.name!r}", file=sys.stderr)
        uv_layer = mesh.uv_layers.active.data
        mw = obj.matrix_world
        rot = mw.to_3x3()

        verts = []   # (pos, normal, uv) in plane-demo space
        indices = []
        tris = 0
        for poly in mesh.polygons:
            if poly.loop_total < 3:
                fail(f"polygon {poly.index} has {poly.loop_total} loops "
                     "(< 3)")
            loop_verts = []
            for li in range(poly.loop_start,
                            poly.loop_start + poly.loop_total):
                loop = mesh.loops[li]
                pos = mw @ mesh.vertices[loop.vertex_index].co
                nrm = (rot @ loop.normal).normalized()
                uv = uv_layer[li].uv  # bpy_prop_array: [0]=u, [1]=v
                if not (-1e-3 <= uv[0] <= 1.0 + 1e-3 and
                        -1e-3 <= uv[1] <= 1.0 + 1e-3):
                    fail(f"UV {tuple(uv)} out of [0,1] at loop {li}")
                # Blender (x, y, z) -> plane-demo (x, z, y); same swap.
                verts.append(((pos.x, pos.z, pos.y),
                              (nrm.x, nrm.z, nrm.y), (uv[0], uv[1])))
                loop_verts.append(len(verts) - 1)
            # Fan, then reverse winding exactly once (reflection).
            for k in range(1, len(loop_verts) - 1):
                indices.extend((loop_verts[0], loop_verts[k + 1],
                                loop_verts[k]))
                tris += 1
        if tris > args.max_tris:
            fail(f"{tris} triangles exceeds --max-tris {args.max_tris}; "
                 f"modifiers: {[m.name for m in obj.modifiers]}")

        buf = dump_pixels(img, w, h)
        nbuf = dump_pixels(nimg, w, h)

        print(f"TRIS {tris} VERTS {len(verts)} INDICES {len(indices)} "
              f"ATLAS {w}x{h} VERSION {VERSION} NORMAL {w}x{h}")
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
            f.write(bytes(nbuf))
        print(f"WROTE {args.output}: version {VERSION}, {len(verts)} "
              f"verts, {len(indices)} indices, {w}x{h}, {tris} tris")
    finally:
        ev.to_mesh_clear()


if __name__ == "__main__":
    try:
        main()
    except SystemExit:
        raise
    except Exception as exc:  # Blender --background exits 0 on exceptions
        fail(f"{type(exc).__name__}: {exc}")
