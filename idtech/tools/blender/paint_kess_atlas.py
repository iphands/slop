#!/usr/bin/env python3
"""Plan 02 T4: UV islands, AO bake and painted atlas for Kess.

Run: blender --background model_scratch/plane-demo/kess/kess.blend \
         --python tools/blender/paint_kess_atlas.py

Apply Subsurf -> mark seams at material boundaries -> ANGLE_BASED unwrap
(margin 0.048) -> Cycles AO bake -> numpy paint (per-island jitter, value
noise, panel-line darkening from 3D sharp/material edges) with AO in the
alpha channel -> head/shoulder closeups at 1024. Prints ATLAS_PAINTED
with AO_MIN/AO_MEAN/ALBEDO_STD; fails loudly (exit 1) on blank AO,
flat albedo, UV coverage problems, or tris > 10000.
"""
import math
import os
import sys

import bpy
import numpy as np

OUT_DIR = os.path.join("model_scratch", "plane-demo", "kess")
SIZE = 1024
MAX_TRIS = 10000
BASE_COLORS = [  # by material_index: hull, dark, visor, trim
    (0.35, 0.48, 0.40), (0.22, 0.27, 0.25),
    (0.45, 0.98, 1.00), (1.00, 0.62, 0.15),
]
SHARP_DEG = 35.0
HULL, DARK, VISOR, TRIM = 0, 1, 2, 3


def fail(msg):
    print(f"FAIL: {msg}", file=sys.stderr)
    sys.exit(1)


def mark_seams(mesh):
    """Seam material boundaries plus a radial cut through every closed
    shell (ANGLE_BASED cannot solve a closed island; smart_project
    scatters subdivided shells into blob UVs instead)."""
    vert_faces = {}
    for poly in mesh.polygons:
        for v in poly.vertices:
            vert_faces.setdefault(v, []).append(poly.index)
    parent = list(range(len(mesh.polygons)))

    def find(a):
        while parent[a] != a:
            parent[a] = parent[parent[a]]
            a = parent[a]
        return a

    for faces in vert_faces.values():
        for f in faces[1:]:
            parent[find(faces[0])] = find(f)
    edge_faces = {}
    for poly in mesh.polygons:
        vs = poly.vertices
        for i in range(len(vs)):
            edge_faces.setdefault(frozenset((vs[i], vs[(i + 1) % len(vs)])),
                                  []).append(poly)
    shells = {}
    for poly in mesh.polygons:
        shells.setdefault(find(poly.index), []).append(poly)
    for polys in shells.values():
        cx = sum(p.center.x for p in polys) / len(polys)
        cy = sum(p.center.y for p in polys) / len(polys)
        for e in mesh.edges:
            polys_e = edge_faces.get(frozenset((e.vertices[0],
                                                e.vertices[1])), [])
            if not polys_e or find(polys_e[0].index) != find(polys[0].index):
                continue
            if len(polys_e) > 1 and \
                    polys_e[0].material_index != polys_e[1].material_index:
                e.use_seam = True
                continue
            mx = (mesh.vertices[e.vertices[0]].co.x +
                  mesh.vertices[e.vertices[1]].co.x) / 2 - cx
            my = (mesh.vertices[e.vertices[0]].co.y +
                  mesh.vertices[e.vertices[1]].co.y) / 2 - cy
            ang = math.atan2(my, mx)
            if abs(ang) < 0.12 or abs(abs(ang) - math.pi) < 0.12:
                e.use_seam = True


def compute_islands(mesh):
    """Union-find faces over non-seam edges -> {root: [polygons]}."""
    parent = list(range(len(mesh.polygons)))

    def find(a):
        while parent[a] != a:
            parent[a] = parent[parent[a]]
            a = parent[a]
        return a

    edge_faces = {}
    for poly in mesh.polygons:
        vs = poly.vertices
        for i in range(len(vs)):
            edge_faces.setdefault(frozenset((vs[i], vs[(i + 1) % len(vs)])),
                                  []).append(poly.index)
    for e in mesh.edges:
        if e.use_seam:
            continue
        faces = edge_faces.get(frozenset((e.vertices[0], e.vertices[1])), [])
        for other in faces[1:]:
            parent[find(faces[0])] = find(other)
    islands = {}
    for poly in mesh.polygons:
        islands.setdefault(find(poly.index), []).append(poly)
    island_of = {p.index: find(p.index) for p in mesh.polygons}
    return islands, island_of


def islands_and_assert(mesh, uv_layer):
    """Assert UV coverage: in [0,1], single-material islands, no overlap."""
    islands, island_of = compute_islands(mesh)
    uvs = np.array([tuple(uv.uv) for uv in uv_layer.data])
    if uvs.min() < -1e-6 or uvs.max() > 1.0 + 1e-6:
        fail(f"UVs outside [0,1]: min={uvs.min():.4f} max={uvs.max():.4f}")
    for root, polys in islands.items():
        if len({p.material_index for p in polys}) > 1:
            fail(f"island {root} spans multiple materials")
    # True overlap check at full 1024^2 (256^2 misses small islands
    # hiding inside large ones). Islands are margin-separated, so any
    # texel claimed by two islands is a real overlap.
    res = 1024
    owner = np.full((res, res), -1, dtype=np.int32)
    for root, polys in islands.items():
        single = np.full((res, res), -1, dtype=np.int32)
        for poly in polys:
            vs = list(poly.vertices)
            for tri in [(vs[0], vs[i], vs[i + 1])
                        for i in range(1, len(vs) - 1)]:
                uv_pts = []
                for vi in tri:
                    for li in poly.loop_indices:
                        if mesh.loops[li].vertex_index == vi:
                            uv_pts.append(uv_layer.data[li].uv[:])
                            break
                uv_pts = np.array(uv_pts, dtype=np.float64)
                px, py = uv_pts[:, 0] * res, uv_pts[:, 1] * res
                x0, x1 = int(max(0, px.min())), int(min(res - 1, px.max()))
                y0, y1 = int(max(0, py.min())), int(min(res - 1, py.max()))
                if x1 <= x0 or y1 <= y0:
                    continue
                ys, xs = np.mgrid[y0:y1 + 1, x0:x1 + 1].astype(np.float64)
                den = (py[1] - py[2]) * (px[0] - px[2]) + \
                    (px[2] - px[1]) * (py[0] - py[2])
                if abs(den) < 1e-12:
                    continue
                b0 = ((py[1] - py[2]) * (xs - px[2]) +
                      (px[2] - px[1]) * (ys - py[2])) / den
                b1 = ((py[2] - py[0]) * (xs - px[2]) +
                      (px[0] - px[2]) * (ys - py[2])) / den
                mask = (b0 >= 0) & (b1 >= 0) & (1.0 - b0 - b1 >= 0)
                region = single[y0:y1 + 1, x0:x1 + 1]
                region[mask] = root
                single[y0:y1 + 1, x0:x1 + 1] = region
        clash = (single >= 0) & (owner >= 0)
        if clash.any():
            fail(f"islands {root} and {int(owner[clash][0])} overlap "
                 f"in UV space")
        owner[single >= 0] = root
    return islands, island_of


def value_noise(size=SIZE, grid=64, seed=7):
    rng = np.random.default_rng(seed)
    g = rng.random((grid, grid), dtype=np.float32)
    # Bilinear upsample grid -> size x size.
    ys = (np.arange(size) + 0.5) * grid / size - 0.5
    xs = (np.arange(size) + 0.5) * grid / size - 0.5
    y0, x0 = np.floor(ys).astype(int), np.floor(xs).astype(int)
    fy, fx = (ys - y0).astype(np.float32), (xs - x0).astype(np.float32)
    y0c, x0c = np.clip(y0, 0, grid - 1), np.clip(x0, 0, grid - 1)
    y1c, x1c = np.clip(y0 + 1, 0, grid - 1), np.clip(x0 + 1, 0, grid - 1)
    top = g[y0c[:, None], x0c[None, :]] * (1 - fx)[None, :] + \
        g[y0c[:, None], x1c[None, :]] * fx[None, :]
    bot = g[y1c[:, None], x0c[None, :]] * (1 - fx)[None, :] + \
        g[y1c[:, None], x1c[None, :]] * fx[None, :]
    return (top * (1 - fy)[:, None] + bot * fy[:, None]).astype(np.float32)


def paint(mesh, uv_layer, ao, island_of, islands):
    """Rasterize UV triangles (no winding cull, no y-flip: row 0 = v=0).
    Panel lines darken near 3D sharp/material edges only."""
    rng = np.random.default_rng(19)
    jitter = {root: 1.0 + rng.uniform(-0.08, 0.08) for root in islands}
    noise = value_noise()
    rgb = np.zeros((SIZE, SIZE, 3), dtype=np.float32)
    # Edge -> adjacent face normals/materials for sharpness.
    edge_faces = {}
    for poly in mesh.polygons:
        vs = poly.vertices
        for i in range(len(vs)):
            edge_faces.setdefault(frozenset((vs[i], vs[(i + 1) % len(vs)])),
                                  []).append(poly)
    sharp = {}
    cos_thr = math.cos(math.radians(SHARP_DEG))
    for key, polys in edge_faces.items():
        if len(polys) < 2:
            sharp[key] = True  # boundary edge: panel line
            continue
        sharp[key] = (polys[0].material_index != polys[1].material_index
                      or polys[0].normal.dot(polys[1].normal) < cos_thr)
    for poly in mesh.polygons:
        vs = list(poly.vertices)
        tris = [(vs[0], vs[i], vs[i + 1]) for i in range(1, len(vs) - 1)]
        base = np.array(BASE_COLORS[poly.material_index], dtype=np.float32)
        bright = jitter[island_of[poly.index]]
        for tri in tris:
            # UV per vertex via loop lookup.
            uv_pts = []
            for vi in tri:
                for li in poly.loop_indices:
                    if mesh.loops[li].vertex_index == vi:
                        uv_pts.append(uv_layer.data[li].uv[:])
                        break
            uv_pts = np.array(uv_pts, dtype=np.float64)
            px = uv_pts[:, 0] * SIZE
            py = uv_pts[:, 1] * SIZE
            x0, x1 = int(max(0, px.min())), int(min(SIZE - 1, px.max()))
            y0, y1 = int(max(0, py.min())), int(min(SIZE - 1, py.max()))
            if x1 <= x0 or y1 <= y0:
                continue
            ys, xs = np.mgrid[y0:y1 + 1, x0:x1 + 1].astype(np.float64)
            den = (py[1] - py[2]) * (px[0] - px[2]) + \
                (px[2] - px[1]) * (py[0] - py[2])
            if abs(den) < 1e-12:
                continue
            b0 = ((py[1] - py[2]) * (xs - px[2]) +
                  (px[2] - px[1]) * (ys - py[2])) / den
            b1 = ((py[2] - py[0]) * (xs - px[2]) +
                  (px[0] - px[2]) * (ys - py[2])) / den
            b2 = 1.0 - b0 - b1
            mask = (b0 >= 0) & (b1 >= 0) & (b2 >= 0)
            if not mask.any():
                continue
            patch = rgb[y0:y1 + 1, x0:x1 + 1]
            scale = (0.97 + 0.06 * noise[y0:y1 + 1, x0:x1 + 1])[:, :, None]
            col = base[None, None, :] * bright * scale
            # AO grime into the albedo recesses.
            ao_patch = ao.reshape(SIZE, SIZE)[y0:y1 + 1, x0:x1 + 1]
            col = col * (0.82 + 0.18 * ao_patch)[:, :, None]
            # Vertical gradient: darker at the feet, lighter at the head.
            z3 = np.array([mesh.vertices[vi].co.z for vi in tri])
            zb = b0 * z3[0] + b1 * z3[1] + b2 * z3[2]
            col = col * (0.92 + 0.08 * np.clip(zb / 1.78, 0.0, 1.0))[:, :, None]
            patch[mask] = col[mask]
            # Panel lines: darken near sharp edges (edge opposite vertex k).
            for k, a, b in ((0, tri[1], tri[2]), (1, tri[2], tri[0]),
                            (2, tri[0], tri[1])):
                if sharp.get(frozenset((a, b)), False):
                    near = mask & ((b0 if k == 0 else
                                    b1 if k == 1 else b2) < 0.025)
                    patch[near] *= 0.75
            rgb[y0:y1 + 1, x0:x1 + 1] = patch
    return rgb


def make_light(name, energy, direction):
    data = bpy.data.lights.new(name, "SUN")
    data.energy = energy
    obj = bpy.data.objects.new(name, data)
    from mathutils import Vector
    d = Vector(direction).normalized()
    obj.rotation_euler = d.to_track_quat("-Z", "Y").to_euler()
    bpy.context.scene.collection.objects.link(obj)
    return obj


def main():
    os.makedirs(OUT_DIR, exist_ok=True)
    obj = bpy.data.objects.get("kess")
    if obj is None or obj.type != "MESH":
        fail("no mesh object 'kess' in the blend")
    bpy.context.view_layer.objects.active = obj
    obj.select_set(True)
    for mod in list(obj.modifiers):
        bpy.ops.object.modifier_apply(modifier=mod.name)
    mesh = obj.data
    mesh.update()
    tris = sum(len(p.vertices) - 2 for p in mesh.polygons)
    if tris > MAX_TRIS:
        fail(f"applied tris {tris} > {MAX_TRIS}")

    mark_seams(mesh)
    bpy.ops.object.mode_set(mode="EDIT")
    bpy.ops.mesh.select_all(action="SELECT")
    # ANGLE_BASED can pack islands on top of each other; retry once with
    # a larger margin before giving up.
    for margin in (0.048, 0.09):
        bpy.ops.uv.unwrap(method="ANGLE_BASED", margin=margin)
        bpy.ops.object.mode_set(mode="OBJECT")
        uv_layer = mesh.uv_layers.active
        if uv_layer is None or len(uv_layer.data) != len(mesh.loops):
            fail(f"bad UV layer after unwrap: "
                 f"{len(uv_layer.data) if uv_layer else None} vs "
                 f"{len(mesh.loops)} loops")
        try:
            islands, island_of = islands_and_assert(mesh, uv_layer)
            break
        except SystemExit:
            if margin == 0.09:
                raise
            print(f"unwrap margin {margin} failed coverage; retrying "
                  f"with 0.09", file=sys.stderr)
            bpy.ops.object.mode_set(mode="EDIT")
            bpy.ops.mesh.select_all(action="SELECT")

    # Checker gate: stretch must be visible, not assumed away.
    checker = bpy.data.images.new("checker", 256, 256)
    px = np.zeros((256, 256, 4), dtype=np.float32)
    px[:, :] = [0.8, 0.8, 0.8, 1.0]
    px.reshape(16, 16, 16, 16, 4)[:, ::2, :, ::2, :] = [0.1, 0.1, 0.1, 1.0]
    checker.pixels[:] = px.ravel().tolist()
    checker.update()
    gate_mat = bpy.data.materials.new("PA_Checker")
    gate_mat.use_nodes = True
    bsdf = gate_mat.node_tree.nodes["Principled BSDF"]
    tex = gate_mat.node_tree.nodes.new("ShaderNodeTexImage")
    tex.image = checker
    gate_mat.node_tree.links.new(tex.outputs["Color"], bsdf.inputs["Base Color"])
    scene = bpy.context.scene
    scene.render.engine = next(
        (i.identifier for i in scene.render.bl_rna.properties[
            "engine"].enum_items if "EEVEE" in i.identifier),
        "BLENDER_WORKBENCH")
    scene.render.resolution_x = 512
    scene.render.resolution_y = 512
    scene.render.resolution_percentage = 100
    scene.view_settings.view_transform = "Standard"
    for other in scene.objects:
        if other.type == "LIGHT":
            other.hide_render = True
    make_light("PA_Key", 3.0, (-0.5, -1.0, 0.8))
    make_light("PA_Fill", 0.6, (1.0, 0.4, 0.3))
    if not scene.world:
        scene.world = bpy.data.worlds.new("PA_World")
    scene.world.use_nodes = True
    bg = scene.world.node_tree.nodes.get("Background")
    bg.inputs[0].default_value = (0.05, 0.05, 0.05, 1.0)
    bpy.context.view_layer.material_override = gate_mat
    from mathutils import Vector
    aim = Vector((0.0, 0.0, 1.63))
    cam_data = bpy.data.cameras.new("PA_Checker")
    cam = bpy.data.objects.new("PA_Checker", cam_data)
    scene.collection.objects.link(cam)
    cam.location = aim + Vector((-0.6, -0.8, 0.15)).normalized() * 0.9
    cam.rotation_euler = (Vector(aim) - cam.location).to_track_quat("-Z", "Y").to_euler()
    scene.camera = cam
    scene.render.filepath = os.path.join(OUT_DIR, "render_checker_head.png")
    bpy.ops.render.render(write_still=True)
    bpy.context.view_layer.material_override = None
    for name in ("PA_Key", "PA_Fill", "PA_Checker"):
        bpy.data.objects.remove(bpy.data.objects[name], do_unlink=True)

    # AO bake into a node-referenced atlas image. Purge any stale
    # 'kess_atlas*' first: images.new() would otherwise create
    # 'kess_atlas.001' while materials still point at the old one.
    for old in [i for i in bpy.data.images if i.name.startswith("kess_atlas")]:
        bpy.data.images.remove(old)
    img = bpy.data.images.new("kess_atlas", SIZE, SIZE, alpha=True)
    if img.name != "kess_atlas":
        fail(f"atlas image named {img.name!r}, expected 'kess_atlas'")
    img.pixels[:] = [1.0, 1.0, 1.0, 1.0] * (SIZE * SIZE)
    img.update()
    for slot in obj.material_slots:
        mat = slot.material
        if mat is None or not mat.use_nodes:
            continue
        for n in mat.node_tree.nodes:
            n.select = False
        tex = mat.node_tree.nodes.new("ShaderNodeTexImage")
        tex.image = img
        tex.select = True
        mat.node_tree.nodes.active = tex
        mat.node_tree.links.new(tex.outputs["Color"],
                                mat.node_tree.nodes["Principled BSDF"]
                                .inputs["Base Color"])
    obj.active_material_index = 0
    bpy.ops.object.mode_set(mode="EDIT")
    bpy.ops.mesh.select_all(action="SELECT")
    scene.render.engine = "CYCLES"
    scene.cycles.samples = 32
    scene.cycles.device = "CPU"
    scene.world.light_settings.distance = 0.75
    scene.render.bake.margin = 16
    bpy.ops.object.bake(type="AO", target="IMAGE_TEXTURES", use_clear=True)
    bpy.ops.object.mode_set(mode="OBJECT")
    ao = np.array(img.pixels).reshape(-1, 4)[:, 0].astype(np.float32).copy()
    diag = bpy.data.images.new("kess_ao_diag", SIZE, SIZE, alpha=True)
    dp = np.ones((SIZE * SIZE, 4), dtype=np.float32)
    dp[:, :3] = ao[:, None]
    diag.pixels[:] = dp.ravel().tolist()
    diag.update()
    diag.save_render(os.path.join(OUT_DIR, "kess_ao.png"))
    bpy.data.images.remove(diag)

    rgb = paint(mesh, uv_layer, ao, island_of, islands)
    out = np.ones((SIZE * SIZE, 4), dtype=np.float32)
    out[:, :3] = rgb.reshape(-1, 3)
    out[:, 3] = ao
    img.pixels[:] = out.ravel().tolist()
    img.update()
    img.pack()
    lum = rgb.mean(axis=2)
    if ao.mean() > 0.95:
        fail(f"AO bake looks blank: AO_MEAN={ao.mean():.3f}")
    if lum.std() < 0.03:
        fail(f"albedo looks flat: ALBEDO_STD={lum.std():.4f}")
    bpy.ops.wm.save_mainfile(filepath=os.path.join(OUT_DIR, "kess.blend"))
    print(f"ATLAS_PAINTED islands={len(islands)} AO_MIN={ao.min():.3f} "
          f"AO_MEAN={ao.mean():.3f} ALBEDO_STD={lum.std():.4f} tris={tris}")

    # 1024 head/shoulder closeups through the painted atlas.
    scene.render.engine = next(
        (i.identifier for i in scene.render.bl_rna.properties[
            "engine"].enum_items if "EEVEE" in i.identifier),
        "BLENDER_WORKBENCH")
    try:
        scene.eevee.taa_render_samples = 32
    except AttributeError:
        pass
    scene.render.resolution_x = 1024
    scene.render.resolution_y = 1024
    make_light("PA_Key", 3.0, (-0.5, -1.0, 0.8))
    make_light("PA_Fill", 0.6, (1.0, 0.4, 0.3))
    for name, z in (("head", 1.63), ("shoulder", 1.44)):
        aim_c = Vector((0.0, 0.0, z))
        cd = bpy.data.cameras.new(f"PA_{name}")
        cam = bpy.data.objects.new(f"PA_{name}", cd)
        scene.collection.objects.link(cam)
        cam.location = aim_c + Vector((-0.6, -0.8, 0.15)).normalized() * 0.9
        cam.rotation_euler = (aim_c - cam.location).to_track_quat("-Z", "Y").to_euler()
        scene.camera = cam
        scene.render.filepath = os.path.join(OUT_DIR, f"render_closeup_{name}.png")
        bpy.ops.render.render(write_still=True)
        bpy.data.objects.remove(cam, do_unlink=True)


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
