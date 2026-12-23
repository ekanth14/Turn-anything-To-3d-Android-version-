#!/usr/bin/env python3
"""Build an organized, editable Blender 4.x/5.x scene (.blend, .glb, .obj) from
`scan-cli` outputs (`room.json`, `scan_room.glb`, optional `photos/`).

Usage (headless):
    blender --background --python blender/build_blend.py -- \\
        --room data/demos/sample-studio/room.json \\
        --scan data/scans/sample-studio/scan_room.glb \\
        --photos data/captures-in/sample-studio/photos \\
        --out data/exports/sample-studio.blend \\
        --glb data/exports/sample-studio_editable.glb \\
        --obj data/exports/sample-studio_editable.obj
"""

import argparse
import json
import math
import os
import sys

import bpy
import bmesh
from mathutils import Matrix, Vector


def y_up_to_z_up(p):
    """Right-handed meters Y-up -> Blender right-handed meters Z-up."""
    return Vector((float(p[0]), -float(p[2]), float(p[1])))


def parse_args():
    argv = sys.argv
    if "--" in argv:
        argv = argv[argv.index("--") + 1 :]
    else:
        argv = []
    ap = argparse.ArgumentParser(description="Build editable Blender room project")
    ap.add_argument("--room", required=True, help="Path to aligned room.json from scan-cli")
    ap.add_argument("--scan", default=None, help="Path to raw photo-colored scan_room.glb")
    ap.add_argument("--photos", default=None, help="Optional directory containing source JPEGs")
    ap.add_argument("--out", required=True, help="Output .blend path")
    ap.add_argument("--glb", default=None, help="Optional editable multi-object .glb output")
    ap.add_argument("--obj", default=None, help="Optional editable .obj output")
    ap.add_argument("--apply-booleans", action="store_true", help="Apply door/window Boolean modifiers")
    return ap.parse_args(argv)


def clear_scene():
    bpy.ops.wm.read_factory_settings(use_empty=True)
    scene = bpy.context.scene
    scene.unit_settings.system = "METRIC"
    scene.unit_settings.scale_length = 1.0
    return scene


def make_collection(scene, name):
    col = bpy.data.collections.new(name)
    scene.collection.children.link(col)
    return col


def link_only_to(obj, col):
    for c in list(obj.users_collection):
        c.objects.unlink(obj)
    col.objects.link(obj)


def make_pbr_material(name, rgba, roughness=0.75, metallic=0.0):
    existing = bpy.data.materials.get(name)
    if existing is not None:
        return existing
    mat = bpy.data.materials.new(name=name)
    mat.use_nodes = True
    bsdf = mat.node_tree.nodes.get("Principled BSDF")
    if bsdf is not None:
        bsdf.inputs["Base Color"].default_value = rgba
        if "Roughness" in bsdf.inputs:
            bsdf.inputs["Roughness"].default_value = roughness
        if "Metallic" in bsdf.inputs:
            bsdf.inputs["Metallic"].default_value = metallic
    return mat


def attach_vertex_color_material(obj, name="Mat_Reference_Scan"):
    if not obj.data or not getattr(obj.data, "color_attributes", None):
        return
    if len(obj.data.color_attributes) == 0:
        return
    attr_name = obj.data.color_attributes[0].name
    mat = bpy.data.materials.new(name=f"{name}_{obj.name}")
    mat.use_nodes = True
    nodes = mat.node_tree.nodes
    links = mat.node_tree.links
    bsdf = nodes.get("Principled BSDF")
    vcol = nodes.new(type="ShaderNodeVertexColor")
    vcol.layer_name = attr_name
    if bsdf is not None:
        links.new(vcol.outputs["Color"], bsdf.inputs["Base Color"])
        if "Roughness" in bsdf.inputs:
            bsdf.inputs["Roughness"].default_value = 0.85
    obj.data.materials.clear()
    obj.data.materials.append(mat)


def add_box_uv(bm, scale=1.0):
    uv_layer = bm.loops.layers.uv.verify()
    for face in bm.faces:
        n = face.normal
        ax, ay, az = abs(n.x), abs(n.y), abs(n.z)
        for loop in face.loops:
            co = loop.vert.co
            if az >= ax and az >= ay:
                loop[uv_layer].uv = (co.x * scale, co.y * scale)
            elif ax >= ay:
                loop[uv_layer].uv = (co.y * scale, co.z * scale)
            else:
                loop[uv_layer].uv = (co.x * scale, co.z * scale)


def create_polygon_slab(name, polygon_xz, z0, z1, material, col):
    bm = bmesh.new()
    bottom = [bm.verts.new(y_up_to_z_up([x, z0, z])) for x, z in polygon_xz]
    top = [bm.verts.new(y_up_to_z_up([x, z1, z])) for x, z in polygon_xz]
    if len(bottom) >= 3:
        bm.faces.new(bottom[::-1])
        bm.faces.new(top)
        n = len(bottom)
        for i in range(n):
            j = (i + 1) % n
            bm.faces.new([bottom[i], bottom[j], top[j], top[i]])
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    add_box_uv(bm, 0.5)
    mesh = bpy.data.meshes.new(name)
    bm.to_mesh(mesh)
    bm.free()
    obj = bpy.data.objects.new(name, mesh)
    obj.data.materials.append(material)
    link_only_to(obj, col)
    return obj


def create_box_mesh(name, center_zup, size_xyz, rot_z, material, col, origin_bottom=False):
    bm = bmesh.new()
    bmesh.ops.create_cube(bm, size=1.0)
    sx, sy, sz = size_xyz
    for v in bm.verts:
        v.co.x *= sx
        v.co.y *= sy
        v.co.z *= sz
        if origin_bottom:
            v.co.z += sz * 0.5
    add_box_uv(bm, 1.0)
    mesh = bpy.data.meshes.new(name)
    bm.to_mesh(mesh)
    bm.free()
    obj = bpy.data.objects.new(name, mesh)
    obj.location = (center_zup.x, center_zup.y, center_zup.z - (sz * 0.5 if origin_bottom else 0.0))
    obj.rotation_euler = (0.0, 0.0, rot_z)
    obj.data.materials.append(material)
    link_only_to(obj, col)
    return obj


def build_wall_with_openings(wall, mat_wall, col, cutters_col, apply_booleans):
    idx = wall["index"]
    length = float(wall["length"])
    height = float(wall["height"])
    thickness = float(wall.get("thickness", 0.12))
    origin = y_up_to_z_up(wall["origin"])
    u = y_up_to_z_up(wall["u"]).normalized()
    n = y_up_to_z_up(wall["n"]).normalized()
    up = Vector((0.0, 0.0, 1.0))

    # Build wall slab in wall-local coords (u along X, n along Y outward, up along Z)
    bm = bmesh.new()
    bmesh.ops.create_cube(bm, size=1.0)
    for v in bm.verts:
        v.co.x = (v.co.x + 0.5) * length
        v.co.y = (v.co.y - 0.5) * thickness  # sits behind interior face
        v.co.z = (v.co.z + 0.5) * height
    add_box_uv(bm, 0.5)
    mesh = bpy.data.meshes.new(f"Wall_{idx}")
    bm.to_mesh(mesh)
    bm.free()

    wall_obj = bpy.data.objects.new(f"Wall_{idx}", mesh)
    basis = Matrix((u, n, up)).transposed().to_4x4()
    basis.translation = origin
    wall_obj.matrix_world = basis
    wall_obj.data.materials.append(mat_wall)
    link_only_to(wall_obj, col)

    for oi, op in enumerate(wall.get("openings", [])):
        u0, u1 = float(op["u0"]), float(op["u1"])
        v0, v1 = float(op["v0"]), float(op["v1"])
        cw = max(0.05, u1 - u0)
        ch = max(0.05, v1 - v0)
        cd = thickness + 0.12
        bm_c = bmesh.new()
        bmesh.ops.create_cube(bm_c, size=1.0)
        for v in bm_c.verts:
            v.co.x = (u0 + u1) * 0.5 + v.co.x * cw
            v.co.y = -thickness * 0.5 + v.co.y * cd
            v.co.z = (v0 + v1) * 0.5 + v.co.z * ch
        c_mesh = bpy.data.meshes.new(f"Cutter_Wall_{idx}_{op['kind']}_{oi}")
        bm_c.to_mesh(c_mesh)
        bm_c.free()
        cutter = bpy.data.objects.new(f"Cutter_Wall_{idx}_{op['kind']}_{oi}", c_mesh)
        cutter.matrix_world = basis
        cutter.display_type = "WIRE"
        cutter.hide_render = True
        link_only_to(cutter, cutters_col)

        mod = wall_obj.modifiers.new(name=f"Cut_{op['kind']}_{oi}", type="BOOLEAN")
        mod.operation = "DIFFERENCE"
        mod.solver = "EXACT"
        mod.object = cutter

        if apply_booleans:
            bpy.context.view_layer.objects.active = wall_obj
            bpy.ops.object.modifier_apply(modifier=mod.name)
            bpy.data.objects.remove(cutter, do_unlink=True)

    return wall_obj


def import_reference_scan(scan_path, col):
    if not scan_path or not os.path.exists(scan_path):
        return []
    before = set(bpy.data.objects)
    ext = os.path.splitext(scan_path)[1].lower()
    if ext in (".glb", ".gltf"):
        bpy.ops.import_scene.gltf(filepath=scan_path)
    elif ext == ".ply":
        bpy.ops.wm.ply_import(filepath=scan_path)
    imported = [o for o in bpy.data.objects if o not in before]
    for obj in imported:
        link_only_to(obj, col)
        if obj.type == "MESH":
            attach_vertex_color_material(obj)
            obj.hide_select = True
    return imported


def add_cameras(room, photos_dir, col):
    for i, ph in enumerate(room.get("photos", [])):
        cam_data = bpy.data.cameras.new(f"Cam_{i:04d}")
        fov_y_rad = math.radians(float(ph.get("fovY", 55.0)))
        cam_data.lens_unit = "FOV"
        cam_data.angle = fov_y_rad
        cam_data.sensor_fit = "VERTICAL"

        pos = y_up_to_z_up(ph["position"])
        fwd = y_up_to_z_up(ph["forward"]).normalized()
        up = y_up_to_z_up(ph["up"]).normalized()
        right = fwd.cross(up).normalized()
        up = right.cross(fwd).normalized()
        # Blender camera looks down -Z, +Y up, +X right
        rot = Matrix((right, up, -fwd)).transposed().to_4x4()
        rot.translation = pos

        cam_obj = bpy.data.objects.new(f"Cam_{i:04d}", cam_data)
        cam_obj.matrix_world = rot
        link_only_to(cam_obj, col)

        if photos_dir:
            rel = os.path.basename(ph["file"])
            img_path = os.path.join(photos_dir, rel)
            if not os.path.exists(img_path):
                img_path = os.path.join(os.path.dirname(photos_dir), ph["file"])
            if os.path.exists(img_path):
                img = bpy.data.images.load(img_path, check_existing=True)
                cam_data.show_background_images = True
                bg = cam_data.background_images.new()
                bg.image = img
                bg.alpha = 0.65


def main():
    args = parse_args()
    with open(args.room, "r", encoding="utf-8") as f:
        room = json.load(f)

    scene = clear_scene()
    col_scan = make_collection(scene, "01_Reference_Scan")
    col_arch = make_collection(scene, "02_Architecture")
    col_cut = make_collection(scene, "02_Cutters")
    col_furn = make_collection(scene, "03_Furniture")
    col_cams = make_collection(scene, "04_Cameras")
    col_cut.hide_viewport = True
    col_cut.hide_render = True

    mat_floor = make_pbr_material("Mat_Floor", (0.42, 0.34, 0.25, 1.0), roughness=0.65)
    mat_ceil = make_pbr_material("Mat_Ceiling", (0.91, 0.92, 0.93, 1.0), roughness=0.92)
    mat_wall = make_pbr_material("Mat_Wall", (0.85, 0.87, 0.89, 1.0), roughness=0.88)
    mat_furn = {
        "desk": make_pbr_material("Mat_Furniture_Desk", (0.36, 0.26, 0.18, 1.0), roughness=0.55),
        "chair": make_pbr_material("Mat_Furniture_Chair", (0.14, 0.20, 0.27, 1.0), roughness=0.65),
        "storage": make_pbr_material("Mat_Furniture_Storage", (0.30, 0.34, 0.39, 1.0), roughness=0.70),
    }

    poly = room.get("polygon") or [[-2.0, -1.5], [2.0, -1.5], [2.0, 1.5], [-2.0, 1.5]]
    ceil_h = float(room.get("ceilingHeight", 2.7))

    create_polygon_slab("Floor", poly, -0.06, 0.0, mat_floor, col_arch)
    create_polygon_slab("Ceiling", poly, ceil_h, ceil_h + 0.06, mat_ceil, col_arch)

    for wall in room.get("walls", []):
        build_wall_with_openings(wall, mat_wall, col_arch, col_cut, args.apply_booleans)

    for obj_def in room.get("objects", []):
        name = f"Furniture_{obj_def['name']}"
        cat = obj_def.get("category", "storage")
        mat = mat_furn.get(cat, mat_furn["storage"])
        center = y_up_to_z_up(obj_def["center"])
        sx, sy_h, sz_d = obj_def["size"]
        # Map Y-up (width X, height Y, depth Z) -> Blender Z-up (X, Z, Y)
        create_box_mesh(
            name,
            center,
            (float(sx), float(sz_d), float(sy_h)),
            float(obj_def.get("rotY", 0.0)),
            mat,
            col_furn,
            origin_bottom=True,
        )

    import_reference_scan(args.scan, col_scan)
    add_cameras(room, args.photos, col_cams)

    # Add simple studio sun + world ambient light so viewport shading reads clearly
    world = bpy.data.worlds.new("StudioWorld")
    scene.world = world
    world.use_nodes = True
    bg_node = world.node_tree.nodes.get("Background")
    if bg_node is not None:
        bg_node.inputs["Color"].default_value = (0.16, 0.19, 0.23, 1.0)
        bg_node.inputs["Strength"].default_value = 0.8

    sun_data = bpy.data.lights.new("Sun_Key", type="SUN")
    sun_data.energy = 2.5
    sun_obj = bpy.data.objects.new("Sun_Key", sun_data)
    sun_obj.location = (4.0, -4.0, 6.0)
    sun_obj.rotation_euler = (math.radians(42.0), math.radians(15.0), math.radians(35.0))
    link_only_to(sun_obj, col_cams)

    os.makedirs(os.path.dirname(os.path.abspath(args.out)), exist_ok=True)
    try:
        bpy.ops.file.pack_all()
    except Exception:
        pass
    bpy.ops.wm.save_as_mainfile(filepath=os.path.abspath(args.out))
    print(f"Saved Blender project: {args.out}")

    # Export editable architecture & furniture (excluding raw scan and cutters)
    bpy.ops.object.select_all(action="DESELECT")
    for col in (col_arch, col_furn):
        for obj in col.objects:
            if obj.type == "MESH":
                obj.select_set(True)

    if args.glb:
        os.makedirs(os.path.dirname(os.path.abspath(args.glb)), exist_ok=True)
        bpy.ops.export_scene.gltf(
            filepath=os.path.abspath(args.glb),
            export_format="GLB",
            use_selection=True,
            export_apply=True,
            export_yup=True,
        )
        print(f"Exported editable GLB: {args.glb}")

    if args.obj:
        os.makedirs(os.path.dirname(os.path.abspath(args.obj)), exist_ok=True)
        bpy.ops.wm.obj_export(
            filepath=os.path.abspath(args.obj),
            export_selected_objects=True,
            apply_modifiers=True,
        )
        print(f"Exported editable OBJ: {args.obj}")


if __name__ == "__main__":
    main()
