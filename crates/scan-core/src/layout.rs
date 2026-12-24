//! Room layout extraction (ARCore planes + optional mesh) and unbatched editable
//! architectural mesh generation with clean rectangular doorway/window cutouts.

use crate::math::{col_major_to_mat4, fov_and_aspect_upright};
use crate::models::{
    MeshData, NamedMesh, ObjectJson, OpeningJson, PhotoPoseJson, PhotoRecord, PlaneRecord,
    RoomJson, StructureElement, StructureJson, WallJson,
};
use crate::tsdf::compute_vertex_normals;
use crate::{Result, ScanError};
use glam::{Mat4, Vec3, Vec4};
use std::fs;
use std::path::Path;

fn transform_pt(m: &Mat4, p: [f32; 3]) -> [f32; 3] {
    (*m * Vec4::new(p[0], p[1], p[2], 1.0)).truncate().to_array()
}

fn transform_dir(m: &Mat4, d: [f32; 3]) -> [f32; 3] {
    (*m * Vec4::new(d[0], d[1], d[2], 0.0))
        .truncate()
        .normalize_or_zero()
        .to_array()
}

/// Synthesizes a `StructureJson` from Android ARCore `planes.json` if `structure.json` is absent.
fn structure_from_planes(planes: &[PlaneRecord], mesh: Option<&MeshData>) -> StructureJson {
    let mut s = StructureJson {
        provenance: Some("Synthesized from ARCore planes and optional TSDF mesh".to_string()),
        ..StructureJson::default()
    };
    let mut max_y = 2.7_f32;
    if let Some(m) = mesh {
        for p in &m.positions {
            if p[1].is_finite() && p[1] > max_y {
                max_y = p[1];
            }
        }
    }
    for (idx, pl) in planes.iter().enumerate() {
        let cat = pl.plane_type.as_str();
        if cat.contains("HORIZONTAL_UPWARD") {
            s.floors.push(StructureElement {
                identifier: format!("floor-{idx}"),
                category: "floor".to_string(),
                confidence: "high".to_string(),
                dimensions: [pl.extent_x.max(0.5), pl.extent_z.max(0.5), 0.0],
                transform: pl.transform,
                parent_identifier: None,
                polygon_corners: pl
                    .polygon
                    .iter()
                    .map(|p| [p[0], 0.0, p[1]])
                    .collect(),
            });
        } else if cat.contains("VERTICAL") {
            let h = pl.extent_z.max(max_y).max(2.0);
            s.walls.push(StructureElement {
                identifier: format!("wall-{idx}"),
                category: "wall".to_string(),
                confidence: "medium".to_string(),
                dimensions: [pl.extent_x.max(0.5), h, 0.0],
                transform: pl.transform,
                parent_identifier: None,
                polygon_corners: Vec::new(),
            });
        }
    }
    s
}

/// Extracts `StructureJson` and X/Z-aligned, floor-zero `RoomJson` from a capture bundle.
pub fn extract_room_from_bundle(
    bundle_dir: &Path,
    mesh: Option<&MeshData>,
) -> Result<(StructureJson, RoomJson)> {
    let struct_path = bundle_dir.join("structure.json");
    let room0_path = bundle_dir.join("rooms/room-0.json");
    let planes_path = bundle_dir.join("planes.json");

    let structure: StructureJson = if struct_path.exists() {
        serde_json::from_str(&fs::read_to_string(&struct_path)?)
            .map_err(|e| ScanError::Serialization(format!("structure.json: {e}")))?
    } else if room0_path.exists() {
        serde_json::from_str(&fs::read_to_string(&room0_path)?)
            .map_err(|e| ScanError::Serialization(format!("rooms/room-0.json: {e}")))?
    } else if planes_path.exists() {
        let planes: Vec<PlaneRecord> = serde_json::from_str(&fs::read_to_string(&planes_path)?)
            .map_err(|e| ScanError::Serialization(format!("planes.json: {e}")))?;
        structure_from_planes(&planes, mesh)
    } else {
        return Err(ScanError::InvalidInput(
            "bundle missing structure.json, rooms/room-0.json, and planes.json".to_string(),
        ));
    };

    if structure.walls.is_empty() {
        return Err(ScanError::InvalidInput("no walls found in bundle layout".to_string()));
    }

    // 1. Floor height
    let floor_y = if let Some(fl) = structure.floors.first() {
        col_major_to_mat4(&fl.transform).w_axis.y
    } else {
        structure
            .walls
            .iter()
            .map(|w| col_major_to_mat4(&w.transform).w_axis.y - w.dimensions[1] * 0.5)
            .fold(f32::INFINITY, f32::min)
    };

    // 2. Dominant wall orientation folded mod 90 degrees
    let mut sx = 0.0_f32;
    let mut sy = 0.0_f32;
    for w in &structure.walls {
        let m = col_major_to_mat4(&w.transform);
        let x_axis = m.x_axis.truncate();
        let ang = x_axis.z.atan2(x_axis.x) * 4.0;
        let len = w.dimensions[0].max(0.1);
        sx += ang.cos() * len;
        sy += ang.sin() * len;
    }
    let theta = sy.atan2(sx) * 0.25;
    let rot_y = Mat4::from_rotation_y(-theta);

    // 3. Center X/Z and place floor at y = 0
    let mut min_x = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut min_z = f32::INFINITY;
    let mut max_z = f32::NEG_INFINITY;
    for w in &structure.walls {
        let m = col_major_to_mat4(&w.transform);
        let ctr = m.w_axis.truncate();
        let ux = m.x_axis.truncate();
        let hw = w.dimensions[0] * 0.5;
        for sgn in [-1.0_f32, 1.0_f32] {
            let e = transform_pt(&rot_y, (ctr + ux * (sgn * hw)).to_array());
            min_x = min_x.min(e[0]);
            max_x = max_x.max(e[0]);
            min_z = min_z.min(e[2]);
            max_z = max_z.max(e[2]);
        }
    }
    let cx = (min_x + max_x) * 0.5;
    let cz = (min_z + max_z) * 0.5;
    let trans = Mat4::from_translation(Vec3::new(-cx, -floor_y, -cz));
    let w2r = trans * rot_y;

    // 4. Floor polygon (CCW in X/-Z seen from above)
    let mut polygon: Vec<[f32; 2]> = structure
        .floors
        .first()
        .filter(|fl| fl.polygon_corners.len() >= 3)
        .map(|fl| {
            let fm = col_major_to_mat4(&fl.transform);
            fl.polygon_corners
                .iter()
                .map(|&p| {
                    let wp = transform_pt(&fm, p);
                    let rp = transform_pt(&w2r, wp);
                    [rp[0], rp[2]]
                })
                .collect()
        })
        .unwrap_or_else(|| {
            vec![
                [min_x - cx, min_z - cz],
                [max_x - cx, min_z - cz],
                [max_x - cx, max_z - cz],
                [min_x - cx, max_z - cz],
            ]
        });
    let signed_area: f32 = (0..polygon.len())
        .map(|i| {
            let p0 = polygon.get(i).copied().unwrap_or([0.0; 2]);
            let p1 = polygon.get((i + 1) % polygon.len()).copied().unwrap_or([0.0; 2]);
            p0[0] * (-p1[1]) - p1[0] * (-p0[1])
        })
        .sum();
    if signed_area < 0.0 {
        polygon.reverse();
    }

    // 5. Room centroid for inward normal test
    let w_count = structure.walls.len() as f32;
    let centroid = structure.walls.iter().fold(Vec3::ZERO, |acc, w| {
        let p = transform_pt(&w2r, col_major_to_mat4(&w.transform).w_axis.truncate().to_array());
        acc + Vec3::from_array(p)
    }) / w_count;

    let mut ceiling_height = 2.7_f32;
    let mut walls_out = Vec::with_capacity(structure.walls.len());
    for (idx, w) in structure.walls.iter().enumerate() {
        let m = col_major_to_mat4(&w.transform);
        let ctr = Vec3::from_array(transform_pt(&w2r, m.w_axis.truncate().to_array()));
        let mut u = Vec3::from_array(transform_dir(&w2r, m.x_axis.truncate().to_array()));
        let mut n = Vec3::from_array(transform_dir(&w2r, m.z_axis.truncate().to_array()));
        let to_center = Vec3::new(centroid.x - ctr.x, 0.0, centroid.z - ctr.z);
        if n.dot(to_center) < 0.0 {
            n = -n;
            u = -u;
        }
        let len = w.dimensions[0].max(0.1);
        let h = w.dimensions[1].max(1.5);
        ceiling_height = ceiling_height.max(h);
        let origin = Vec3::new(ctr.x, 0.0, ctr.z) - u * (len * 0.5);
        let a = [origin.x, origin.z];
        let b_pt = origin + u * len;
        let b = [b_pt.x, b_pt.z];

        // Attach child openings (doors, windows, openings)
        let mut openings = Vec::new();
        for (kind, list) in [
            ("door", &structure.doors),
            ("window", &structure.windows),
            ("opening", &structure.openings),
        ] {
            for op in list {
                if op.parent_identifier.as_deref() != Some(w.identifier.as_str()) {
                    continue;
                }
                let oc = Vec3::from_array(transform_pt(
                    &w2r,
                    col_major_to_mat4(&op.transform).w_axis.truncate().to_array(),
                ));
                let rel = oc - origin;
                let u_mid = rel.dot(u);
                let hw = op.dimensions[0] * 0.5;
                let hh = op.dimensions[1] * 0.5;
                let mut v0 = (oc.y - hh).max(0.0);
                if (kind == "door" || kind == "opening") && v0 < 0.06 {
                    v0 = 0.0;
                }
                let v1 = (oc.y + hh).min(h);
                openings.push(OpeningJson {
                    kind: kind.to_string(),
                    u0: (u_mid - hw).max(0.05),
                    u1: (u_mid + hw).min(len - 0.05),
                    v0,
                    v1,
                });
            }
        }
        openings.sort_by(|x, y| x.u0.total_cmp(&y.u0));

        walls_out.push(WallJson {
            index: idx,
            a,
            b,
            height: h,
            thickness: 0.12,
            origin: origin.to_array(),
            u: u.to_array(),
            n: n.to_array(),
            length: len,
            openings,
        });
    }

    // 6. Objects
    let objects: Vec<ObjectJson> = structure
        .objects
        .iter()
        .enumerate()
        .map(|(i, o)| {
            let m = col_major_to_mat4(&o.transform);
            let ctr = transform_pt(&w2r, m.w_axis.truncate().to_array());
            let fwd = transform_dir(&w2r, m.z_axis.truncate().to_array());
            let yaw = fwd[0].atan2(fwd[2]);
            let title = if o.category.is_empty() {
                "Object".to_string()
            } else {
                let mut chars = o.category.chars();
                match chars.next() {
                    Some(c) => c.to_uppercase().collect::<String>() + chars.as_str(),
                    None => "Object".to_string(),
                }
            };
            ObjectJson {
                name: format!("{title}_{i}"),
                category: o.category.clone(),
                center: ctr,
                size: o.dimensions,
                rot_y: yaw,
            }
        })
        .collect();

    // 7. Posed reference cameras
    let mut photos = Vec::new();
    let photos_path = bundle_dir.join("photos/photos.json");
    if photos_path.exists() {
        let recs: Vec<PhotoRecord> = serde_json::from_str(&fs::read_to_string(&photos_path)?)
            .map_err(|e| ScanError::Serialization(format!("photos.json: {e}")))?;
        for ph in recs {
            let m = col_major_to_mat4(&ph.transform);
            let pos = transform_pt(&w2r, m.w_axis.truncate().to_array());
            // ARCore camera looks down -Z, raw landscape right (+X) is upright down
            let fwd = transform_dir(&w2r, (-m.z_axis.truncate()).to_array());
            let up = transform_dir(&w2r, (-m.x_axis.truncate()).to_array());
            let (fov_y, aspect) = fov_and_aspect_upright(&ph.intrinsics, ph.width, ph.height);
            photos.push(PhotoPoseJson {
                file: ph.file,
                position: pos,
                forward: fwd,
                up,
                fov_y,
                aspect,
            });
        }
    }

    let room_name = bundle_dir
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("Captured Room")
        .to_string();

    Ok((
        structure,
        RoomJson {
            name: room_name,
            world_to_room: w2r.to_cols_array(),
            floor_y,
            ceiling_height,
            polygon,
            walls: walls_out,
            objects,
            photos,
        },
    ))
}

fn push_box(mesh: &mut MeshData, center: Vec3, u: Vec3, v: Vec3, n: Vec3, half: Vec3) {
    let base = mesh.positions.len() as u32;
    let corners = [
        center - u * half.x - v * half.y - n * half.z, // 0
        center + u * half.x - v * half.y - n * half.z, // 1
        center + u * half.x + v * half.y - n * half.z, // 2
        center - u * half.x + v * half.y - n * half.z, // 3
        center - u * half.x - v * half.y + n * half.z, // 4
        center + u * half.x - v * half.y + n * half.z, // 5
        center + u * half.x + v * half.y + n * half.z, // 6
        center - u * half.x + v * half.y + n * half.z, // 7
    ];
    for c in corners {
        mesh.positions.push(c.to_array());
        mesh.uvs.push([c.x * 0.5 + c.z * 0.5, c.y * 0.5]);
        mesh.coverage.push(1.0);
        mesh.colors.push([225, 228, 232]);
        mesh.in_room.push(1);
    }
    let tris = [
        [4, 5, 6], [4, 6, 7], // +n interior face
        [1, 0, 3], [1, 3, 2], // -n exterior face
        [0, 4, 7], [0, 7, 3], // -u left
        [5, 1, 2], [5, 2, 6], // +u right
        [7, 6, 2], [7, 2, 3], // +v top
        [0, 1, 5], [0, 5, 4], // -v bottom
    ];
    for t in tris {
        mesh.faces.push([base + t[0], base + t[1], base + t[2]]);
        mesh.face_classes.push(1);
    }
}

/// Builds clean, unbatched, named Blender-editable meshes with manifold door/window cutouts.
pub fn build_editable_architecture(room: &RoomJson) -> Result<Vec<NamedMesh>> {
    let mut out = Vec::new();
    let poly = &room.polygon;
    if poly.len() < 3 {
        return Err(ScanError::InvalidInput("floor polygon requires >= 3 corners".to_string()));
    }

    // Floor & Ceiling slabs
    let (min_x, max_x, min_z, max_z) = poly.iter().fold(
        (f32::INFINITY, f32::NEG_INFINITY, f32::INFINITY, f32::NEG_INFINITY),
        |(ax, bx, az, bz), p| (ax.min(p[0]), bx.max(p[0]), az.min(p[1]), bz.max(p[1])),
    );
    let sx = (max_x - min_x).max(0.5);
    let sz = (max_z - min_z).max(0.5);
    let cx = (min_x + max_x) * 0.5;
    let cz = (min_z + max_z) * 0.5;

    let mut floor_m = MeshData::default();
    push_box(
        &mut floor_m,
        Vec3::new(cx, -0.03, cz),
        Vec3::X,
        Vec3::Y,
        Vec3::Z,
        Vec3::new(sx * 0.5, 0.03, sz * 0.5),
    );
    floor_m.normals = compute_vertex_normals(&floor_m.positions, &floor_m.faces);
    floor_m.face_classes.fill(2);
    out.push(NamedMesh {
        name: "Floor".to_string(),
        collection: "02_Architecture".to_string(),
        mesh: floor_m,
        base_color: [0.42, 0.34, 0.25, 1.0],
        metallic: 0.0,
        roughness: 0.65,
    });

    let mut ceil_m = MeshData::default();
    push_box(
        &mut ceil_m,
        Vec3::new(cx, room.ceiling_height + 0.03, cz),
        Vec3::X,
        Vec3::Y,
        Vec3::Z,
        Vec3::new(sx * 0.5, 0.03, sz * 0.5),
    );
    ceil_m.normals = compute_vertex_normals(&ceil_m.positions, &ceil_m.faces);
    ceil_m.face_classes.fill(3);
    out.push(NamedMesh {
        name: "Ceiling".to_string(),
        collection: "02_Architecture".to_string(),
        mesh: ceil_m,
        base_color: [0.91, 0.92, 0.93, 1.0],
        metallic: 0.0,
        roughness: 0.92,
    });

    // Walls split cleanly into vertical strips around rectangular openings (no overlaps)
    for w in &room.walls {
        let mut wm = MeshData::default();
        let origin = Vec3::from_array(w.origin);
        let u = Vec3::from_array(w.u).normalize_or_zero();
        let n = Vec3::from_array(w.n).normalize_or_zero();
        let t = w.thickness.max(0.06);
        let h = w.height.max(0.5);

        let mut add_panel = |u0: f32, u1: f32, v0: f32, v1: f32| {
            let pw = u1 - u0;
            let ph = v1 - v0;
            if pw < 0.01 || ph < 0.01 {
                return;
            }
            let center = origin + u * ((u0 + u1) * 0.5) + Vec3::Y * ((v0 + v1) * 0.5) - n * (t * 0.5);
            push_box(&mut wm, center, u, Vec3::Y, n, Vec3::new(pw * 0.5, ph * 0.5, t * 0.5));
        };

        let mut cursor = 0.0_f32;
        for op in &w.openings {
            let u0 = op.u0.clamp(cursor, w.length);
            let u1 = op.u1.clamp(u0, w.length);
            let v0 = op.v0.clamp(0.0, h);
            let v1 = op.v1.clamp(v0, h);
            add_panel(cursor, u0, 0.0, h); // full-height strip left of opening
            add_panel(u0, u1, 0.0, v0); // sill below opening
            add_panel(u0, u1, v1, h); // lintel above opening
            cursor = u1;
        }
        add_panel(cursor, w.length, 0.0, h); // remaining wall strip

        wm.normals = compute_vertex_normals(&wm.positions, &wm.faces);
        out.push(NamedMesh {
            name: format!("Wall_{}", w.index),
            collection: "02_Architecture".to_string(),
            mesh: wm,
            base_color: [0.85, 0.87, 0.89, 1.0],
            metallic: 0.0,
            roughness: 0.88,
        });
    }

    // Furniture proxies
    for obj in &room.objects {
        let mut fm = MeshData::default();
        let yaw = Mat4::from_rotation_y(obj.rot_y);
        let u = yaw.x_axis.truncate();
        let n = yaw.z_axis.truncate();
        let half = Vec3::new(obj.size[0] * 0.5, obj.size[1] * 0.5, obj.size[2] * 0.5);
        push_box(&mut fm, Vec3::from_array(obj.center), u, Vec3::Y, n, half);
        fm.normals = compute_vertex_normals(&fm.positions, &fm.faces);
        let base_color = match obj.category.as_str() {
            "desk" | "table" => [0.36, 0.26, 0.18, 1.0],
            "chair" | "seat" => [0.14, 0.20, 0.27, 1.0],
            _ => [0.30, 0.34, 0.39, 1.0],
        };
        out.push(NamedMesh {
            name: format!("Furniture_{}", obj.name),
            collection: "03_Furniture".to_string(),
            mesh: fm,
            base_color,
            metallic: 0.0,
            roughness: 0.65,
        });
    }

    Ok(out)
}
