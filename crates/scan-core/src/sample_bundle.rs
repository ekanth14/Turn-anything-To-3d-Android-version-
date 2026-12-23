//! Synthetic Pixel 9 `house-capture/5` + `planes.json` studio bundle generator for testing & demo.

use crate::f16::encode_depth_f16z;
use crate::math::col_major_to_mat4;
use crate::models::{
    CaptureMode, DepthFrameRecord, Manifest, PhotoRecord, PlaneRecord, RoomRecord,
    StructureElement, StructureJson, HOUSE_CAPTURE_FORMAT,
};
use crate::{Result, ScanError};
use glam::{Mat4, Vec3, Vec4};
use image::{ImageFormat, Rgb, RgbImage};
use std::fs::{self, File};
use std::path::Path;

const ROOM_W: f32 = 4.2;
const ROOM_D: f32 = 3.4;
const ROOM_H: f32 = 2.7;

fn hit_box(orig: Vec3, dir: Vec3, mn: Vec3, mx: Vec3, color: [u8; 3]) -> Option<(f32, [u8; 3])> {
    let mut tmin = f32::NEG_INFINITY;
    let mut tmax = f32::INFINITY;
    for (o, d, a, b) in [
        (orig.x, dir.x, mn.x, mx.x),
        (orig.y, dir.y, mn.y, mx.y),
        (orig.z, dir.z, mn.z, mx.z),
    ] {
        if d.abs() < 1e-6 {
            if o < a || o > b {
                return None;
            }
        } else {
            let mut t1 = (a - o) / d;
            let mut t2 = (b - o) / d;
            if t1 > t2 {
                std::mem::swap(&mut t1, &mut t2);
            }
            tmin = tmin.max(t1);
            tmax = tmax.min(t2);
            if tmin > tmax {
                return None;
            }
        }
    }
    if tmin > 0.05 { Some((tmin, color)) } else { None }
}

fn raycast_studio(orig: Vec3, dir: Vec3) -> (f32, [u8; 3]) {
    let hw = ROOM_W * 0.5;
    let hd = ROOM_D * 0.5;
    let mut best_t = 6.0_f32;
    let mut best_c = [212u8, 218, 224];

    // Room planes (floor y=0, ceiling y=H, 4 walls)
    let checks: [(f32, f32, [u8; 3]); 6] = [
        (-orig.y, dir.y, [145, 118, 86]),                  // floor (oak)
        (ROOM_H - orig.y, dir.y, [232, 235, 238]),         // ceiling
        (-hw - orig.x, dir.x, [214, 220, 226]),            // west wall
        (hw - orig.x, dir.x, [210, 216, 222]),             // east wall
        (-hd - orig.z, dir.z, [205, 213, 222]),            // north wall (doorway wall)
        (hd - orig.z, dir.z, [218, 224, 230]),             // south wall (window wall)
    ];
    for (ci, (num, den, col)) in checks.into_iter().enumerate() {
        if den.abs() < 1e-6 {
            continue;
        }
        let t = num / den;
        if t > 0.05 && t < best_t {
            let p = orig + dir * t;
            if p.x >= -hw - 0.02 && p.x <= hw + 0.02 && p.z >= -hd - 0.02 && p.z <= hd + 0.02 && p.y >= -0.02 && p.y <= ROOM_H + 0.02 {
                best_t = t;
                // Paint door recess on north wall and bright window on south wall
                best_c = if ci == 4 && p.x > 0.65 && p.x < 1.55 && p.y < 2.1 {
                    [78, 92, 108]
                } else if ci == 5 && p.x > -0.7 && p.x < 0.7 && p.y > 0.9 && p.y < 2.15 {
                    [170, 210, 240]
                } else {
                    col
                };
            }
        }
    }

    // Studio furniture boxes
    let boxes = [
        (Vec3::new(-0.9, 0.0, -0.8), Vec3::new(0.5, 0.75, -0.1), [118, 86, 62]),   // Desk
        (Vec3::new(-0.2, 0.0, 0.15), Vec3::new(0.32, 0.88, 0.68), [42, 62, 82]),   // Chair
        (Vec3::new(1.35, 0.0, 0.55), Vec3::new(1.95, 1.85, 1.45), [84, 96, 110]),  // Shelf
    ];
    for (mn, mx, col) in boxes {
        if let Some((t, c)) = hit_box(orig, dir, mn, mx, col) {
            if t < best_t {
                best_t = t;
                best_c = c;
            }
        }
    }
    (best_t, best_c)
}

fn look_at_cam_to_world(eye: Vec3, target: Vec3) -> [f32; 16] {
    let fwd = (target - eye).normalize_or_zero();
    let right = fwd.cross(Vec3::Y).normalize_or_zero();
    let up = right.cross(fwd).normalize_or_zero();
    // Camera looks down -Z, +Y up, +X right
    Mat4::from_cols(
        right.extend(0.0),
        up.extend(0.0),
        (-fwd).extend(0.0),
        eye.extend(1.0),
    )
    .to_cols_array()
}

type WallSpec = (&'static str, [f32; 3], [f32; 3], [f32; 3], f32);

/// Generates a realistic synthetic Pixel 9 `house-capture/5` + `planes.json` studio bundle.
pub fn generate_sample_bundle(out_dir: &Path) -> Result<()> {
    for sub in ["rooms", "mesh", "photos", "depth"] {
        fs::create_dir_all(out_dir.join(sub))?;
    }

    let hw = ROOM_W * 0.5;
    let hd = ROOM_D * 0.5;
    let wall_defs: [WallSpec; 4] = [
        ("wall-north", [0.0, ROOM_H * 0.5, -hd], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0], ROOM_W),
        ("wall-east", [hw, ROOM_H * 0.5, 0.0], [0.0, 0.0, 1.0], [-1.0, 0.0, 0.0], ROOM_D),
        ("wall-south", [0.0, ROOM_H * 0.5, hd], [-1.0, 0.0, 0.0], [0.0, 0.0, -1.0], ROOM_W),
        ("wall-west", [-hw, ROOM_H * 0.5, 0.0], [0.0, 0.0, -1.0], [1.0, 0.0, 0.0], ROOM_D),
    ];

    let mut walls = Vec::new();
    let mut planes = Vec::new();
    for (id, ctr, ux, nz, len) in wall_defs {
        let u = Vec3::from_array(ux);
        let n = Vec3::from_array(nz);
        let tf = Mat4::from_cols(u.extend(0.0), Vec3::Y.extend(0.0), n.extend(0.0), Vec3::from_array(ctr).extend(1.0)).to_cols_array();
        walls.push(StructureElement {
            identifier: id.to_string(),
            category: "wall".to_string(),
            confidence: "high".to_string(),
            dimensions: [len, ROOM_H, 0.0],
            transform: tf,
            parent_identifier: None,
            polygon_corners: Vec::new(),
        });
        planes.push(PlaneRecord {
            id: id.to_string(),
            plane_type: "VERTICAL".to_string(),
            transform: Mat4::from_cols(u.extend(0.0), n.extend(0.0), Vec3::Y.extend(0.0), Vec3::from_array(ctr).extend(1.0)).to_cols_array(),
            extent_x: len,
            extent_z: ROOM_H,
            polygon: Vec::new(),
        });
    }

    let floor_tf = Mat4::IDENTITY.to_cols_array();
    let floor_corners = vec![[-hw, 0.0, -hd], [hw, 0.0, -hd], [hw, 0.0, hd], [-hw, 0.0, hd]];
    planes.push(PlaneRecord {
        id: "floor-0".to_string(),
        plane_type: "HORIZONTAL_UPWARD_FACING".to_string(),
        transform: floor_tf,
        extent_x: ROOM_W,
        extent_z: ROOM_D,
        polygon: vec![[-hw, -hd], [hw, -hd], [hw, hd], [-hw, hd]],
    });

    let structure = StructureJson {
        walls,
        doors: vec![StructureElement {
            identifier: "door-0".to_string(),
            category: "door".to_string(),
            confidence: "high".to_string(),
            dimensions: [0.9, 2.1, 0.0],
            transform: Mat4::from_translation(Vec3::new(1.1, 1.05, -hd)).to_cols_array(),
            parent_identifier: Some("wall-north".to_string()),
            polygon_corners: Vec::new(),
        }],
        windows: vec![StructureElement {
            identifier: "window-0".to_string(),
            category: "window".to_string(),
            confidence: "high".to_string(),
            dimensions: [1.4, 1.25, 0.0],
            transform: Mat4::from_translation(Vec3::new(0.0, 1.525, hd)).to_cols_array(),
            parent_identifier: Some("wall-south".to_string()),
            polygon_corners: Vec::new(),
        }],
        openings: Vec::new(),
        floors: vec![StructureElement {
            identifier: "floor-0".to_string(),
            category: "floor".to_string(),
            confidence: "high".to_string(),
            dimensions: [ROOM_W, ROOM_D, 0.0],
            transform: floor_tf,
            parent_identifier: None,
            polygon_corners: floor_corners,
        }],
        objects: vec![
            StructureElement {
                identifier: "desk-0".to_string(),
                category: "desk".to_string(),
                confidence: "high".to_string(),
                dimensions: [1.4, 0.75, 0.7],
                transform: Mat4::from_translation(Vec3::new(-0.2, 0.375, -0.45)).to_cols_array(),
                parent_identifier: None,
                polygon_corners: Vec::new(),
            },
            StructureElement {
                identifier: "chair-0".to_string(),
                category: "chair".to_string(),
                confidence: "medium".to_string(),
                dimensions: [0.52, 0.88, 0.53],
                transform: Mat4::from_translation(Vec3::new(0.06, 0.44, 0.415)).to_cols_array(),
                parent_identifier: None,
                polygon_corners: Vec::new(),
            },
            StructureElement {
                identifier: "shelf-0".to_string(),
                category: "storage".to_string(),
                confidence: "high".to_string(),
                dimensions: [0.6, 1.85, 0.9],
                transform: Mat4::from_translation(Vec3::new(1.65, 0.925, 1.0)).to_cols_array(),
                parent_identifier: None,
                polygon_corners: Vec::new(),
            },
        ],
        provenance: Some("Synthetic Pixel 9 sample studio bundle".to_string()),
    };

    let s_json = serde_json::to_string_pretty(&structure)
        .map_err(|e| ScanError::Serialization(e.to_string()))?;
    fs::write(out_dir.join("structure.json"), &s_json)?;
    fs::write(out_dir.join("rooms/room-0.json"), &s_json)?;
    fs::write(
        out_dir.join("planes.json"),
        serde_json::to_string_pretty(&planes).map_err(|e| ScanError::Serialization(e.to_string()))?,
    )?;

    // Synthesize 8 posed camera viewpoints (low-res 96x72 depth + 160x120 JPEG for fast tests)
    let views = [
        (Vec3::new(-1.3, 1.35, 1.0), Vec3::new(0.0, 1.0, -1.6)),
        (Vec3::new(1.2, 1.35, 0.9), Vec3::new(-0.3, 0.9, -1.2)),
        (Vec3::new(0.0, 1.4, -0.9), Vec3::new(0.0, 1.2, 1.6)),
        (Vec3::new(-1.3, 1.35, -0.8), Vec3::new(1.8, 1.1, 0.4)),
        (Vec3::new(1.3, 1.35, -0.9), Vec3::new(-1.8, 1.0, 0.3)),
        (Vec3::new(0.0, 1.6, 0.0), Vec3::new(1.1, 1.1, -1.7)),
        (Vec3::new(0.0, 1.6, 0.0), Vec3::new(-1.8, 1.0, -0.4)),
        (Vec3::new(-0.2, 1.5, 1.2), Vec3::new(1.6, 1.0, 0.8)),
    ];

    let dw = 96usize;
    let dh = 72usize;
    let dk = [72.0_f32, 0.0, 0.0, 0.0, 72.0, 0.0, 48.0, 36.0, 1.0];
    let pw = 160u32;
    let ph = 120u32;
    let pk = [120.0_f32, 0.0, 0.0, 0.0, 120.0, 0.0, 80.0, 60.0, 1.0];

    let mut photo_records = Vec::new();
    let mut depth_records = Vec::new();
    for (idx, (eye, target)) in views.into_iter().enumerate() {
        let tf = look_at_cam_to_world(eye, target);
        let mat = col_major_to_mat4(&tf);

        let mut depth_mm = Vec::with_capacity(dw * dh);
        let mut conf = vec![220u8; dw * dh];
        for y in 0..dh {
            for x in 0..dw {
                let rx = (x as f32 - dk[6]) / dk[0];
                let ry = -(y as f32 - dk[7]) / dk[4];
                let dir_w = (mat * Vec4::new(rx, ry, -1.0, 0.0)).truncate().normalize_or_zero();
                let (t_hit, _) = raycast_studio(eye, dir_w);
                // Convert Euclidean ray hit to camera Z depth
                let dir_cam = (mat.inverse() * dir_w.extend(0.0)).truncate();
                let z_cam = (-dir_cam.z * t_hit).max(0.0);
                let mm = (z_cam * 1000.0).round().clamp(0.0, 65000.0) as u16;
                depth_mm.push(mm);
                if (x + y + idx) % 19 == 0 {
                    if let Some(c) = conf.get_mut(y * dw + x) {
                        *c = 180;
                    }
                }
            }
        }
        let d_file = format!("depth/{idx:05}.f16z");
        let c_file = format!("depth/{idx:05}.conf");
        fs::write(out_dir.join(&d_file), encode_depth_f16z(&depth_mm, dw, dh, 0.2, 5.0)?)?;
        fs::write(out_dir.join(&c_file), &conf)?;
        depth_records.push(DepthFrameRecord {
            file: d_file,
            confidence: c_file,
            rgb: None,
            rgb_intrinsics: None,
            room: 0,
            timestamp: idx as f64 * 0.5,
            width: dw as u32,
            height: dh as u32,
            transform: tf,
            intrinsics: dk,
        });

        let mut img = RgbImage::new(pw, ph);
        for y in 0..ph {
            for x in 0..pw {
                let rx = (x as f32 - pk[6]) / pk[0];
                let ry = -(y as f32 - pk[7]) / pk[4];
                let dir_w = (mat * Vec4::new(rx, ry, -1.0, 0.0)).truncate().normalize_or_zero();
                let (_, rgb) = raycast_studio(eye, dir_w);
                img.put_pixel(x, y, Rgb(rgb));
            }
        }
        let p_file = format!("photos/{idx:04}.jpg");
        let mut f = File::create(out_dir.join(&p_file))?;
        img.write_to(&mut f, ImageFormat::Jpeg)
            .map_err(|e| ScanError::Codec(format!("jpeg encode: {e}")))?;
        photo_records.push(PhotoRecord {
            file: p_file,
            room: 0,
            timestamp: idx as f64 * 0.5,
            width: pw,
            height: ph,
            transform: tf,
            intrinsics: pk,
            tracking: "TRACKING".to_string(),
            manual: false,
            exposure: Some(0.012),
            blur_pixels: Some(0.4),
            pass: Some("detail".to_string()),
            camera: None,
        });
    }

    fs::write(
        out_dir.join("depth/frames.json"),
        serde_json::to_string_pretty(&depth_records)
            .map_err(|e| ScanError::Serialization(e.to_string()))?,
    )?;
    fs::write(
        out_dir.join("photos/photos.json"),
        serde_json::to_string_pretty(&photo_records)
            .map_err(|e| ScanError::Serialization(e.to_string()))?,
    )?;

    let manifest = Manifest {
        format: HOUSE_CAPTURE_FORMAT.to_string(),
        platform: Some("android".to_string()),
        capture_mode: Some(CaptureMode::Room),
        depth_mode: Some("RAW_DEPTH_ONLY".to_string()),
        arcore_version: Some("1.48.0".to_string()),
        created_at: "2026-12-23T10:00:00Z".to_string(),
        ended_at: Some("2026-12-23T10:01:30Z".to_string()),
        device: "Google Pixel 9 (synthetic)".to_string(),
        system_version: "Android 16".to_string(),
        coordinate_system: "ARCore world space: meters, +Y up, right-handed".to_string(),
        house: "synthetic-studio".to_string(),
        house_name: Some("Synthetic Studio".to_string()),
        session: "sample-studio".to_string(),
        zone: "zone-0".to_string(),
        rooms: vec![RoomRecord {
            index: 0,
            name: "Sample Studio".to_string(),
            file: "rooms/room-0.json".to_string(),
            captured_at: "2026-12-23T10:01:00Z".to_string(),
            walls: 4,
            doors: 1,
            windows: 1,
            openings: 0,
            objects: 3,
            mesh: None,
            coverage: Some(0.94),
        }],
        structure: Some("structure.json".to_string()),
        planes: Some("planes.json".to_string()),
        mesh: None,
        photos: "photos/photos.json".to_string(),
        photo_count: photo_records.len(),
        depth_frames: Some("depth/frames.json".to_string()),
        depth_frame_count: Some(depth_records.len()),
    };
    fs::write(
        out_dir.join("manifest.json"),
        serde_json::to_string_pretty(&manifest)
            .map_err(|e| ScanError::Serialization(e.to_string()))?,
    )?;
    Ok(())
}
