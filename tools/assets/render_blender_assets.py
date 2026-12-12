import bpy
import bmesh
import math
import os
from mathutils import Vector, Euler

OUT_DIR = "/tmp/izel_blender_assets"
os.makedirs(OUT_DIR, exist_ok=True)


def reset_scene():
    bpy.ops.wm.read_factory_settings(use_empty=True)
    scene = bpy.context.scene
    scene.render.engine = "CYCLES"
    scene.cycles.device = "CPU"
    scene.cycles.samples = 64
    scene.cycles.use_adaptive_sampling = True
    scene.cycles.use_denoising = False
    scene.cycles.max_bounces = 8
    scene.cycles.glossy_bounces = 4
    scene.cycles.transmission_bounces = 6
    scene.render.image_settings.file_format = "PNG"
    scene.render.image_settings.color_mode = "RGBA"
    scene.view_settings.view_transform = "Filmic"
    scene.view_settings.look = "Medium High Contrast"
    return scene


def make_material(name, base_color, metallic=0.0, roughness=0.2, transmission=0.0,
                  ior=1.45, emission_color=None, emission_strength=0.0, coat=0.0):
    mat = bpy.data.materials.new(name=name)
    mat.use_nodes = True
    nt = mat.node_tree
    bsdf = nt.nodes.get("Principled BSDF")
    bsdf.inputs["Base Color"].default_value = (*base_color, 1.0)
    bsdf.inputs["Metallic"].default_value = metallic
    bsdf.inputs["Roughness"].default_value = roughness
    bsdf.inputs["Transmission"].default_value = transmission
    bsdf.inputs["IOR"].default_value = ior
    bsdf.inputs["Clearcoat"].default_value = coat
    if emission_color is not None and emission_strength > 0:
        bsdf.inputs["Emission"].default_value = (*emission_color, 1.0)
        bsdf.inputs["Emission Strength"].default_value = emission_strength
    return mat


def add_area_light(name, loc, rot_deg, energy, size, color=(1, 1, 1)):
    ld = bpy.data.lights.new(name=name, type="AREA")
    ld.energy = energy
    ld.size = size
    ld.color = color
    lo = bpy.data.objects.new(name=name, object_data=ld)
    bpy.context.collection.objects.link(lo)
    lo.location = loc
    lo.rotation_euler = tuple(math.radians(a) for a in rot_deg)
    return lo


def add_camera(name, loc, target=(0, 0, 0), lens=50.0, ortho=False, ortho_scale=4.2):
    cd = bpy.data.cameras.new(name=name)
    cd.lens = lens
    if ortho:
        cd.type = "ORTHO"
        cd.ortho_scale = ortho_scale
    co = bpy.data.objects.new(name=name, object_data=cd)
    bpy.context.collection.objects.link(co)
    co.location = loc
    direction = Vector(target) - Vector(loc)
    co.rotation_euler = direction.to_track_quat("-Z", "Y").to_euler()
    bpy.context.scene.camera = co
    return co


def set_world_bg(color=(0.015, 0.025, 0.055), strength=0.6, transparent=False):
    scene = bpy.context.scene
    scene.render.film_transparent = transparent
    world = bpy.data.worlds.new("StudioWorld")
    scene.world = world
    world.use_nodes = True
    bg = world.node_tree.nodes.get("Background")
    bg.inputs["Color"].default_value = (*color, 1.0)
    bg.inputs["Strength"].default_value = strength


def create_crystal_spike(name, length, width, thickness, mat):
    mesh = bpy.data.meshes.new(name)
    bm = bmesh.new()
    # Sculpted 3D faceted crystal spire along +Y
    v_tip = bm.verts.new((0.0, length, 0.0))
    v_base = bm.verts.new((0.0, 0.0, 0.0))
    v_l = bm.verts.new((-width, length * 0.28, 0.0))
    v_r = bm.verts.new((width, length * 0.28, 0.0))
    v_top = bm.verts.new((0.0, length * 0.34, thickness))
    v_bot = bm.verts.new((0.0, length * 0.34, -thickness))

    faces = [
        (v_tip, v_top, v_r),
        (v_tip, v_l, v_top),
        (v_tip, v_r, v_bot),
        (v_tip, v_bot, v_l),
        (v_base, v_r, v_top),
        (v_base, v_top, v_l),
        (v_base, v_bot, v_r),
        (v_base, v_l, v_bot),
    ]
    for f in faces:
        bm.faces.new(f)
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    bm.to_mesh(mesh)
    bm.free()

    obj = bpy.data.objects.new(name, mesh)
    bpy.context.collection.objects.link(obj)
    obj.data.materials.append(mat)
    return obj


def build_izel_emblem(parent=None, scale=1.0):
    root = bpy.data.objects.new("IzelEmblemRoot", None)
    bpy.context.collection.objects.link(root)
    if parent:
        root.parent = parent
    root.scale = (scale, scale, scale)

    mat_ice_bright = make_material(
        "IceBright", (0.36, 0.85, 1.0), metallic=0.12, roughness=0.08,
        transmission=0.55, ior=1.38, emission_color=(0.15, 0.65, 1.0),
        emission_strength=0.45, coat=1.0
    )
    mat_ice_deep = make_material(
        "IceDeep", (0.09, 0.42, 0.88), metallic=0.18, roughness=0.12,
        transmission=0.42, ior=1.42, emission_color=(0.06, 0.35, 0.92),
        emission_strength=0.35, coat=0.9
    )
    mat_bezel = make_material(
        "DarkTitanium", (0.05, 0.08, 0.14), metallic=0.92, roughness=0.22, coat=0.7
    )
    mat_plate = make_material(
        "FrostedPlate", (0.78, 0.93, 1.0), metallic=0.05, roughness=0.18,
        transmission=0.25, emission_color=(0.45, 0.82, 1.0), emission_strength=0.25, coat=0.8
    )
    mat_core = make_material(
        "SapphireCore", (0.15, 0.72, 1.0), metallic=0.1, roughness=0.05,
        transmission=0.3, emission_color=(0.06, 0.52, 0.98), emission_strength=1.15, coat=1.0
    )

    # 6 Primary Crystal Spires
    for i in range(6):
        ang = math.radians(i * 60.0)
        m = mat_ice_bright if i % 2 == 0 else mat_ice_deep
        sp = create_crystal_spike(f"PrimarySpike_{i}", length=1.68, width=0.30, thickness=0.20, mat=m)
        sp.rotation_euler = (0, 0, ang)
        sp.parent = root

    # 6 Secondary Crystal Shards
    for i in range(6):
        ang = math.radians(i * 60.0 + 30.0)
        m = mat_ice_deep if i % 2 == 0 else mat_ice_bright
        sp = create_crystal_spike(f"SecondarySpike_{i}", length=1.05, width=0.21, thickness=0.14, mat=m)
        sp.rotation_euler = (0, 0, ang)
        sp.location = (0, 0, -0.04)
        sp.parent = root

    # Hexagonal Dark Titanium Bezel
    bpy.ops.mesh.primitive_cylinder_add(vertices=6, radius=0.74, depth=0.40, location=(0, 0, 0.05))
    bezel = bpy.context.active_object
    bezel.name = "HexBezel"
    bezel.rotation_euler = (0, 0, math.radians(30))
    bev = bezel.modifiers.new("Bevel", "BEVEL")
    bev.width = 0.045
    bev.segments = 3
    bezel.data.materials.append(mat_bezel)
    bezel.parent = root

    # Frosted Inner Hex Plate
    bpy.ops.mesh.primitive_cylinder_add(vertices=6, radius=0.57, depth=0.44, location=(0, 0, 0.06))
    plate = bpy.context.active_object
    plate.name = "HexPlate"
    plate.rotation_euler = (0, 0, math.radians(30))
    bev2 = plate.modifiers.new("Bevel", "BEVEL")
    bev2.width = 0.03
    bev2.segments = 2
    plate.data.materials.append(mat_plate)
    plate.parent = root

    # Glowing 3D Vertical Diamond Core ("I")
    mesh = bpy.data.meshes.new("CoreDiamond")
    bm = bmesh.new()
    vt = bm.verts.new((0, 0.34, 0.29))
    vb = bm.verts.new((0, -0.34, 0.29))
    vl = bm.verts.new((-0.15, 0, 0.29))
    vr = bm.verts.new((0.15, 0, 0.29))
    vf = bm.verts.new((0, 0, 0.45))
    vk = bm.verts.new((0, 0, 0.20))
    for f in [(vt, vf, vr), (vt, vl, vf), (vb, vr, vf), (vb, vf, vl),
              (vt, vr, vk), (vt, vk, vl), (vb, vk, vr), (vb, vl, vk)]:
        bm.faces.new(f)
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    bm.to_mesh(mesh)
    bm.free()
    core = bpy.data.objects.new("CoreDiamond", mesh)
    bpy.context.collection.objects.link(core)
    core.data.materials.append(mat_core)
    core.parent = root

    return root


# ============================================================
# 1. RENDER 3D IZEL ICON (1024x1024 transparent RGBA)
# ============================================================
scene = reset_scene()
set_world_bg(color=(0.04, 0.08, 0.16), strength=0.9, transparent=True)
emblem = build_izel_emblem(scale=1.0)
emblem.rotation_euler = (math.radians(-14), math.radians(10), 0)

add_area_light("KeyLight", (3.2, 2.8, 4.5), (30, 28, -35), energy=520, size=3.5, color=(0.82, 0.94, 1.0))
add_area_light("RimLightCyan", (-3.5, -2.5, 3.0), (-35, -35, 30), energy=380, size=2.8, color=(0.25, 0.78, 1.0))
add_area_light("RimLightIndigo", (0.0, -3.5, -2.0), (-125, 0, 0), energy=220, size=3.0, color=(0.45, 0.38, 1.0))

add_camera("IconCam", (0.0, -0.15, 5.2), target=(0, 0, 0), lens=55, ortho=True, ortho_scale=3.75)
scene.render.resolution_x = 1024
scene.render.resolution_y = 1024
scene.render.filepath = os.path.join(OUT_DIR, "izel_icon.png")
bpy.ops.render.render(write_still=True)
print("Rendered izel_icon.png")


# ============================================================
# 2. RENDER HERO 3D SCENE (1400x900 studio render)
# ============================================================
scene = reset_scene()
scene.cycles.samples = 56
set_world_bg(color=(0.012, 0.02, 0.045), strength=0.45, transparent=False)

# Dark brushed obsidian studio floor
bpy.ops.mesh.primitive_plane_add(size=24, location=(0, 0, -1.65))
floor = bpy.context.active_object
floor.data.materials.append(make_material("StudioFloor", (0.02, 0.03, 0.06), metallic=0.65, roughness=0.22, coat=0.5))

# Sculpted hexagonal dark titanium plinth
bpy.ops.mesh.primitive_cylinder_add(vertices=6, radius=2.15, depth=0.32, location=(0, 0, -1.49))
plinth = bpy.context.active_object
plinth.modifiers.new("Bevel", "BEVEL").width = 0.04
plinth.data.materials.append(make_material("Plinth", (0.04, 0.06, 0.11), metallic=0.88, roughness=0.24))

# Glowing ring inset on plinth
bpy.ops.mesh.primitive_torus_add(major_radius=1.75, minor_radius=0.025, location=(0, 0, -1.32))
ring0 = bpy.context.active_object
ring0.data.materials.append(make_material("GlowCyan", (0.2, 0.85, 1.0), emission_color=(0.2, 0.82, 1.0), emission_strength=6.0))

# Floating sculpted Izel Emblem centerpiece
hero_emblem = build_izel_emblem(scale=0.82)
hero_emblem.location = (0, 0, 0.42)
hero_emblem.rotation_euler = (math.radians(72), math.radians(-12), math.radians(18))

# 3 Orbital glass & energy rings (Effects, Witnesses, Zones)
ring_specs = [
    (2.15, 0.03, (math.radians(68), math.radians(22), 0), (0.2, 0.78, 1.0), 3.2),
    (2.55, 0.022, (math.radians(-58), math.radians(32), math.radians(15)), (0.2, 0.92, 0.65), 2.6),
    (2.90, 0.02, (math.radians(42), math.radians(-48), math.radians(20)), (0.52, 0.42, 1.0), 2.8),
]
for idx, (maj, minr, rot, col, em) in enumerate(ring_specs):
    bpy.ops.mesh.primitive_torus_add(major_segments=96, minor_segments=24, major_radius=maj, minor_radius=minr, location=(0, 0, 0.35))
    r = bpy.context.active_object
    r.rotation_euler = rot
    r.data.materials.append(make_material(f"Orbit_{idx}", col, metallic=0.2, roughness=0.1, transmission=0.4, emission_color=col, emission_strength=em))

# 3 Floating faceted satellite nodes (Effects, Witnesses, Zones)
satellites = [
    ((-2.35, -0.5, 0.95), (0.2, 0.75, 1.0)),
    ((2.45, -0.35, 1.10), (0.18, 0.92, 0.68)),
    ((0.4, 2.25, 1.45), (0.58, 0.45, 1.0)),
]
for idx, (loc, col) in enumerate(satellites):
    bpy.ops.mesh.primitive_ico_sphere_add(subdivisions=1, radius=0.26, location=loc)
    sat = bpy.context.active_object
    sat.rotation_euler = (0.4 * idx, 0.7 * idx, 0.3)
    sat.data.materials.append(make_material(f"Sat_{idx}", col, metallic=0.15, roughness=0.08, transmission=0.5, emission_color=col, emission_strength=1.8, coat=1.0))

add_area_light("HeroKey", (4.5, -4.2, 5.2), (48, 0, 42), energy=850, size=4.0, color=(0.82, 0.93, 1.0))
add_area_light("HeroRimL", (-5.0, 2.5, 3.5), (62, 0, -115), energy=650, size=3.5, color=(0.25, 0.72, 1.0))
add_area_light("HeroRimR", (3.5, 4.5, 2.8), (68, 0, 140), energy=450, size=3.0, color=(0.55, 0.38, 1.0))

add_camera("HeroCam", (0.3, -9.2, 2.85), target=(0.0, 0.0, 0.15), lens=42)
scene.render.resolution_x = 1400
scene.render.resolution_y = 860
scene.render.filepath = os.path.join(OUT_DIR, "hero_3d.png")
bpy.ops.render.render(write_still=True)
print("Rendered hero_3d.png")


# ============================================================
# 3. RENDER 3 PILLAR 3D ARTWORKS (Effects, Witnesses, Zones)
# ============================================================
def render_pillar(filename, builder_fn):
    sc = reset_scene()
    sc.cycles.samples = 40
    set_world_bg(color=(0.015, 0.025, 0.055), strength=0.6, transparent=True)
    builder_fn()
    add_area_light("PKey", (3.5, -3.5, 4.2), (48, 0, 42), energy=650, size=3.2, color=(0.85, 0.94, 1.0))
    add_area_light("PRim", (-3.8, 2.8, 3.0), (58, 0, -125), energy=420, size=2.6, color=(0.3, 0.75, 1.0))
    add_camera("PCam", (0.0, -5.8, 2.1), target=(0, 0, 0), lens=46)
    sc.render.resolution_x = 640
    sc.render.resolution_y = 480
    sc.render.filepath = os.path.join(OUT_DIR, filename)
    bpy.ops.render.render(write_still=True)
    print(f"Rendered {filename}")


def build_effects():
    m1 = make_material("EffCyan", (0.22, 0.82, 1.0), metallic=0.15, roughness=0.08, transmission=0.55, emission_color=(0.15, 0.72, 1.0), emission_strength=1.4, coat=1.0)
    m2 = make_material("EffIndigo", (0.48, 0.42, 1.0), metallic=0.25, roughness=0.12, transmission=0.4, emission_color=(0.45, 0.35, 1.0), emission_strength=1.2, coat=1.0)
    for i, (rot, m) in enumerate([
        ((math.radians(35), math.radians(25), 0), m1),
        ((math.radians(-40), math.radians(55), math.radians(20)), m2),
        ((math.radians(70), math.radians(-30), math.radians(40)), m1),
    ]):
        bpy.ops.mesh.primitive_torus_add(major_segments=72, minor_segments=24, major_radius=1.05, minor_radius=0.16, location=(0, 0, 0))
        t = bpy.context.active_object
        t.rotation_euler = rot
        t.data.materials.append(m)
    bpy.ops.mesh.primitive_uv_sphere_add(radius=0.38, location=(0, 0, 0))
    s = bpy.context.active_object
    s.data.materials.append(make_material("EffCore", (0.85, 0.96, 1.0), emission_color=(0.35, 0.88, 1.0), emission_strength=3.5))


def build_witness():
    # Faceted emerald-cyan octahedral proof crystal inside brushed titanium wireframe cage
    bpy.ops.mesh.primitive_ico_sphere_add(subdivisions=1, radius=0.95, location=(0, 0, 0))
    crys = bpy.context.active_object
    crys.scale = (0.85, 0.85, 1.35)
    crys.rotation_euler = (math.radians(12), math.radians(-18), math.radians(25))
    crys.data.materials.append(make_material("WitCrystal", (0.16, 0.92, 0.68), metallic=0.12, roughness=0.06, transmission=0.58, emission_color=(0.08, 0.78, 0.56), emission_strength=0.85, coat=1.0))

    bpy.ops.mesh.primitive_cube_add(size=1.85, location=(0, 0, 0))
    cage = bpy.context.active_object
    cage.rotation_euler = (math.radians(22), math.radians(32), math.radians(18))
    wf = cage.modifiers.new("Wire", "WIREFRAME")
    wf.thickness = 0.08
    cage.data.materials.append(make_material("WitCage", (0.12, 0.18, 0.28), metallic=0.95, roughness=0.18, coat=0.9))


def build_zones():
    # Concentric sculpted hexagonal memory arena tiers
    colors = [(0.14, 0.22, 0.36), (0.25, 0.55, 1.0), (0.48, 0.40, 1.0)]
    for i, (rad, z, em) in enumerate([(1.45, -0.55, 0.4), (1.02, 0.0, 1.2), (0.58, 0.55, 2.6)]):
        bpy.ops.mesh.primitive_cylinder_add(vertices=6, radius=rad, depth=0.22, location=(0, 0, z))
        hex_tier = bpy.context.active_object
        hex_tier.modifiers.new("Bevel", "BEVEL").width = 0.03
        hex_tier.rotation_euler = (0, 0, math.radians(30 + i * 15))
        hex_tier.data.materials.append(make_material(f"ZoneTier_{i}", colors[i], metallic=0.55 if i == 0 else 0.18, roughness=0.14, transmission=0.35 if i > 0 else 0.0, emission_color=colors[i], emission_strength=em, coat=0.9))


render_pillar("pillar_effects.png", build_effects)
render_pillar("pillar_witness.png", build_witness)
render_pillar("pillar_zones.png", build_zones)
print("All Blender 3D assets rendered successfully!")
