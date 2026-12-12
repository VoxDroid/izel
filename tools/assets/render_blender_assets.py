"""
Procedural Blender generator for Izel's 2D flat programming language icon,
2D flat UI icon set, and sunlit architectural studio plates.

Run with:
  blender --background --python tools/assets/render_blender_assets.py -- --mode icons --out /tmp/izel_assets
  blender --background --python tools/assets/render_blender_assets.py -- --mode plates --out /tmp/izel_assets
  blender --background --python tools/assets/render_blender_assets.py -- --mode all --out /tmp/izel_assets
"""

import argparse
import math
import os
import sys

import bmesh
import bpy
from mathutils import Euler, Matrix, Vector


def parse_args():
    argv = sys.argv
    if "--" in argv:
        argv = argv[argv.index("--") + 1 :]
    else:
        argv = []
    parser = argparse.ArgumentParser()
    parser.add_argument("--mode", choices=["icons", "plates", "all"], default="all")
    parser.add_argument("--out", default="docs/assets")
    return parser.parse_args(argv)


def srgb_to_linear(c):
    if c <= 0.04045:
        return c / 12.92
    return ((c + 0.055) / 1.055) ** 2.4


def hex_rgba(hex_str, alpha=1.0):
    h = hex_str.lstrip("#")
    r = srgb_to_linear(int(h[0:2], 16) / 255.0)
    g = srgb_to_linear(int(h[2:4], 16) / 255.0)
    b = srgb_to_linear(int(h[4:6], 16) / 255.0)
    return (r, g, b, alpha)


def clear_scene():
    bpy.ops.wm.read_factory_settings(use_empty=True)


# =============================================================================
# PART A: 2D ORTHOGRAPHIC FLAT LOGO & UI ICON SUITE
# =============================================================================


def make_flat_mat(name, hex_color):
    mat = bpy.data.materials.new(name=name)
    mat.use_nodes = True
    nt = mat.node_tree
    nt.nodes.clear()
    out = nt.nodes.new("ShaderNodeOutputMaterial")
    em = nt.nodes.new("ShaderNodeEmission")
    em.inputs["Color"].default_value = hex_rgba(hex_color)
    em.inputs["Strength"].default_value = 1.0
    nt.links.new(em.outputs["Emission"], out.inputs["Surface"])
    return mat


def make_2d_poly(name, pts_2d, z, mat):
    mesh = bpy.data.meshes.new(name)
    obj = bpy.data.objects.new(name, mesh)
    bpy.context.collection.objects.link(obj)
    bm = bmesh.new()
    verts = [bm.verts.new((x, y, z)) for (x, y) in pts_2d]
    bm.faces.new(verts)
    bm.normal_update()
    bm.to_mesh(mesh)
    bm.free()
    obj.data.materials.append(mat)
    return obj


def make_2d_stroke_poly(name, pts_2d, width, z, mat, closed=True):
    mesh = bpy.data.meshes.new(name)
    obj = bpy.data.objects.new(name, mesh)
    bpy.context.collection.objects.link(obj)
    bm = bmesh.new()

    n = len(pts_2d)
    hw = width * 0.5
    segs = n if closed else n - 1
    for i in range(segs):
        p0 = Vector((pts_2d[i][0], pts_2d[i][1]))
        p1 = Vector((pts_2d[(i + 1) % n][0], pts_2d[(i + 1) % n][1]))
        d = p1 - p0
        length = d.length
        if length < 1e-6:
            continue
        t = d / length
        nrm = Vector((-t.y, t.x)) * hw
        v0 = bm.verts.new((p0.x + nrm.x, p0.y + nrm.y, z))
        v1 = bm.verts.new((p1.x + nrm.x, p1.y + nrm.y, z))
        v2 = bm.verts.new((p1.x - nrm.x, p1.y - nrm.y, z))
        v3 = bm.verts.new((p0.x - nrm.x, p0.y - nrm.y, z))
        bm.faces.new([v0, v1, v2, v3])

    join_segs = 18
    for i in range(n):
        cx, cy = pts_2d[i]
        ring = []
        for k in range(join_segs):
            a = 2.0 * math.pi * k / join_segs
            ring.append(bm.verts.new((cx + math.cos(a) * hw, cy + math.sin(a) * hw, z)))
        bm.faces.new(ring)

    bm.normal_update()
    bm.to_mesh(mesh)
    bm.free()
    obj.data.materials.append(mat)
    return obj


def make_2d_circle(name, cx, cy, r, z, mat, segs=48):
    pts = [
        (cx + r * math.cos(2.0 * math.pi * i / segs), cy + r * math.sin(2.0 * math.pi * i / segs))
        for i in range(segs)
    ]
    return make_2d_poly(name, pts, z, mat)


def make_2d_rect(name, x0, y0, x1, y1, z, mat):
    return make_2d_poly(name, [(x0, y0), (x1, y0), (x1, y1), (x0, y1)], z, mat)


def rot2(x, y, deg):
    rad = math.radians(deg)
    c, s = math.cos(rad), math.sin(rad)
    return (x * c - y * s, x * s + y * c)


def setup_flat_2d_scene(res_x=1024, res_y=1024, ortho_scale=2.3, samples=32):
    clear_scene()
    scene = bpy.context.scene
    scene.render.engine = "CYCLES"
    scene.cycles.device = "CPU"
    scene.cycles.samples = samples
    scene.cycles.use_denoising = False
    scene.cycles.max_bounces = 0
    scene.cycles.diffuse_bounces = 0
    scene.cycles.glossy_bounces = 0
    scene.cycles.transparent_max_bounces = 4
    scene.render.film_transparent = True
    scene.render.resolution_x = res_x
    scene.render.resolution_y = res_y
    scene.render.resolution_percentage = 100
    scene.render.image_settings.file_format = "PNG"
    scene.render.image_settings.color_mode = "RGBA"
    scene.render.image_settings.color_depth = "8"

    scene.view_settings.view_transform = "Standard"
    scene.view_settings.look = "None"
    scene.view_settings.exposure = 0.0
    scene.view_settings.gamma = 1.0

    cam_data = bpy.data.cameras.new("OrthoCam")
    cam_data.type = "ORTHO"
    cam_data.ortho_scale = ortho_scale
    cam_obj = bpy.data.objects.new("OrthoCam", cam_data)
    bpy.context.collection.objects.link(cam_obj)
    cam_obj.location = (0.0, 0.0, 5.0)
    cam_obj.rotation_euler = (0.0, 0.0, 0.0)
    scene.camera = cam_obj
    return scene


def render_izel_2d_logo(out_path):
    """
    Official 2D Izel programming language icon, rendered orthographically in Blender.
    Clean 2D flat cel-shaded geometric star + pointy-top hexagon + vertical azure diamond.
    """
    scene = setup_flat_2d_scene(res_x=1024, res_y=1024, ortho_scale=2.20, samples=32)

    ink = make_flat_mat("Ink", "#0F1B2E")
    frame_navy = make_flat_mat("FrameNavy", "#1C2E4A")
    ice_white = make_flat_mat("IceWhite", "#F3FAFF")
    ice_light = make_flat_mat("IceLight", "#A5F0FF")
    azure = make_flat_mat("Azure", "#3EA8F6")
    cobalt = make_flat_mat("Cobalt", "#1F6FC9")
    cobalt_mid = make_flat_mat("CobaltMid", "#2B84DF")

    stroke_outer = 0.036
    stroke_inner = 0.024

    # 1. Six secondary crystal shards tucked cleanly behind primary spikes & hex
    for idx in range(6):
        ang = idx * 60.0
        rot_deg = ang - 90.0
        local_l = [(0.0, 0.16), (-0.17, 0.36), (0.0, 0.72)]
        local_r = [(0.0, 0.16), (0.0, 0.72), (0.17, 0.36)]
        outline_pts = [rot2(x, y, rot_deg) for (x, y) in [(0.0, 0.16), (-0.17, 0.36), (0.0, 0.72), (0.17, 0.36)]]
        pts_l = [rot2(x, y, rot_deg) for (x, y) in local_l]
        pts_r = [rot2(x, y, rot_deg) for (x, y) in local_r]

        make_2d_stroke_poly(f"SecOut_{idx}", outline_pts, stroke_outer, 0.01, ink, closed=True)
        make_2d_poly(f"SecL_{idx}", pts_l, 0.02, cobalt_mid)
        make_2d_poly(f"SecR_{idx}", pts_r, 0.02, cobalt)
        make_2d_stroke_poly(f"SecSpine_{idx}", [pts_l[0], pts_l[2]], stroke_inner * 0.85, 0.03, ink, closed=False)

    # 2. Six primary sharp crystal spikes anchored cleanly underneath central hexagon
    for idx in range(6):
        ang = 90.0 - idx * 60.0
        rot_deg = ang - 90.0

        left_poly_local = [
            (0.0, 0.18),
            (-0.24, 0.30),
            (-0.22, 0.44),
            (-0.14, 0.58),
            (-0.08, 0.74),
            (0.0, 1.00),
        ]
        right_poly_local = [
            (0.0, 0.18),
            (0.0, 1.00),
            (0.11, 0.66),
            (0.24, 0.52),
            (0.22, 0.30),
        ]
        full_outline_local = [
            (0.0, 0.18),
            (-0.24, 0.30),
            (-0.22, 0.44),
            (-0.14, 0.58),
            (-0.08, 0.74),
            (0.0, 1.00),
            (0.11, 0.66),
            (0.24, 0.52),
            (0.22, 0.30),
        ]

        pts_l = [rot2(x, y, rot_deg) for (x, y) in left_poly_local]
        pts_r = [rot2(x, y, rot_deg) for (x, y) in right_poly_local]
        pts_out = [rot2(x, y, rot_deg) for (x, y) in full_outline_local]

        make_2d_stroke_poly(f"PriOut_{idx}", pts_out, stroke_outer, 0.05, ink, closed=True)
        make_2d_poly(f"PriL_{idx}", pts_l, 0.06, ice_light)
        make_2d_poly(f"PriR_{idx}", pts_r, 0.06, azure)
        make_2d_stroke_poly(f"PriSpine_{idx}", [pts_l[0], pts_l[-1]], stroke_inner, 0.07, ink, closed=False)

    # 3. Pointy-top central hexagon frame
    def hex_pts(radius):
        return [
            (radius * math.cos(math.radians(90.0 + i * 60.0)), radius * math.sin(math.radians(90.0 + i * 60.0)))
            for i in range(6)
        ]

    outer_hex = hex_pts(0.425)
    inner_hex = hex_pts(0.330)

    make_2d_stroke_poly("HexOuterStroke", outer_hex, stroke_outer, 0.10, ink, closed=True)
    make_2d_poly("HexFrameFill", outer_hex, 0.11, frame_navy)
    make_2d_stroke_poly("HexInnerStroke", inner_hex, stroke_inner * 1.15, 0.12, ink, closed=True)
    make_2d_poly("HexInnerFill", inner_hex, 0.13, ice_white)

    # 4. Crisp vertical center diamond
    d_top = (0.0, 0.188)
    d_bot = (0.0, -0.188)
    d_left = (-0.080, 0.0)
    d_right = (0.080, 0.0)
    diamond_all = [d_top, d_left, d_bot, d_right]

    make_2d_stroke_poly("DiamondStroke", diamond_all, stroke_inner * 1.15, 0.15, ink, closed=True)
    make_2d_poly("DiamondL", [d_top, d_left, d_bot], 0.16, ice_light)
    make_2d_poly("DiamondR", [d_top, d_bot, d_right], 0.16, azure)
    make_2d_stroke_poly("DiamondSpine", [d_top, d_bot], stroke_inner * 0.6, 0.17, ink, closed=False)

    scene.render.filepath = out_path
    bpy.ops.render.render(write_still=True)


def render_ui_icon(name, out_path, builder_fn):
    scene = setup_flat_2d_scene(res_x=256, res_y=256, ortho_scale=2.2, samples=24)
    mats = {
        "ink": make_flat_mat("Ink", "#0F1B2E"),
        "cobalt": make_flat_mat("Cobalt", "#1E6FD9"),
        "azure": make_flat_mat("Azure", "#3EA8F6"),
        "ice": make_flat_mat("Ice", "#A5F0FF"),
        "paper": make_flat_mat("Paper", "#F6F7F9"),
        "slate": make_flat_mat("Slate", "#475569"),
    }
    builder_fn(mats)
    scene.render.filepath = out_path
    bpy.ops.render.render(write_still=True)


def build_icon_effects(m):
    w = 0.11
    make_2d_stroke_poly("LineIn", [(-0.85, 0.0), (-0.35, 0.0)], w, 0.02, m["ink"], closed=False)
    make_2d_stroke_poly("LineTop", [(0.0, 0.35), (0.0, 0.62), (0.82, 0.62)], w, 0.02, m["cobalt"], closed=False)
    make_2d_stroke_poly("LineBot", [(0.0, -0.35), (0.0, -0.62), (0.82, -0.62)], w, 0.02, m["ink"], closed=False)
    make_2d_stroke_poly("LineMid", [(0.35, 0.0), (0.82, 0.0)], w, 0.02, m["ink"], closed=False)
    diam = [(0.0, 0.42), (-0.42, 0.0), (0.0, -0.42), (0.42, 0.0)]
    make_2d_stroke_poly("DiamOut", diam, 0.11, 0.04, m["ink"], closed=True)
    make_2d_poly("DiamL", [(0.0, 0.36), (-0.36, 0.0), (0.0, -0.36)], 0.05, m["ice"])
    make_2d_poly("DiamR", [(0.0, 0.36), (0.0, -0.36), (0.36, 0.0)], 0.05, m["azure"])
    make_2d_circle("NodeT", 0.82, 0.62, 0.12, 0.06, m["cobalt"])
    make_2d_circle("NodeM", 0.82, 0.0, 0.12, 0.06, m["ink"])
    make_2d_circle("NodeB", 0.82, -0.62, 0.12, 0.06, m["ink"])


def build_icon_witness(m):
    hex_p = [
        (0.80 * math.cos(math.radians(90 + i * 60)), 0.80 * math.sin(math.radians(90 + i * 60)))
        for i in range(6)
    ]
    make_2d_poly("HexFill", hex_p, 0.01, m["paper"])
    make_2d_poly("HexTop", [hex_p[0], hex_p[1], (0.0, 0.12), hex_p[5]], 0.02, m["ice"])
    make_2d_stroke_poly("HexOut", hex_p, 0.12, 0.04, m["ink"], closed=True)
    make_2d_stroke_poly("Check", [(-0.34, -0.02), (-0.08, -0.28), (0.38, 0.24)], 0.13, 0.05, m["cobalt"], closed=False)


def build_icon_zones(m):
    r1 = [(-0.82, -0.82), (0.82, -0.82), (0.82, 0.82), (-0.82, 0.82)]
    r2 = [(-0.46, -0.46), (0.46, -0.46), (0.46, 0.46), (-0.46, 0.46)]
    r3 = [(-0.18, -0.18), (0.18, -0.18), (0.18, 0.18), (-0.18, 0.18)]
    make_2d_poly("OuterFill", r1, 0.01, m["paper"])
    make_2d_stroke_poly("OuterStroke", r1, 0.11, 0.02, m["ink"], closed=True)
    make_2d_poly("MidFill", r2, 0.03, m["ice"])
    make_2d_stroke_poly("MidStroke", r2, 0.10, 0.04, m["cobalt"], closed=True)
    make_2d_poly("CoreFill", r3, 0.05, m["cobalt"])


def build_icon_book(m):
    left_pg = [(-0.82, -0.58), (-0.04, -0.68), (-0.04, 0.62), (-0.82, 0.72)]
    right_pg = [(0.04, -0.68), (0.82, -0.58), (0.82, 0.72), (0.04, 0.62)]
    make_2d_poly("LPg", left_pg, 0.01, m["paper"])
    make_2d_poly("RPg", right_pg, 0.01, m["ice"])
    make_2d_stroke_poly("LOut", left_pg, 0.10, 0.02, m["ink"], closed=True)
    make_2d_stroke_poly("ROut", right_pg, 0.10, 0.02, m["ink"], closed=True)
    for y in (0.30, 0.04, -0.22):
        make_2d_stroke_poly(f"Rule_{y}", [(0.22, y), (0.64, y + 0.04)], 0.07, 0.04, m["cobalt"], closed=False)


def build_icon_spec(m):
    rect = [(-0.68, -0.80), (0.68, -0.80), (0.68, 0.80), (-0.68, 0.80)]
    make_2d_poly("Sheet", rect, 0.01, m["paper"])
    make_2d_stroke_poly("SheetOut", rect, 0.10, 0.02, m["ink"], closed=True)
    make_2d_rect("HeaderBar", -0.44, 0.34, 0.44, 0.54, 0.03, m["cobalt"])
    for y in (0.06, -0.22, -0.50):
        make_2d_stroke_poly(f"SpecL_{y}", [(-0.44, y), (0.44, y)], 0.08, 0.04, m["ink"], closed=False)


def build_icon_examples(m):
    for idx, dy in enumerate((-0.44, 0.0, 0.44)):
        pts = [(0.0, dy + 0.36), (-0.78, dy), (0.0, dy - 0.36), (0.78, dy)]
        fill = m["ice"] if idx == 2 else (m["paper"] if idx == 1 else m["azure"])
        make_2d_poly(f"Plate_{idx}", pts, 0.01 + idx * 0.03, fill)
        make_2d_stroke_poly(f"PlateOut_{idx}", pts, 0.09, 0.02 + idx * 0.03, m["ink"], closed=True)


def build_icon_playground(m):
    frame = [(-0.82, -0.66), (0.82, -0.66), (0.82, 0.66), (-0.82, 0.66)]
    make_2d_poly("FrameBg", frame, 0.01, m["paper"])
    make_2d_stroke_poly("FrameOut", frame, 0.10, 0.02, m["ink"], closed=True)
    make_2d_stroke_poly("TopBar", [(-0.82, 0.34), (0.82, 0.34)], 0.08, 0.03, m["ink"], closed=False)
    tri = [(-0.22, 0.14), (-0.22, -0.44), (0.34, -0.15)]
    make_2d_poly("PlayFill", tri, 0.04, m["cobalt"])
    make_2d_stroke_poly("PlayOut", tri, 0.07, 0.05, m["ink"], closed=True)


def build_icon_terminal(m):
    frame = [(-0.82, -0.66), (0.82, -0.66), (0.82, 0.66), (-0.82, 0.66)]
    make_2d_poly("TBg", frame, 0.01, m["ink"])
    make_2d_stroke_poly("TOut", frame, 0.08, 0.02, m["ink"], closed=True)
    make_2d_stroke_poly("Prompt", [(-0.46, 0.24), (-0.12, -0.02), (-0.46, -0.28)], 0.11, 0.04, m["ice"], closed=False)
    make_2d_stroke_poly("Cursor", [(0.06, -0.28), (0.50, -0.28)], 0.11, 0.04, m["azure"], closed=False)


def build_icon_compiler(m):
    make_2d_stroke_poly("In1", [(-0.85, 0.32), (-0.34, 0.32)], 0.10, 0.02, m["ink"], closed=False)
    make_2d_stroke_poly("In2", [(-0.85, 0.0), (-0.34, 0.0)], 0.10, 0.02, m["ink"], closed=False)
    make_2d_stroke_poly("In3", [(-0.85, -0.32), (-0.34, -0.32)], 0.10, 0.02, m["ink"], closed=False)
    make_2d_stroke_poly("OutBar", [(0.34, 0.0), (0.85, 0.0)], 0.13, 0.02, m["cobalt"], closed=False)
    prism = [(-0.32, 0.62), (0.36, 0.28), (0.36, -0.28), (-0.32, -0.62)]
    make_2d_poly("PrismBg", prism, 0.03, m["ice"])
    make_2d_poly("PrismBot", [(-0.32, 0.0), (0.36, 0.0), (0.36, -0.28), (-0.32, -0.62)], 0.04, m["azure"])
    make_2d_stroke_poly("PrismOut", prism, 0.10, 0.05, m["ink"], closed=True)


def build_icon_github(m):
    make_2d_stroke_poly("BranchLine", [(-0.42, -0.22), (0.38, 0.16), (0.38, 0.56)], 0.11, 0.02, m["cobalt"], closed=False)
    make_2d_stroke_poly("MainLine", [(-0.42, -0.64), (-0.42, 0.64)], 0.12, 0.03, m["ink"], closed=False)
    for (cx, cy, col) in [(-0.42, 0.64, m["ink"]), (-0.42, -0.64, m["ink"]), (0.38, 0.56, m["cobalt"])]:
        make_2d_circle(f"GOut_{cx}_{cy}", cx, cy, 0.22, 0.04, col)
        make_2d_circle(f"GIn_{cx}_{cy}", cx, cy, 0.09, 0.05, m["paper"])


# =============================================================================
# PART B: SUNLIT ARCHITECTURAL STUDIO PLATES (CYCLES)
# =============================================================================


def make_pbr_mat(name, hex_color, roughness=0.45, metallic=0.0, specular=0.4, coat=0.0, transmission=0.0, ior=1.45):
    mat = bpy.data.materials.new(name=name)
    mat.use_nodes = True
    bsdf = mat.node_tree.nodes.get("Principled BSDF")
    bsdf.inputs["Base Color"].default_value = hex_rgba(hex_color)
    bsdf.inputs["Roughness"].default_value = roughness
    bsdf.inputs["Metallic"].default_value = metallic
    if "Specular" in bsdf.inputs:
        bsdf.inputs["Specular"].default_value = specular
    if "Clearcoat" in bsdf.inputs:
        bsdf.inputs["Clearcoat"].default_value = coat
    if "Transmission" in bsdf.inputs:
        bsdf.inputs["Transmission"].default_value = transmission
    if "IOR" in bsdf.inputs:
        bsdf.inputs["IOR"].default_value = ior
    return mat


def set_crisp_auto_smooth(obj, angle_deg=28.0):
    mesh = obj.data
    for p in mesh.polygons:
        p.use_smooth = True
    if hasattr(mesh, "use_auto_smooth"):
        mesh.use_auto_smooth = True
        mesh.auto_smooth_angle = math.radians(angle_deg)


def add_beveled_box(name, loc, dims, mat, bevel=0.018, rot=(0, 0, 0)):
    sx, sy, sz = dims
    mesh = bpy.data.meshes.new(name)
    obj = bpy.data.objects.new(name, mesh)
    bpy.context.collection.objects.link(obj)
    bm = bmesh.new()
    bmesh.ops.create_cube(bm, size=1.0)
    bmesh.ops.scale(bm, vec=(sx, sy, sz), verts=bm.verts)
    if bevel > 0.0:
        bmesh.ops.bevel(
            bm,
            geom=list(bm.edges),
            offset=min(bevel, min(sx, sy, sz) * 0.22),
            segments=2,
            affect="EDGES",
            clamp_overlap=True,
        )
    bm.normal_update()
    bm.to_mesh(mesh)
    bm.free()
    obj.location = loc
    obj.rotation_euler = rot
    obj.data.materials.append(mat)
    # Keep flat faces razor-crisp!
    for p in obj.data.polygons:
        p.use_smooth = False
    return obj


def add_hex_prism(name, loc, radius, height, mat, bevel=0.016, rot=(0, 0, 0)):
    mesh = bpy.data.meshes.new(name)
    obj = bpy.data.objects.new(name, mesh)
    bpy.context.collection.objects.link(obj)
    bm = bmesh.new()
    bmesh.ops.create_cone(
        bm,
        cap_ends=True,
        cap_tris=False,
        segments=6,
        radius1=radius,
        radius2=radius,
        depth=height,
    )
    if bevel > 0.0:
        bmesh.ops.bevel(
            bm,
            geom=list(bm.edges),
            offset=bevel,
            segments=2,
            affect="EDGES",
            clamp_overlap=True,
        )
    bm.normal_update()
    bm.to_mesh(mesh)
    bm.free()
    obj.location = loc
    obj.rotation_euler = rot
    obj.data.materials.append(mat)
    for p in obj.data.polygons:
        p.use_smooth = False
    return obj


def add_cylinder(name, loc, radius, height, mat, segs=40, rot=(0, 0, 0)):
    mesh = bpy.data.meshes.new(name)
    obj = bpy.data.objects.new(name, mesh)
    bpy.context.collection.objects.link(obj)
    bm = bmesh.new()
    bmesh.ops.create_cone(
        bm,
        cap_ends=True,
        cap_tris=False,
        segments=segs,
        radius1=radius,
        radius2=radius,
        depth=height,
    )
    bmesh.ops.bevel(bm, geom=list(bm.edges), offset=min(radius * 0.14, 0.012), segments=2, affect="EDGES", clamp_overlap=True)
    bm.normal_update()
    bm.to_mesh(mesh)
    bm.free()
    obj.location = loc
    obj.rotation_euler = rot
    obj.data.materials.append(mat)
    set_crisp_auto_smooth(obj, 35.0)
    return obj


def add_sphere(name, loc, radius, mat):
    mesh = bpy.data.meshes.new(name)
    obj = bpy.data.objects.new(name, mesh)
    bpy.context.collection.objects.link(obj)
    bm = bmesh.new()
    bmesh.ops.create_uvsphere(bm, u_segments=36, v_segments=24, radius=radius)
    bm.normal_update()
    bm.to_mesh(mesh)
    bm.free()
    obj.location = loc
    obj.data.materials.append(mat)
    for p in obj.data.polygons:
        p.use_smooth = True
    return obj


def setup_architectural_studio(res_x, res_y, ortho_scale, cam_target=(0, 0, 0.4), samples=80):
    clear_scene()
    scene = bpy.context.scene
    scene.render.engine = "CYCLES"
    scene.cycles.device = "CPU"
    scene.cycles.samples = samples
    scene.cycles.use_adaptive_sampling = True
    scene.cycles.adaptive_threshold = 0.015
    scene.cycles.use_denoising = False
    scene.cycles.max_bounces = 6
    scene.cycles.diffuse_bounces = 3
    scene.cycles.glossy_bounces = 3
    scene.cycles.transmission_bounces = 6
    scene.render.film_transparent = True
    scene.render.resolution_x = res_x
    scene.render.resolution_y = res_y
    scene.render.resolution_percentage = 100
    scene.render.image_settings.file_format = "PNG"
    scene.render.image_settings.color_mode = "RGBA"

    # Filmic prevents blown-out highlights and gives genuine architectural tonal separation
    scene.view_settings.view_transform = "Filmic"
    scene.view_settings.look = "Medium High Contrast"
    scene.view_settings.exposure = -0.15
    scene.view_settings.gamma = 1.0

    world = bpy.data.worlds.new("StudioWorld")
    scene.world = world
    world.use_nodes = True
    nt = world.node_tree
    bg = nt.nodes.get("Background")
    bg.inputs["Color"].default_value = hex_rgba("#D8E2EE")
    bg.inputs["Strength"].default_value = 0.65

    # Shadow-catcher floor at z=0
    bpy.ops.mesh.primitive_plane_add(size=40.0, location=(0.0, 0.0, 0.0))
    floor = bpy.context.active_object
    floor.name = "ShadowCatcherFloor"
    floor.is_shadow_catcher = True
    floor_mat = make_pbr_mat("FloorMat", "#F6F7F9", roughness=0.95)
    floor.data.materials.append(floor_mat)

    # Orthographic isometric architectural camera
    cam_data = bpy.data.cameras.new("IsoCam")
    cam_data.type = "ORTHO"
    cam_data.ortho_scale = ortho_scale
    cam_obj = bpy.data.objects.new("IsoCam", cam_data)
    bpy.context.collection.objects.link(cam_obj)

    cam_dist = 18.0
    az = math.radians(40.0)
    el = math.radians(31.0)
    tx, ty, tz = cam_target
    cx = tx + cam_dist * math.cos(el) * math.cos(az)
    cy = ty - cam_dist * math.cos(el) * math.sin(az)
    cz = tz + cam_dist * math.sin(el)
    cam_obj.location = (cx, cy, cz)
    direction = Vector(cam_target) - cam_obj.location
    cam_obj.rotation_euler = direction.to_track_quat("-Z", "Y").to_euler()
    scene.camera = cam_obj

    # Key architectural sun light (warm daylight raking from upper-left)
    sun_data = bpy.data.lights.new("KeySun", type="SUN")
    sun_data.energy = 3.2
    sun_data.angle = math.radians(5.0)
    sun_data.color = (1.0, 0.985, 0.96)
    sun_obj = bpy.data.objects.new("KeySun", sun_data)
    bpy.context.collection.objects.link(sun_obj)
    sun_obj.rotation_euler = (math.radians(44.0), math.radians(16.0), math.radians(-35.0))

    # Subtle cool fill from right-back so shadowed faces stay clean blue-gray
    fill_data = bpy.data.lights.new("FillArea", type="AREA")
    fill_data.energy = 120.0
    fill_data.size = 7.0
    fill_data.color = (0.78, 0.89, 1.0)
    fill_obj = bpy.data.objects.new("FillArea", fill_data)
    bpy.context.collection.objects.link(fill_obj)
    fill_obj.location = (-7.0, 6.5, 5.0)
    fill_obj.rotation_euler = (Vector((0, 0, 0.4)) - fill_obj.location).to_track_quat("-Z", "Y").to_euler()

    mats = {
        "ceramic_light": make_pbr_mat("CeramicLight", "#DCE3EC", roughness=0.62, specular=0.22),
        "ceramic": make_pbr_mat("MatteCeramic", "#C7D2E0", roughness=0.58, specular=0.25),
        "slate": make_pbr_mat("AnodizedSlate", "#142238", roughness=0.36, metallic=0.20, specular=0.45),
        "slate_mid": make_pbr_mat("SlateMid", "#304360", roughness=0.42, metallic=0.16),
        "cobalt": make_pbr_mat("CobaltEnamel", "#1B68CE", roughness=0.28, coat=0.25, specular=0.45),
        "azure": make_pbr_mat("AzureEnamel", "#399EEB", roughness=0.26, coat=0.22),
        "ice": make_pbr_mat("FrostedIce", "#8CE3FA", roughness=0.24, coat=0.18, specular=0.40),
        "silver": make_pbr_mat("BrushedSilver", "#BAC7D6", roughness=0.28, metallic=0.82),
    }
    return scene, mats


def render_hero_plate(out_path):
    """
    Hero architectural maquette: 4-stage Izel compiler pipeline sculpture
    (Source Prisms -> Effect Handler Gates -> Proof Witness Lock -> Zone Memory Arena)
    """
    scene, m = setup_architectural_studio(1600, 1080, ortho_scale=8.2, cam_target=(0.0, 0.0, 0.55), samples=80)

    # Stepped architectural drafting slab (no coplanar overlap)
    add_beveled_box("PlinthTrim", (0.0, 0.0, 0.04), (6.96, 3.76, 0.08), m["slate"], bevel=0.012)
    add_beveled_box("PlinthBase", (0.0, 0.0, 0.20), (6.80, 3.60, 0.24), m["ceramic_light"], bevel=0.025)

    # Central conduit bus sitting cleanly on top of plinth (z=0.32)
    add_beveled_box("ConduitTrack", (0.0, 0.0, 0.36), (5.80, 0.38, 0.08), m["slate"], bevel=0.010)
    add_beveled_box("ConduitCore", (0.0, 0.0, 0.415), (5.68, 0.12, 0.03), m["azure"], bevel=0.005)

    # --- Station 1 (X=-2.25): Faceted Ice Source Prisms ---
    add_beveled_box("SrcPad", (-2.25, 0.0, 0.40), (1.32, 1.80, 0.16), m["ceramic"], bevel=0.022)
    add_hex_prism("SrcCollar", (-2.25, 0.0, 0.53), 0.44, 0.10, m["slate"], bevel=0.012, rot=(0, 0, math.radians(30)))
    add_hex_prism("SrcPrismMain", (-2.25, 0.0, 1.15), 0.32, 1.14, m["ice"], bevel=0.020, rot=(0, 0, math.radians(30)))
    add_hex_prism("SrcPrismL", (-2.60, 0.50, 0.82), 0.19, 0.68, m["azure"], bevel=0.015)
    add_hex_prism("SrcPrismR", (-1.88, -0.48, 0.75), 0.17, 0.54, m["cobalt"], bevel=0.015)

    # --- Station 2 (X=-0.75): Algebraic Effect Arches + Side Handler Terrace ---
    for dx in (-1.05, -0.45):
        add_beveled_box(f"ArchLegL_{dx}", (dx, -0.58, 0.78), (0.18, 0.20, 0.92), m["cobalt"], bevel=0.015)
        add_beveled_box(f"ArchLegR_{dx}", (dx, 0.58, 0.78), (0.18, 0.20, 0.92), m["cobalt"], bevel=0.015)
        add_beveled_box(f"ArchTop_{dx}", (dx, 0.0, 1.32), (0.18, 1.36, 0.16), m["cobalt"], bevel=0.015)
    add_beveled_box("EffBranchRail", (-0.75, 0.92, 0.36), (0.24, 0.88, 0.08), m["slate_mid"], bevel=0.010)
    add_beveled_box("EffHandlerDock", (-0.75, 1.40, 0.50), (0.86, 0.58, 0.36), m["ceramic"], bevel=0.020)
    add_sphere("EffNode1", (-0.75, 0.0, 0.57), 0.13, m["silver"])
    add_sphere("EffNode2", (-0.75, 1.40, 0.82), 0.14, m["cobalt"])

    # --- Station 3 (X=+0.75): Proof-Carrying Witness Keystone Lock ---
    add_beveled_box("WitBaseL", (0.75, -0.78, 0.54), (1.02, 0.62, 0.44), m["slate"], bevel=0.020)
    add_beveled_box("WitBaseR", (0.75, 0.78, 0.54), (1.02, 0.62, 0.44), m["slate"], bevel=0.020)
    add_beveled_box("WitBridge", (0.75, 0.0, 0.84), (0.90, 2.18, 0.16), m["ceramic"], bevel=0.020)
    add_hex_prism("WitKeystone", (0.75, 0.0, 1.13), 0.38, 0.42, m["cobalt"], bevel=0.020, rot=(0, 0, math.radians(30)))
    add_hex_prism("WitCore", (0.75, 0.0, 1.43), 0.22, 0.18, m["ice"], bevel=0.014, rot=(0, 0, math.radians(30)))
    add_cylinder("WitPin", (0.75, 0.0, 1.62), 0.06, 0.20, m["silver"])

    # --- Station 4 (X=+2.28): Stepped Zone Memory Arena ---
    add_beveled_box("ZoneOuter", (2.28, 0.0, 0.48), (1.56, 2.20, 0.32), m["ceramic"], bevel=0.022)
    add_beveled_box("ZoneMid", (2.28, 0.0, 0.74), (1.22, 1.78, 0.20), m["slate"], bevel=0.018)
    blocks = [
        (2.04, -0.48, 1.01, 0.42, 0.48, 0.34, m["ice"]),
        (2.52, -0.48, 0.97, 0.38, 0.48, 0.26, m["azure"]),
        (2.28, 0.05, 1.09, 0.86, 0.42, 0.50, m["cobalt"]),
        (2.04, 0.54, 0.99, 0.40, 0.36, 0.30, m["ceramic_light"]),
        (2.52, 0.54, 1.05, 0.40, 0.36, 0.42, m["silver"]),
    ]
    for idx, (bx, by, bz, sx, sy, sz, bm_mat) in enumerate(blocks):
        add_beveled_box(f"ZoneBlk_{idx}", (bx, by, bz), (sx, sy, sz), bm_mat, bevel=0.015)

    for cx in (-3.15, 3.15):
        for cy in (-1.55, 1.55):
            add_cylinder(f"CornerPin_{cx}_{cy}", (cx, cy, 0.36), 0.055, 0.08, m["silver"])

    scene.render.filepath = out_path
    bpy.ops.render.render(write_still=True)


def render_plate_effects(out_path):
    """Fig. 01 — Algebraic Effects architectural diorama."""
    scene, m = setup_architectural_studio(960, 680, ortho_scale=5.4, cam_target=(0.0, 0.0, 0.45), samples=72)

    add_beveled_box("BaseTrim", (0.0, 0.0, 0.04), (4.36, 3.36, 0.08), m["slate"], bevel=0.012)
    add_beveled_box("Base", (0.0, 0.0, 0.20), (4.20, 3.20, 0.24), m["ceramic_light"], bevel=0.025)

    # Incoming signal rail (ends cleanly before diamond gate)
    add_beveled_box("InRail", (-1.35, 0.0, 0.40), (1.15, 0.34, 0.16), m["slate"], bevel=0.014)
    add_beveled_box("InStripe", (-1.35, 0.0, 0.495), (1.10, 0.10, 0.03), m["ice"], bevel=0.004)

    # Central diamond effect dispatcher pavilion (no overlap with rails)
    add_beveled_box("GateBase", (-0.25, 0.0, 0.54), (0.82, 0.82, 0.44), m["cobalt"], bevel=0.022, rot=(0, 0, math.radians(45)))
    add_beveled_box("GateCap", (-0.25, 0.0, 0.87), (0.54, 0.54, 0.22), m["ice"], bevel=0.018, rot=(0, 0, math.radians(45)))
    add_cylinder("GatePin", (-0.25, 0.0, 1.08), 0.085, 0.20, m["silver"])

    # Three routed handler channels cleanly separated from the gate (start at X=0.40)
    routes = [
        (0.95, 0.36, 0.62, m["cobalt"]),
        (0.0, 0.22, 0.48, m["slate_mid"]),
        (-0.95, 0.44, 0.72, m["azure"]),
    ]
    for idx, (ry, h, blk_h, col) in enumerate(routes):
        add_beveled_box(f"Branch_{idx}", (0.95, ry, 0.32 + h * 0.5), (1.15, 0.34, h), m["ceramic"], bevel=0.016)
        add_beveled_box(f"Rail_{idx}", (0.95, ry, 0.32 + h + 0.025), (1.08, 0.12, 0.05), col, bevel=0.006)
        add_beveled_box(f"Handler_{idx}", (1.68, ry, 0.32 + blk_h * 0.5), (0.44, 0.50, blk_h), m["slate"], bevel=0.018)
        add_sphere(f"Sig_{idx}", (0.95, ry, 0.32 + h + 0.16), 0.11, col)

    scene.render.filepath = out_path
    bpy.ops.render.render(write_still=True)


def render_plate_witness(out_path):
    """Fig. 02 — Proof-Carrying Witnesses architectural diorama."""
    scene, m = setup_architectural_studio(960, 680, ortho_scale=5.2, cam_target=(0.0, 0.0, 0.65), samples=72)

    add_beveled_box("BaseTrim", (0.0, 0.0, 0.04), (4.36, 2.96, 0.08), m["slate"], bevel=0.012)
    add_beveled_box("Base", (0.0, 0.0, 0.20), (4.20, 2.80, 0.24), m["ceramic_light"], bevel=0.025)

    # Cleanly separated left/right spans + central mortise collar (zero coplanar overlap!)
    add_beveled_box("SpanL", (-1.30, 0.0, 0.60), (1.28, 1.36, 0.56), m["ceramic"], bevel=0.022)
    add_beveled_box("SpanR", (1.30, 0.0, 0.60), (1.28, 1.36, 0.56), m["ceramic"], bevel=0.022)
    add_beveled_box("MortiseCollar", (0.0, 0.0, 0.58), (1.24, 1.56, 0.52), m["slate"], bevel=0.022)

    # Precision interlocking hexagonal witness keystone seated cleanly on collar (z=0.84)
    add_hex_prism("KeyLower", (0.0, 0.0, 1.03), 0.56, 0.38, m["cobalt"], bevel=0.020, rot=(0, 0, math.radians(30)))
    add_hex_prism("KeyUpper", (0.0, 0.0, 1.38), 0.40, 0.32, m["ice"], bevel=0.016, rot=(0, 0, math.radians(30)))
    add_cylinder("KeyPin", (0.0, 0.0, 1.66), 0.10, 0.24, m["silver"])

    for sx in (-1.30, 1.30):
        add_beveled_box(f"Rail_{sx}", (sx, 0.0, 0.92), (0.86, 0.20, 0.08), m["azure"], bevel=0.010)

    scene.render.filepath = out_path
    bpy.ops.render.render(write_still=True)


def render_plate_zones(out_path):
    """Fig. 03 — Zone Memory Arenas architectural diorama."""
    scene, m = setup_architectural_studio(960, 680, ortho_scale=5.2, cam_target=(0.0, 0.0, 0.55), samples=72)

    add_beveled_box("ArenaTrim", (0.0, 0.0, 0.04), (3.96, 3.36, 0.08), m["slate"], bevel=0.012)
    add_beveled_box("ArenaOuter", (0.0, 0.0, 0.22), (3.80, 3.20, 0.28), m["ceramic_light"], bevel=0.025)
    add_beveled_box("ArenaMid", (0.0, 0.0, 0.50), (2.86, 2.36, 0.28), m["ceramic"], bevel=0.022)
    add_beveled_box("ArenaInner", (0.0, 0.0, 0.74), (1.96, 1.56, 0.20), m["slate"], bevel=0.018)

    # Modular allocation blocks seated cleanly on ArenaInner top (z=0.84)
    allocs = [
        (-0.48, -0.35, 1.05, 0.72, 0.52, 0.42, m["ice"]),
        (0.42, -0.35, 1.15, 0.84, 0.52, 0.62, m["cobalt"]),
        (-0.34, 0.35, 1.21, 1.02, 0.52, 0.74, m["azure"]),
        (0.56, 0.35, 1.01, 0.56, 0.52, 0.34, m["silver"]),
    ]
    for idx, (x, y, z, sx, sy, sz, col) in enumerate(allocs):
        add_beveled_box(f"Alloc_{idx}", (x, y, z), (sx, sy, sz), col, bevel=0.016)

    for cx in (-1.62, 1.62):
        for cy in (-1.32, 1.32):
            add_cylinder(f"ZonePost_{cx}_{cy}", (cx, cy, 0.47), 0.075, 0.22, m["cobalt"])

    scene.render.filepath = out_path
    bpy.ops.render.render(write_still=True)


def main():
    args = parse_args()
    os.makedirs(args.out, exist_ok=True)

    if args.mode in ("icons", "all"):
        render_izel_2d_logo(os.path.join(args.out, "izel_icon.png"))
        ui_icons = {
            "icon_effects.png": build_icon_effects,
            "icon_witness.png": build_icon_witness,
            "icon_zones.png": build_icon_zones,
            "icon_book.png": build_icon_book,
            "icon_spec.png": build_icon_spec,
            "icon_examples.png": build_icon_examples,
            "icon_playground.png": build_icon_playground,
            "icon_terminal.png": build_icon_terminal,
            "icon_compiler.png": build_icon_compiler,
            "icon_github.png": build_icon_github,
        }
        for fname, fn in ui_icons.items():
            render_ui_icon(fname, os.path.join(args.out, fname), fn)

    if args.mode in ("plates", "all"):
        render_hero_plate(os.path.join(args.out, "hero_plate.png"))
        render_plate_effects(os.path.join(args.out, "plate_effects.png"))
        render_plate_witness(os.path.join(args.out, "plate_witness.png"))
        render_plate_zones(os.path.join(args.out, "plate_zones.png"))


if __name__ == "__main__":
    main()
