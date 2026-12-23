//! Panic-guarded JNI bridge exposing `scan-core` to the Pixel 9 / Android Kotlin shell.
//!
//! Every exported `extern "system"` function wraps execution inside `std::panic::catch_unwind`
//! and returns structured status codes instead of unwinding across the FFI boundary.

use jni::objects::{JByteArray, JClass, JShortArray, JString};
use jni::sys::{jboolean, jfloat, jint, jlong, jstring, JNI_TRUE};
use jni::JNIEnv;
use scan_core::f16::encode_depth_f16z;
use scan_core::layout::{build_editable_architecture, extract_room_from_bundle};
use scan_core::models::{CaptureMode, DepthFrameRecord, NamedMesh, PhotoRecord};
use scan_core::safe_zip::{unzip_safe, zip_directory};
use scan_core::sample_bundle::generate_sample_bundle;
use scan_core::tsdf::{bilateral_depth_filter, color_mesh_from_photos, TsdfConfig, TsdfVolume};
use std::fs;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::Path;

const STATUS_OK: jint = 0;
const STATUS_ERR_INPUT: jint = 1;
const STATUS_ERR_IO: jint = 2;
const STATUS_ERR_PANIC: jint = 99;

fn read_jstring(env: &mut JNIEnv<'_>, s: &JString<'_>) -> Option<String> {
    env.get_string(s).ok().map(Into::into)
}

/// Returns the native `scan-core` library version string.
#[no_mangle]
pub extern "system" fn Java_dev_turn3d_capture_bridge_NativeScanCore_nativeVersion(
    env: JNIEnv<'_>,
    _class: JClass<'_>,
) -> jstring {
    catch_unwind(AssertUnwindSafe(|| {
        env.new_string(env!("CARGO_PKG_VERSION"))
            .map(JString::into_raw)
            .unwrap_or(std::ptr::null_mut())
    }))
    .unwrap_or(std::ptr::null_mut())
}

/// Encodes ARCore 16-bit millimeter depth pixels into raw-DEFLATE Float16 meters (`.f16z`).
#[no_mangle]
pub extern "system" fn Java_dev_turn3d_capture_bridge_NativeScanCore_nativeEncodeDepthF16z<'a>(
    env: JNIEnv<'a>,
    _class: JClass<'a>,
    depth_mm: JShortArray<'a>,
    width: jint,
    height: jint,
    min_m: jfloat,
    max_m: jfloat,
) -> JByteArray<'a> {
    let result = catch_unwind(AssertUnwindSafe(|| -> Option<Vec<u8>> {
        if width <= 0 || height <= 0 {
            return None;
        }
        let len = env.get_array_length(&depth_mm).ok()?;
        if len <= 0 {
            return None;
        }
        let mut raw_i16 = vec![0i16; len as usize];
        env.get_short_array_region(&depth_mm, 0, &mut raw_i16).ok()?;
        let u16_mm: Vec<u16> = raw_i16.into_iter().map(|v| v as u16).collect();
        encode_depth_f16z(&u16_mm, width as usize, height as usize, min_m, max_m).ok()
    }));

    match result.ok().flatten() {
        Some(bytes) => env
            .byte_array_from_slice(&bytes)
            .unwrap_or_else(|_| JByteArray::default()),
        None => JByteArray::default(),
    }
}

/// Reconstructs a saved session bundle and writes an unbatched editable GLB for Blender.
#[no_mangle]
pub extern "system" fn Java_dev_turn3d_capture_bridge_NativeScanCore_nativeExportEditableGlb(
    mut env: JNIEnv<'_>,
    _class: JClass<'_>,
    bundle_dir: JString<'_>,
    out_glb: JString<'_>,
    is_object_mode: jboolean,
) -> jint {
    let res = catch_unwind(AssertUnwindSafe(|| -> jint {
        let Some(bundle_str) = read_jstring(&mut env, &bundle_dir) else {
            return STATUS_ERR_INPUT;
        };
        let Some(out_str) = read_jstring(&mut env, &out_glb) else {
            return STATUS_ERR_INPUT;
        };
        let bundle = Path::new(&bundle_str);
        let mode = if is_object_mode == JNI_TRUE {
            CaptureMode::Object
        } else {
            CaptureMode::Room
        };

        let mut vol = TsdfVolume::new(TsdfConfig {
            pixel_stride: 2, // lighter mobile preview budget
            ..TsdfConfig::for_mode(mode)
        });
        let frames_path = bundle.join("depth/frames.json");
        if frames_path.exists() {
            let Ok(text) = fs::read_to_string(&frames_path) else {
                return STATUS_ERR_IO;
            };
            let Ok(frames): Result<Vec<DepthFrameRecord>, _> = serde_json::from_str(&text) else {
                return STATUS_ERR_INPUT;
            };
            for fr in &frames {
                let Ok(rel_d) = scan_core::safe_zip::validate_archive_entry_path(&fr.file) else {
                    continue;
                };
                let Ok(compressed) = fs::read(bundle.join(rel_d)) else {
                    continue;
                };
                let Ok(depth) = scan_core::f16::decode_depth_f16z(
                    &compressed,
                    fr.width as usize,
                    fr.height as usize,
                ) else {
                    continue;
                };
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
                );
            }
        }

        let mut scan_mesh = vol.extract_surface_mesh().ok();
        if let Some(ref mut m) = scan_mesh {
            if let Ok(ptxt) = fs::read_to_string(bundle.join("photos/photos.json")) {
                if let Ok(photos) = serde_json::from_str::<Vec<PhotoRecord>>(&ptxt) {
                    let _ = color_mesh_from_photos(m, bundle, &photos);
                }
            }
        }

        let mut objects: Vec<NamedMesh> = Vec::new();
        if let Ok((_, room)) = extract_room_from_bundle(bundle, scan_mesh.as_ref()) {
            if let Ok(arch) = build_editable_architecture(&room) {
                objects.extend(arch);
            }
        }
        if let Some(mesh) = scan_mesh {
            if !mesh.faces.is_empty() {
                objects.push(NamedMesh {
                    name: "Reference_Scan".to_string(),
                    collection: "01_Reference_Scan".to_string(),
                    mesh,
                    base_color: [1.0, 1.0, 1.0, 1.0],
                    metallic: 0.0,
                    roughness: 0.9,
                });
            }
        }
        let Ok(glb) = scan_core::glb::write_glb_bytes(&objects, false) else {
            return STATUS_ERR_INPUT;
        };
        if let Some(parent) = Path::new(&out_str).parent() {
            let _ = fs::create_dir_all(parent);
        }
        if fs::write(&out_str, glb).is_ok() {
            STATUS_OK
        } else {
            STATUS_ERR_IO
        }
    }));
    res.unwrap_or(STATUS_ERR_PANIC)
}

/// Compresses a capture bundle directory into a `.zip` archive.
#[no_mangle]
pub extern "system" fn Java_dev_turn3d_capture_bridge_NativeScanCore_nativeZipBundle(
    mut env: JNIEnv<'_>,
    _class: JClass<'_>,
    src_dir: JString<'_>,
    dst_zip: JString<'_>,
) -> jint {
    let res = catch_unwind(AssertUnwindSafe(|| -> jint {
        let (Some(src), Some(dst)) = (read_jstring(&mut env, &src_dir), read_jstring(&mut env, &dst_zip))
        else {
            return STATUS_ERR_INPUT;
        };
        if zip_directory(Path::new(&src), Path::new(&dst)).is_ok() {
            STATUS_OK
        } else {
            STATUS_ERR_IO
        }
    }));
    res.unwrap_or(STATUS_ERR_PANIC)
}

/// Extracts an imported `.zip` bundle with path-traversal and size guards.
#[no_mangle]
pub extern "system" fn Java_dev_turn3d_capture_bridge_NativeScanCore_nativeUnzipBundleSafe(
    mut env: JNIEnv<'_>,
    _class: JClass<'_>,
    src_zip: JString<'_>,
    dst_dir: JString<'_>,
    max_bytes: jlong,
) -> jint {
    let res = catch_unwind(AssertUnwindSafe(|| -> jint {
        if max_bytes <= 0 {
            return STATUS_ERR_INPUT;
        }
        let (Some(src), Some(dst)) = (read_jstring(&mut env, &src_zip), read_jstring(&mut env, &dst_dir))
        else {
            return STATUS_ERR_INPUT;
        };
        if unzip_safe(Path::new(&src), Path::new(&dst), max_bytes as u64).is_ok() {
            STATUS_OK
        } else {
            STATUS_ERR_IO
        }
    }));
    res.unwrap_or(STATUS_ERR_PANIC)
}

/// Generates a synthetic Pixel 9 room bundle directly on-device for smoke testing.
#[no_mangle]
pub extern "system" fn Java_dev_turn3d_capture_bridge_NativeScanCore_nativeBuildSampleBundle(
    mut env: JNIEnv<'_>,
    _class: JClass<'_>,
    out_dir: JString<'_>,
) -> jint {
    let res = catch_unwind(AssertUnwindSafe(|| -> jint {
        let Some(dir) = read_jstring(&mut env, &out_dir) else {
            return STATUS_ERR_INPUT;
        };
        if generate_sample_bundle(Path::new(&dir)).is_ok() {
            STATUS_OK
        } else {
            STATUS_ERR_IO
        }
    }));
    res.unwrap_or(STATUS_ERR_PANIC)
}
