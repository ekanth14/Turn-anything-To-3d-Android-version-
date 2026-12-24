//! Lightweight native CLI for Pixel 9 / Android 3D reconstruction and Blender-ready export.

use scan_core::f16::decode_depth_f16z;
use scan_core::glb::{validate_glb_header, write_glb_bytes};
use scan_core::layout::{build_editable_architecture, extract_room_from_bundle};
use scan_core::models::{CaptureMode, DepthFrameRecord, NamedMesh, PhotoRecord, RoomJson};
use scan_core::obj::write_obj_mtl;
use scan_core::ply::{read_ply_bytes, write_ply_bytes};
use scan_core::safe_zip::{unzip_safe, zip_directory};
use scan_core::sample_bundle::generate_sample_bundle;
use scan_core::tsdf::{bilateral_depth_filter, color_mesh_from_photos, TsdfConfig, TsdfVolume};
use scan_core::{Result, ScanError};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

fn arg_val(args: &[String], flag: &str) -> Option<String> {
    let pos = args.iter().position(|a| a == flag)?;
    args.get(pos + 1).cloned()
}

fn has_flag(args: &[String], flag: &str) -> bool {
    args.iter().any(|a| a == flag)
}

fn print_usage() {
    eprintln!(
        "scan-cli — Lightweight Rust 3D reconstruction & Blender exporter\n\
         \n\
         Commands:\n\
         \x20 sample      --out <bundle_dir>\n\
         \x20 reconstruct --bundle <bundle_dir> --out <out_dir> [--mode room|object] [--voxel <m>]\n\
         \x20 layout      --bundle <bundle_dir> [--mesh <ply>] --out <out_dir>\n\
         \x20 export      --room <room.json> [--scan <scan.glb>] --out <out_dir> [--z-up]\n\
         \x20 inspect     <file.glb|file.ply>\n\
         \x20 zip         --src <dir> --out <archive.zip>\n\
         \x20 unzip       --src <archive.zip> --out <dir> [--max-bytes <n>]"
    );
}

fn run_reconstruct(args: &[String]) -> Result<()> {
    let bundle = PathBuf::from(
        arg_val(args, "--bundle").ok_or_else(|| ScanError::InvalidInput("--bundle required".to_string()))?,
    );
    let out_dir = PathBuf::from(
        arg_val(args, "--out").ok_or_else(|| ScanError::InvalidInput("--out required".to_string()))?,
    );
    fs::create_dir_all(&out_dir)?;

    let mode = match arg_val(args, "--mode").as_deref() {
        Some("object") => CaptureMode::Object,
        _ => CaptureMode::Room,
    };
    let mut cfg = TsdfConfig::for_mode(mode);
    if let Some(v_str) = arg_val(args, "--voxel") {
        let v: f32 = v_str
            .parse()
            .map_err(|_| ScanError::InvalidInput("invalid --voxel float".to_string()))?;
        if !v.is_finite() || v <= 0.004 || v > 0.25 {
            return Err(ScanError::Bounds("--voxel must be in (0.004, 0.25]".to_string()));
        }
        cfg.voxel_size = v;
        cfg.trunc_dist = v * 3.5;
    }

    let frames: Vec<DepthFrameRecord> =
        serde_json::from_str(&fs::read_to_string(bundle.join("depth/frames.json"))?)
            .map_err(|e| ScanError::Serialization(e.to_string()))?;
    let mut vol = TsdfVolume::new(cfg);
    for fr in &frames {
        let rel_d = scan_core::safe_zip::validate_archive_entry_path(&fr.file)?;
        let compressed = fs::read(bundle.join(rel_d))?;
        let depth = decode_depth_f16z(&compressed, fr.width as usize, fr.height as usize)?;
        let filtered = bilateral_depth_filter(&depth, fr.width as usize, fr.height as usize, 0.06);
        let conf = scan_core::safe_zip::validate_archive_entry_path(&fr.confidence)
            .ok()
            .and_then(|rel_c| fs::read(bundle.join(rel_c)).ok());
        let _ = vol.integrate_depth(
            &filtered,
            conf.as_deref(),
            fr.width as usize,
            fr.height as usize,
            &fr.transform,
            &fr.intrinsics,
        )?;
    }

    let mut mesh = vol.extract_surface_mesh()?;
    let photos_path = bundle.join("photos/photos.json");
    let mut colored_fraction = 0.0_f32;
    if photos_path.exists() {
        let photos: Vec<PhotoRecord> = serde_json::from_str(&fs::read_to_string(&photos_path)?)
            .map_err(|e| ScanError::Serialization(e.to_string()))?;
        colored_fraction = color_mesh_from_photos(&mut mesh, &bundle, &photos)?;
    }

    let ply_bytes = write_ply_bytes(&mesh)?;
    fs::write(out_dir.join("scan_world.ply"), &ply_bytes)?;

    let scan_named = vec![NamedMesh {
        name: "Reference_Scan".to_string(),
        collection: "01_Reference_Scan".to_string(),
        mesh: mesh.clone(),
        base_color: [1.0, 1.0, 1.0, 1.0],
        metallic: 0.0,
        roughness: 0.9,
    }];
    let glb_bytes = write_glb_bytes(&scan_named, false)?;
    fs::write(out_dir.join("scan_room.glb"), &glb_bytes)?;

    let report = serde_json::json!({
        "frames": frames.len(),
        "voxels": vol.voxel_count(),
        "vertices": mesh.positions.len(),
        "faces": mesh.faces.len(),
        "coloredFraction": colored_fraction,
        "voxelSizeMeters": cfg.voxel_size,
    });
    fs::write(
        out_dir.join("reconstruction.json"),
        serde_json::to_string_pretty(&report).map_err(|e| ScanError::Serialization(e.to_string()))?,
    )?;
    println!(
        "reconstruct: {} frames -> {} voxels, {} verts, {} faces ({:.0}% colored)",
        frames.len(),
        vol.voxel_count(),
        mesh.positions.len(),
        mesh.faces.len(),
        colored_fraction * 100.0
    );
    Ok(())
}

fn run_layout(args: &[String]) -> Result<()> {
    let bundle = PathBuf::from(
        arg_val(args, "--bundle").ok_or_else(|| ScanError::InvalidInput("--bundle required".to_string()))?,
    );
    let out_dir = PathBuf::from(
        arg_val(args, "--out").ok_or_else(|| ScanError::InvalidInput("--out required".to_string()))?,
    );
    fs::create_dir_all(&out_dir)?;

    let mesh = if let Some(m_path) = arg_val(args, "--mesh") {
        let bytes = fs::read(m_path)?;
        Some(read_ply_bytes(&bytes)?)
    } else {
        None
    };

    let (structure, room) = extract_room_from_bundle(&bundle, mesh.as_ref())?;
    fs::write(
        out_dir.join("structure.json"),
        serde_json::to_string_pretty(&structure).map_err(|e| ScanError::Serialization(e.to_string()))?,
    )?;
    fs::write(
        out_dir.join("room.json"),
        serde_json::to_string_pretty(&room).map_err(|e| ScanError::Serialization(e.to_string()))?,
    )?;
    println!(
        "layout: {} walls, {} objects, {} photos (ceiling {:.2} m)",
        room.walls.len(),
        room.objects.len(),
        room.photos.len(),
        room.ceiling_height
    );
    Ok(())
}

fn run_export(args: &[String]) -> Result<()> {
    let room_path = PathBuf::from(
        arg_val(args, "--room").ok_or_else(|| ScanError::InvalidInput("--room required".to_string()))?,
    );
    let out_dir = PathBuf::from(
        arg_val(args, "--out").ok_or_else(|| ScanError::InvalidInput("--out required".to_string()))?,
    );
    fs::create_dir_all(&out_dir)?;
    let z_up = has_flag(args, "--z-up");

    let room: RoomJson = serde_json::from_str(&fs::read_to_string(&room_path)?)
        .map_err(|e| ScanError::Serialization(e.to_string()))?;
    let objects = build_editable_architecture(&room)?;

    let glb = write_glb_bytes(&objects, z_up)?;
    fs::write(out_dir.join("editable_room.glb"), &glb)?;
    let (obj, mtl) = write_obj_mtl(&objects, "editable_room.mtl", z_up)?;
    fs::write(out_dir.join("editable_room.obj"), obj)?;
    fs::write(out_dir.join("editable_room.mtl"), mtl)?;

    println!(
        "export: {} named objects -> editable_room.glb ({} B) & editable_room.obj",
        objects.len(),
        glb.len()
    );
    Ok(())
}

fn run_inspect(args: &[String]) -> Result<()> {
    let path = args
        .get(1)
        .ok_or_else(|| ScanError::InvalidInput("file path required".to_string()))?;
    let bytes = fs::read(path)?;
    if path.ends_with(".glb") {
        let s = validate_glb_header(&bytes)?;
        println!(
            "GLB v{}: {} bytes, {} meshes, {} nodes",
            s.version, s.total_length, s.mesh_count, s.node_count
        );
    } else if path.ends_with(".ply") {
        let m = read_ply_bytes(&bytes)?;
        println!("PLY: {} vertices, {} faces", m.positions.len(), m.faces.len());
    } else {
        return Err(ScanError::InvalidInput("expected .glb or .ply".to_string()));
    }
    Ok(())
}

fn run() -> Result<()> {
    let args: Vec<String> = env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("sample") => {
            let out = arg_val(&args, "--out")
                .ok_or_else(|| ScanError::InvalidInput("--out required".to_string()))?;
            generate_sample_bundle(Path::new(&out))?;
            println!("sample: generated synthetic Pixel 9 bundle at {out}");
            Ok(())
        }
        Some("reconstruct") => run_reconstruct(&args),
        Some("layout") => run_layout(&args),
        Some("export") => run_export(&args),
        Some("inspect") => run_inspect(&args),
        Some("zip") => {
            let src = arg_val(&args, "--src")
                .ok_or_else(|| ScanError::InvalidInput("--src required".to_string()))?;
            let out = arg_val(&args, "--out")
                .ok_or_else(|| ScanError::InvalidInput("--out required".to_string()))?;
            let n = zip_directory(Path::new(&src), Path::new(&out))?;
            println!("zip: packed {n} files into {out}");
            Ok(())
        }
        Some("unzip") => {
            let src = arg_val(&args, "--src")
                .ok_or_else(|| ScanError::InvalidInput("--src required".to_string()))?;
            let out = arg_val(&args, "--out")
                .ok_or_else(|| ScanError::InvalidInput("--out required".to_string()))?;
            let max_bytes: u64 = arg_val(&args, "--max-bytes")
                .and_then(|s| s.parse().ok())
                .unwrap_or(512 * 1024 * 1024);
            let n = unzip_safe(Path::new(&src), Path::new(&out), max_bytes)?;
            println!("unzip: safely extracted {n} files into {out}");
            Ok(())
        }
        _ => {
            print_usage();
            Err(ScanError::InvalidInput("unknown command".to_string()))
        }
    }
}

fn main() {
    if let Err(err) = run() {
        eprintln!("error: {err}");
        std::process::exit(1);
    }
}
