//! Integration and TDD tests for `scan-core`.

use scan_core::coverage::CoverageTracker;
use scan_core::f16::{arcore_mm_to_meters, decode_depth_f16z, encode_depth_f16z, f16_to_f32, f32_to_f16};
use scan_core::glb::{validate_glb_header, write_glb_bytes};
use scan_core::layout::{build_editable_architecture, extract_room_from_bundle};
use scan_core::math::{
    blender_z_up_to_y_up, estimate_blur_pixels, linear_to_srgb, pose_to_col_major,
    project_world_point, scale_intrinsics, srgb_to_linear, y_up_to_blender_z_up,
};
use scan_core::models::{CaptureMode, MeshData, NamedMesh, ObjectJson, OpeningJson, RoomJson, WallJson};
use scan_core::obj::write_obj_mtl;
use scan_core::ply::{read_ply_bytes, write_ply_bytes};
use scan_core::safe_zip::{unzip_safe, validate_archive_entry_path, zip_directory};
use scan_core::sample_bundle::generate_sample_bundle;
use scan_core::tsdf::{bilateral_depth_filter, TsdfConfig, TsdfVolume};
use std::path::PathBuf;

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("scan_core_test_{tag}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap_or(());
    dir
}

#[test]
fn f16_round_trips_meters_and_handles_specials() {
    for &v in &[0.0_f32, 0.25, 0.5, 1.0, 1.735, 3.5, 4.2, 12.5, -1.5] {
        let bits = f32_to_f16(v);
        let back = f16_to_f32(bits);
        assert!((back - v).abs() < 0.01, "v={v} back={back}");
    }
    assert_eq!(f16_to_f32(f32_to_f16(f32::NAN)).is_nan(), true);
    assert_eq!(f16_to_f32(f32_to_f16(f32::INFINITY)), f32::INFINITY);
    assert_eq!(f16_to_f32(f32_to_f16(-0.0)), 0.0);
}

#[test]
fn arcore_depth_clamps_and_filters_confidence() {
    assert_eq!(arcore_mm_to_meters(1500, 200, 64, 0.25, 4.0), 1.5);
    assert_eq!(arcore_mm_to_meters(1500, 10, 64, 0.25, 4.0), 0.0);
    assert_eq!(arcore_mm_to_meters(100, 255, 64, 0.25, 4.0), 0.0);
    assert_eq!(arcore_mm_to_meters(6000, 255, 64, 0.25, 4.0), 0.0);
    assert_eq!(arcore_mm_to_meters(0, 255, 64, 0.25, 4.0), 0.0);
}

#[test]
fn depth_f16z_codec_round_trips_and_rejects_bad_lengths() {
    let depth_mm = vec![0u16, 500, 1250, 2500, 3800, 9000];
    let encoded = encode_depth_f16z(&depth_mm, 3, 2, 0.25, 4.2).unwrap();
    let decoded = decode_depth_f16z(&encoded, 3, 2).unwrap();
    assert_eq!(decoded.len(), 6);
    assert_eq!(decoded.first().copied(), Some(0.0));
    assert!((decoded.get(1).copied().unwrap_or(-1.0) - 0.5).abs() < 0.005);
    assert!((decoded.get(2).copied().unwrap_or(-1.0) - 1.25).abs() < 0.005);
    assert_eq!(decoded.get(5).copied(), Some(0.0)); // > 4.2m clamped to 0

    assert!(encode_depth_f16z(&depth_mm, 4, 2, 0.25, 4.2).is_err());
    assert!(decode_depth_f16z(b"corrupt", 3, 2).is_err());
}

#[test]
fn y_up_and_blender_z_up_are_right_handed_inverses() {
    let p = [1.2_f32, 2.4, -3.1];
    let z = y_up_to_blender_z_up(p);
    assert_eq!(z, [1.2, 3.1, 2.4]);
    let back = blender_z_up_to_y_up(z);
    for i in 0..3 {
        assert!((back[i] - p[i]).abs() < 1e-6);
    }
    // +Y up maps to +Z up; -Z forward maps to +Y forward in Blender
    assert_eq!(y_up_to_blender_z_up([0.0, 1.0, 0.0]), [0.0, 0.0, 1.0]);
    assert_eq!(y_up_to_blender_z_up([0.0, 0.0, -1.0]), [0.0, 1.0, 0.0]);
}

#[test]
fn pose_intrinsics_projection_and_srgb_math_work() {
    let pose = pose_to_col_major([1.0, 1.5, 2.0], [0.0, 0.0, 0.0, 1.0]).unwrap();
    assert_eq!(pose[12], 1.0);
    assert_eq!(pose[13], 1.5);
    assert_eq!(pose[14], 2.0);
    assert_eq!(pose[15], 1.0);

    // Reject zero quaternion & NaN
    assert!(pose_to_col_major([0.0; 3], [0.0; 4]).is_err());
    assert!(pose_to_col_major([f32::NAN, 0.0, 0.0], [0.0, 0.0, 0.0, 1.0]).is_err());

    let k = [1000.0_f32, 0.0, 0.0, 0.0, 1000.0, 0.0, 640.0, 360.0, 1.0];
    let ks = scale_intrinsics(&k, 1280, 720, 320, 180).unwrap();
    assert!((ks[0] - 250.0).abs() < 1e-4);
    assert!((ks[6] - 160.0).abs() < 1e-4);
    assert!((ks[7] - 90.0).abs() < 1e-4);
    assert!(scale_intrinsics(&k, 0, 720, 320, 180).is_err());

    // World point directly 2m down -Z from camera at (1, 1.5, 2) -> center pixel
    let proj = project_world_point([1.0, 1.5, 0.0], &pose, &k).unwrap();
    assert!((proj[0] - 640.0).abs() < 1e-3);
    assert!((proj[1] - 360.0).abs() < 1e-3);
    assert!((proj[2] - 2.0).abs() < 1e-3);
    // Behind camera -> None
    assert!(project_world_point([1.0, 1.5, 4.0], &pose, &k).is_none());

    assert!(estimate_blur_pixels([0.1, 0.0, 0.0], 0.01, 1000.0) > 0.9);
    let lin = srgb_to_linear(0.5);
    assert!(lin < 0.25 && lin > 0.20);
    assert!((linear_to_srgb(lin) - 0.5).abs() < 1e-4);
}

#[test]
fn coverage_tracker_caps_scores_and_measures_observed_only() {
    let mut tracker = CoverageTracker::new(2);
    let positions = [[0.0, 1.5, -1.5], [10.0, 1.5, -1.5]]; // vertex 1 out of frame
    let normals = [[0.0, 0.0, 1.0], [0.0, 0.0, 1.0]];
    let pose = pose_to_col_major([0.0, 1.5, 0.0], [0.0, 0.0, 0.0, 1.0]).unwrap();
    let k = [600.0, 0.0, 0.0, 0.0, 600.0, 0.0, 320.0, 240.0, 1.0];
    tracker.observe_photo(&positions, &normals, &pose, &k, 640, 480, 0.5);
    assert!(tracker.score(0) > 0.8);
    assert!(tracker.score(0) <= 2.0);
    assert_eq!(tracker.score(1), 0.0);
    // Only vertex 0 was observed, and it's well photographed -> 100% of observed surface
    assert!((tracker.photo_detail_fraction() - 1.0).abs() < 1e-5);
    assert_ne!(CoverageTracker::vertex_coverage_rgb(0.0), CoverageTracker::vertex_coverage_rgb(1.5));
}

fn sample_triangle() -> MeshData {
    MeshData {
        positions: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
        normals: vec![[0.0, 0.0, 1.0]; 3],
        coverage: vec![1.0, 1.5, 2.0],
        colors: vec![[255, 0, 0], [0, 255, 0], [0, 0, 255]],
        uvs: vec![[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]],
        in_room: vec![1, 1, 1],
        faces: vec![[0, 1, 2]],
        face_classes: vec![1],
    }
}

#[test]
fn ply_round_trips_binary_layout_and_rejects_truncation() {
    let mesh = sample_triangle();
    let bytes = write_ply_bytes(&mesh).unwrap();
    let parsed = read_ply_bytes(&bytes).unwrap();
    assert_eq!(parsed.positions.len(), 3);
    assert_eq!(parsed.faces, vec![[0, 1, 2]]);
    assert_eq!(parsed.face_classes, vec![1]);
    assert_eq!(parsed.colors[0], [255, 0, 0]);
    assert!((parsed.coverage[2] - 2.0).abs() < 1e-5);

    assert!(read_ply_bytes(&bytes[..bytes.len() - 5]).is_err());
    assert!(read_ply_bytes(b"not a ply file").is_err());
}

#[test]
fn glb_and_obj_preserve_unbatched_named_objects() {
    let objects = vec![
        NamedMesh {
            name: "Floor".to_string(),
            collection: "02_Architecture".to_string(),
            mesh: sample_triangle(),
            base_color: [0.6, 0.55, 0.45, 1.0],
            metallic: 0.0,
            roughness: 0.8,
        },
        NamedMesh {
            name: "Wall_0".to_string(),
            collection: "02_Architecture".to_string(),
            mesh: sample_triangle(),
            base_color: [0.9, 0.9, 0.88, 1.0],
            metallic: 0.0,
            roughness: 0.9,
        },
    ];
    let glb = write_glb_bytes(&objects, false).unwrap();
    let summary = validate_glb_header(&glb).unwrap();
    assert_eq!(summary.version, 2);
    assert_eq!(summary.total_length as usize, glb.len());
    assert_eq!(summary.mesh_count, 2);
    assert_eq!(summary.node_count, 2);

    let (obj, mtl) = write_obj_mtl(&objects, "room.mtl", true).unwrap();
    assert!(obj.contains("o Floor"));
    assert!(obj.contains("o Wall_0"));
    assert!(mtl.contains("newmtl mat_Floor"));
}

#[test]
fn safe_zip_rejects_path_traversal_and_round_trips() {
    for evil in [
        "../evil.txt",
        "a/../../evil.txt",
        "/etc/passwd",
        "C:\\Windows\\win.ini",
        "foo\\..\\bar",
        "a\0b.txt",
        "",
    ] {
        assert!(validate_archive_entry_path(evil).is_err(), "expected reject: {evil}");
    }
    assert!(validate_archive_entry_path("photos/0001.jpg").is_ok());

    let src = temp_dir("zip_src");
    let dst = temp_dir("zip_dst");
    let archive = temp_dir("zip_out").join("bundle.zip");
    std::fs::create_dir_all(src.join("photos")).unwrap();
    std::fs::write(src.join("manifest.json"), b"{\"format\":\"house-capture/5\"}").unwrap();
    std::fs::write(src.join("photos/0000.jpg"), b"fakejpeg").unwrap();

    let packed = zip_directory(&src, &archive).unwrap();
    assert_eq!(packed, 2);
    let unpacked = unzip_safe(&archive, &dst, 1_000_000).unwrap();
    assert_eq!(unpacked, 2);
    assert!(dst.join("manifest.json").exists());
    assert!(dst.join("photos/0000.jpg").exists());
    // Enforce max size guard (zip bomb protection)
    assert!(unzip_safe(&archive, &temp_dir("zip_bomb"), 5).is_err());
}

#[test]
fn tsdf_integrates_flat_wall_and_extracts_mesh() {
    let w = 64;
    let h = 48;
    let depth = vec![1.5_f32; w * h];
    let filtered = bilateral_depth_filter(&depth, w, h, 0.05);
    assert_eq!(filtered.len(), w * h);

    let mut vol = TsdfVolume::new(TsdfConfig::for_mode(CaptureMode::Room));
    let pose = pose_to_col_major([0.0, 1.2, 0.0], [0.0, 0.0, 0.0, 1.0]).unwrap();
    let k = [60.0, 0.0, 0.0, 0.0, 60.0, 0.0, 32.0, 24.0, 1.0];
    let updated = vol.integrate_depth(&filtered, None, w, h, &pose, &k).unwrap();
    assert!(updated > 0);
    let mesh = vol.extract_surface_mesh().unwrap();
    assert!(!mesh.faces.is_empty(), "expected extracted triangles");
    // Extracted surface should lie near z = -1.5m
    let avg_z: f32 = mesh.positions.iter().map(|p| p[2]).sum::<f32>() / mesh.positions.len() as f32;
    assert!((avg_z - (-1.5)).abs() < 0.08, "avg_z={avg_z}");
    let avg_nz: f32 = mesh.normals.iter().map(|n| n[2]).sum::<f32>() / mesh.normals.len() as f32;
    assert!(avg_nz > 0.5, "expected normals facing camera (+Z), got avg_nz={avg_nz}");
}

#[test]
fn editable_architecture_cuts_out_door_opening_and_sample_bundle_round_trips() {
    let room = RoomJson {
        name: "Test Room".to_string(),
        world_to_room: [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0],
        floor_y: 0.0,
        ceiling_height: 2.7,
        polygon: vec![[-2.0, -1.5], [2.0, -1.5], [2.0, 1.5], [-2.0, 1.5]],
        walls: vec![WallJson {
            index: 0,
            a: [-2.0, -1.5],
            b: [2.0, -1.5],
            height: 2.7,
            thickness: 0.12,
            origin: [-2.0, 0.0, -1.5],
            u: [1.0, 0.0, 0.0],
            n: [0.0, 0.0, 1.0],
            length: 4.0,
            openings: vec![OpeningJson {
                kind: "door".to_string(),
                u0: 1.5,
                u1: 2.4,
                v0: 0.0,
                v1: 2.1,
            }],
        }],
        objects: vec![ObjectJson {
            name: "Desk_0".to_string(),
            category: "desk".to_string(),
            center: [0.0, 0.375, 0.0],
            size: [1.4, 0.75, 0.7],
            rot_y: 0.0,
        }],
        photos: vec![],
    };
    let meshes = build_editable_architecture(&room).unwrap();
    assert!(meshes.iter().any(|m| m.name == "Floor"));
    assert!(meshes.iter().any(|m| m.name == "Ceiling"));
    assert!(meshes.iter().any(|m| m.name == "Wall_0"));
    assert!(meshes.iter().any(|m| m.name == "Furniture_Desk_0"));
    // Furniture origin sits on floor (min y ~ 0) or centered with valid bounding box
    let wall = meshes.iter().find(|m| m.name == "Wall_0").unwrap();
    assert!(wall.mesh.faces.len() > 12, "wall with door cutout must have multiple slab panels");

    let bundle_dir = temp_dir("sample_bundle");
    generate_sample_bundle(&bundle_dir).unwrap();
    assert!(bundle_dir.join("manifest.json").exists());
    assert!(bundle_dir.join("planes.json").exists());
    assert!(bundle_dir.join("depth/frames.json").exists());
    assert!(bundle_dir.join("photos/photos.json").exists());
    let (structure, parsed_room) = extract_room_from_bundle(&bundle_dir, None).unwrap();
    assert_eq!(structure.walls.len(), 4);
    assert_eq!(parsed_room.walls.len(), 4);
    assert!((parsed_room.ceiling_height - 2.7).abs() < 0.05);
}

#[test]
fn color_mesh_ignores_traversal_photo_paths() {
    let mut mesh = sample_triangle();
    let dir = temp_dir("photo_traversal");
    let ph = scan_core::models::PhotoRecord {
        file: "../../etc/passwd".to_string(),
        room: 0,
        timestamp: 0.0,
        width: 64,
        height: 48,
        transform: pose_to_col_major([0.0, 0.0, 2.0], [0.0, 0.0, 0.0, 1.0]).unwrap(),
        intrinsics: [60.0, 0.0, 0.0, 0.0, 60.0, 0.0, 32.0, 24.0, 1.0],
        tracking: "TRACKING".to_string(),
        manual: false,
        exposure: None,
        blur_pixels: None,
        pass: None,
        camera: None,
    };
    let frac = scan_core::tsdf::color_mesh_from_photos(&mut mesh, &dir, &[ph]).unwrap();
    assert_eq!(frac, 0.0);
}
