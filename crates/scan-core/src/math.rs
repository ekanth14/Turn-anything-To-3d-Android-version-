//! Pose, intrinsics, color-space, and Y-up <-> Blender Z-up coordinate math.

use crate::{Result, ScanError};
use glam::{Mat4, Quat, Vec3, Vec4};

fn all_finite(vals: &[f32]) -> bool {
    vals.iter().all(|v| v.is_finite())
}

/// Builds a column-major 4x4 transform from translation and `(x, y, z, w)` quaternion.
pub fn pose_to_col_major(translation: [f32; 3], quat_xyzw: [f32; 4]) -> Result<[f32; 16]> {
    if !all_finite(&translation) || !all_finite(&quat_xyzw) {
        return Err(ScanError::Bounds("non-finite pose component".to_string()));
    }
    let q = Quat::from_array(quat_xyzw);
    let len_sq = q.length_squared();
    if len_sq < 1e-8 {
        return Err(ScanError::Bounds("degenerate zero-length quaternion".to_string()));
    }
    let q_norm = q * (1.0 / len_sq.sqrt());
    let mat = Mat4::from_rotation_translation(q_norm, Vec3::from_array(translation));
    Ok(mat.to_cols_array())
}

/// Converts a column-major 4x4 array to `glam::Mat4`.
pub fn col_major_to_mat4(m: &[f32; 16]) -> Mat4 {
    Mat4::from_cols_array(m)
}

/// Converts right-handed Y-up meters (ARCore / Three.js / glTF) to Blender Z-up meters.
/// Mapping: `(x, y, z) -> (x, -z, y)` (determinant `+1`, preserves right-handedness).
pub fn y_up_to_blender_z_up(p: [f32; 3]) -> [f32; 3] {
    [p[0], -p[2], p[1]]
}

/// Converts Blender right-handed Z-up meters back to internal Y-up meters.
pub fn blender_z_up_to_y_up(p: [f32; 3]) -> [f32; 3] {
    [p[0], p[2], -p[1]]
}

/// Scales column-major 3x3 intrinsics `[fx, 0, 0, 0, fy, 0, cx, cy, 1]` to a new resolution.
pub fn scale_intrinsics(
    k: &[f32; 9],
    src_w: u32,
    src_h: u32,
    dst_w: u32,
    dst_h: u32,
) -> Result<[f32; 9]> {
    if src_w == 0 || src_h == 0 || dst_w == 0 || dst_h == 0 {
        return Err(ScanError::Bounds("image dimensions must be > 0".to_string()));
    }
    if !all_finite(k) {
        return Err(ScanError::Bounds("non-finite intrinsic value".to_string()));
    }
    let sx = dst_w as f32 / src_w as f32;
    let sy = dst_h as f32 / src_h as f32;
    Ok([k[0] * sx, 0.0, 0.0, 0.0, k[4] * sy, 0.0, k[6] * sx, k[7] * sy, 1.0])
}

/// Estimates rotational motion blur in pixels during an exposure interval.
pub fn estimate_blur_pixels(angular_vel_rad_s: [f32; 3], exposure_s: f64, focal_px: f32) -> f32 {
    if !all_finite(&angular_vel_rad_s) || !exposure_s.is_finite() || !focal_px.is_finite() {
        return 0.0;
    }
    let omega = Vec3::from_array(angular_vel_rad_s).length();
    let blur = omega * (exposure_s.max(0.0) as f32) * focal_px.max(0.0);
    if blur.is_finite() { blur } else { 0.0 }
}

/// Projects a world point into sensor pixel space `[u, v, depth_m]`.
/// Camera looks down `-Z`, `+Y` up, `+X` right (matches ARKit & ARCore image convention).
pub fn project_world_point(
    world: [f32; 3],
    cam_to_world: &[f32; 16],
    intrinsics: &[f32; 9],
) -> Option<[f32; 3]> {
    let mat = col_major_to_mat4(cam_to_world);
    if mat.determinant().abs() < 1e-8 {
        return None;
    }
    let world_to_cam = mat.inverse();
    let pc = world_to_cam * Vec4::new(world[0], world[1], world[2], 1.0);
    let d = -pc.z;
    if !d.is_finite() || d <= 1e-4 {
        return None;
    }
    let fx = intrinsics[0];
    let fy = intrinsics[4];
    let cx = intrinsics[6];
    let cy = intrinsics[7];
    let u = fx * (pc.x / d) + cx;
    let v = fy * (-pc.y / d) + cy;
    if u.is_finite() && v.is_finite() {
        Some([u, v, d])
    } else {
        None
    }
}

/// Converts sRGB channel `[0, 1]` to linear light (IEC 61966-2-1).
pub fn srgb_to_linear(c: f32) -> f32 {
    let x = c.clamp(0.0, 1.0);
    if x <= 0.04045 {
        x / 12.92
    } else {
        ((x + 0.055) / 1.055).powf(2.4)
    }
}

/// Converts linear light channel `[0, 1]` to sRGB (IEC 61966-2-1).
pub fn linear_to_srgb(c: f32) -> f32 {
    let x = c.clamp(0.0, 1.0);
    if x <= 0.003_130_8 {
        x * 12.92
    } else {
        1.055 * x.powf(1.0 / 2.4) - 0.055
    }
}

/// Computes upright vertical FOV (degrees) and aspect ratio from landscape intrinsics.
pub fn fov_and_aspect_upright(intrinsics: &[f32; 9], width: u32, height: u32) -> (f32, f32) {
    let fx = intrinsics[0].max(1.0);
    let w = width.max(1) as f32;
    let h = height.max(1) as f32;
    // Landscape horizontal FOV becomes portrait upright vertical FOV
    let fov_y = (2.0 * (w / (2.0 * fx)).atan()).to_degrees();
    let aspect = h / w;
    (fov_y, aspect)
}
