//! Lightweight sparse-voxel TSDF fusion and pure-Rust Naive Surface Nets extraction.

use crate::math::{col_major_to_mat4, project_world_point};
use crate::models::{CaptureMode, MeshData, PhotoRecord};
use crate::{Result, ScanError};
use glam::{Vec3, Vec4};
use std::collections::HashMap;
use std::path::Path;

/// Depth fusion settings tuned per capture mode.
#[derive(Debug, Clone, Copy)]
pub struct TsdfConfig {
    /// Voxel edge length in meters.
    pub voxel_size: f32,
    /// Signed distance truncation band in meters.
    pub trunc_dist: f32,
    /// Minimum valid depth in meters.
    pub min_depth: f32,
    /// Maximum valid depth in meters.
    pub max_depth: f32,
    /// Minimum confidence (`0..=255`).
    pub min_confidence: u8,
    /// Optional pixel stride for faster mobile preview fusion (`1` = full resolution).
    pub pixel_stride: usize,
}

impl TsdfConfig {
    /// Defaults tuned for Pixel 9 indoor room scanning.
    pub fn for_mode(mode: CaptureMode) -> Self {
        match mode {
            CaptureMode::Room => Self {
                voxel_size: 0.04,
                trunc_dist: 0.14,
                min_depth: 0.25,
                max_depth: 4.5,
                min_confidence: 64,
                pixel_stride: 1,
            },
            CaptureMode::Object => Self {
                voxel_size: 0.015,
                trunc_dist: 0.06,
                min_depth: 0.15,
                max_depth: 1.5,
                min_confidence: 80,
                pixel_stride: 1,
            },
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct Voxel {
    tsdf: f32,
    weight: f32,
}

/// Sparse-voxel TSDF accumulator allocating memory only near observed surfaces.
#[derive(Debug, Default)]
pub struct TsdfVolume {
    config: TsdfConfig,
    voxels: HashMap<[i32; 3], Voxel>,
}

impl Default for TsdfConfig {
    fn default() -> Self {
        Self::for_mode(CaptureMode::Room)
    }
}

impl TsdfVolume {
    /// Creates an empty TSDF volume with the given configuration.
    pub fn new(config: TsdfConfig) -> Self {
        Self { config, voxels: HashMap::new() }
    }

    /// Number of allocated sparse voxels.
    pub fn voxel_count(&self) -> usize {
        self.voxels.len()
    }

    /// Integrates one depth frame by marching along each valid camera ray inside the truncation band.
    pub fn integrate_depth(
        &mut self,
        depth_m: &[f32],
        confidence: Option<&[u8]>,
        width: usize,
        height: usize,
        cam_to_world: &[f32; 16],
        intrinsics: &[f32; 9],
    ) -> Result<usize> {
        let expected = width
            .checked_mul(height)
            .ok_or_else(|| ScanError::Bounds("depth frame dimensions overflow".to_string()))?;
        if depth_m.len() != expected {
            return Err(ScanError::InvalidInput("depth slice length mismatch".to_string()));
        }
        let fx = intrinsics[0];
        let fy = intrinsics[4];
        let cx = intrinsics[6];
        let cy = intrinsics[7];
        if fx <= 1e-3 || fy <= 1e-3 || !fx.is_finite() || !fy.is_finite() {
            return Err(ScanError::Bounds("invalid depth intrinsics".to_string()));
        }
        let vs = self.config.voxel_size.max(0.005);
        let trunc = self.config.trunc_dist.max(vs * 1.5);
        let mat = col_major_to_mat4(cam_to_world);
        if mat.determinant().abs() < 1e-8 {
            return Err(ScanError::Bounds("singular camera pose".to_string()));
        }
        let cam_origin = mat.w_axis.truncate();
        let stride = self.config.pixel_stride.max(1);
        let step = vs * 0.75;
        let inv_vs = 1.0 / vs;

        let mut updated = 0usize;
        let mut y = 0usize;
        while y < height {
            let mut x = 0usize;
            while x < width {
                let idx = y * width + x;
                let z = depth_m.get(idx).copied().unwrap_or(0.0);
                let conf_ok = confidence
                    .and_then(|c| c.get(idx).copied())
                    .is_none_or(|c| c >= self.config.min_confidence);
                if conf_ok
                    && z.is_finite()
                    && z >= self.config.min_depth
                    && z <= self.config.max_depth
                {
                    let rx = (x as f32 - cx) / fx;
                    let ry = -(y as f32 - cy) / fy;
                    // Camera looks down -Z, ray direction in camera space is (rx, ry, -1)
                    let dir_cam = Vec4::new(rx, ry, -1.0, 0.0);
                    let dir_world = (mat * dir_cam).truncate();
                    let ray_len = dir_world.length();
                    if ray_len > 1e-5 {
                        let ray_unit = dir_world / ray_len;
                        let surface_t = z * ray_len;
                        let t_start = (surface_t - trunc).max(0.05);
                        let t_end = surface_t + trunc;
                        let mut t = t_start;
                        while t <= t_end {
                            let wp = cam_origin + ray_unit * t;
                            let key = [
                                (wp.x * inv_vs).floor() as i32,
                                (wp.y * inv_vs).floor() as i32,
                                (wp.z * inv_vs).floor() as i32,
                            ];
                            // Positive in front of surface, negative behind surface
                            let voxel_center = Vec3::new(
                                (key[0] as f32 + 0.5) * vs,
                                (key[1] as f32 + 0.5) * vs,
                                (key[2] as f32 + 0.5) * vs,
                            );
                            let along_cam_z = -((mat.inverse()
                                * Vec4::new(voxel_center.x, voxel_center.y, voxel_center.z, 1.0))
                            .z);
                            let sdf = z - along_cam_z;
                            if sdf >= -trunc && sdf <= trunc {
                                let norm_sdf = (sdf / trunc).clamp(-1.0, 1.0);
                                let entry = self.voxels.entry(key).or_insert(Voxel {
                                    tsdf: norm_sdf,
                                    weight: 0.0,
                                });
                                let new_w = (entry.weight + 1.0).min(64.0);
                                entry.tsdf = (entry.tsdf * entry.weight + norm_sdf) / new_w;
                                entry.weight = new_w;
                                updated += 1;
                            }
                            t += step;
                        }
                    }
                }
                x += stride;
            }
            y += stride;
        }
        Ok(updated)
    }

    fn get_sdf(&self, k: [i32; 3]) -> Option<f32> {
        let v = self.voxels.get(&k)?;
        if v.weight >= 1.0 && v.tsdf.is_finite() {
            Some(v.tsdf)
        } else {
            None
        }
    }

    /// Extracts a smooth triangle mesh using Naive Surface Nets over sparse zero-crossings.
    pub fn extract_surface_mesh(&self) -> Result<MeshData> {
        let vs = self.config.voxel_size.max(0.005);
        const CORNER_OFFSETS: [[i32; 3]; 8] = [
            [0, 0, 0],
            [1, 0, 0],
            [0, 1, 0],
            [1, 1, 0],
            [0, 0, 1],
            [1, 0, 1],
            [0, 1, 1],
            [1, 1, 1],
        ];
        const CUBE_EDGES: [(usize, usize); 12] = [
            (0, 1),
            (2, 3),
            (4, 5),
            (6, 7),
            (0, 2),
            (1, 3),
            (4, 6),
            (5, 7),
            (0, 4),
            (1, 5),
            (2, 6),
            (3, 7),
        ];

        // Track every candidate cell adjacent to any observed voxel
        let mut cell_to_vert: HashMap<[i32; 3], u32> = HashMap::new();
        let mut positions: Vec<[f32; 3]> = Vec::new();
        let mut seen_cells: HashMap<[i32; 3], ()> = HashMap::new();

        for &key in self.voxels.keys() {
            for dx in -1..=0 {
                for dy in -1..=0 {
                    for dz in -1..=0 {
                        seen_cells.insert([key[0] + dx, key[1] + dy, key[2] + dz], ());
                    }
                }
            }
        }

        for cell in seen_cells.into_keys() {
            let mut vals = [0.0_f32; 8];
            let mut all_present = true;
            let mut has_neg = false;
            let mut has_pos = false;
            for (ci, off) in CORNER_OFFSETS.iter().enumerate() {
                let ck = [cell[0] + off[0], cell[1] + off[1], cell[2] + off[2]];
                if let Some(s) = self.get_sdf(ck) {
                    if let Some(slot) = vals.get_mut(ci) {
                        *slot = s;
                    }
                    if s <= 0.0 {
                        has_neg = true;
                    } else {
                        has_pos = true;
                    }
                } else {
                    all_present = false;
                    break;
                }
            }
            if !all_present || !has_neg || !has_pos {
                continue;
            }
            let mut acc = Vec3::ZERO;
            let mut crossings = 0usize;
            for &(a, b) in &CUBE_EDGES {
                let (Some(&sa), Some(&sb)) = (vals.get(a), vals.get(b)) else { continue };
                if (sa <= 0.0) == (sb <= 0.0) {
                    continue;
                }
                let denom = sa - sb;
                let t = if denom.abs() > 1e-6 {
                    (sa / denom).clamp(0.0, 1.0)
                } else {
                    0.5
                };
                let (Some(&oa), Some(&ob)) = (CORNER_OFFSETS.get(a), CORNER_OFFSETS.get(b)) else {
                    continue;
                };
                let pa = Vec3::new(oa[0] as f32, oa[1] as f32, oa[2] as f32);
                let pb = Vec3::new(ob[0] as f32, ob[1] as f32, ob[2] as f32);
                acc += pa + (pb - pa) * t;
                crossings += 1;
            }
            if crossings == 0 {
                continue;
            }
            let local = acc / (crossings as f32);
            let wp = [
                (cell[0] as f32 + 0.5 + local.x) * vs,
                (cell[1] as f32 + 0.5 + local.y) * vs,
                (cell[2] as f32 + 0.5 + local.z) * vs,
            ];
            let Ok(v_idx) = u32::try_from(positions.len()) else {
                return Err(ScanError::Bounds("mesh vertex count exceeded u32".to_string()));
            };
            positions.push(wp);
            cell_to_vert.insert(cell, v_idx);
        }

        // Emit oriented quads across sign-changing interior grid edges
        let mut faces: Vec<[u32; 3]> = Vec::new();
        for &cell in cell_to_vert.keys() {
            let [x, y, z] = cell;
            // Edge along +X: (x+1,y,z) -> check sign flip against (x,y,z)
            let axes: [([i32; 3], [[i32; 3]; 4]); 3] = [
                (
                    [x + 1, y, z],
                    [[x, y - 1, z - 1], [x, y, z - 1], [x, y, z], [x, y - 1, z]],
                ),
                (
                    [x, y + 1, z],
                    [[x - 1, y, z - 1], [x - 1, y, z], [x, y, z], [x, y, z - 1]],
                ),
                (
                    [x, y, z + 1],
                    [[x - 1, y - 1, z], [x, y - 1, z], [x, y, z], [x - 1, y, z]],
                ),
            ];
            let Some(s0) = self.get_sdf([x, y, z]) else { continue };
            for (neighbor, quad_cells) in axes {
                let Some(s1) = self.get_sdf(neighbor) else { continue };
                if (s0 <= 0.0) == (s1 <= 0.0) {
                    continue;
                }
                let (Some(&v0), Some(&v1), Some(&v2), Some(&v3)) = (
                    cell_to_vert.get(&quad_cells[0]),
                    cell_to_vert.get(&quad_cells[1]),
                    cell_to_vert.get(&quad_cells[2]),
                    cell_to_vert.get(&quad_cells[3]),
                ) else {
                    continue;
                };
                if s0 > 0.0 {
                    // Normal points toward s0 (positive SDF / camera side)
                    faces.push([v0, v2, v1]);
                    faces.push([v0, v3, v2]);
                } else {
                    faces.push([v0, v1, v2]);
                    faces.push([v0, v2, v3]);
                }
            }
        }

        let normals = compute_vertex_normals(&positions, &faces);
        let v_len = positions.len();
        let f_len = faces.len();
        Ok(MeshData {
            positions,
            normals,
            coverage: vec![0.0; v_len],
            colors: vec![[176, 180, 186]; v_len],
            uvs: Vec::new(),
            in_room: vec![1; v_len],
            faces,
            face_classes: vec![0; f_len],
        })
    }
}

/// Computes area-weighted unit vertex normals from face winding.
pub fn compute_vertex_normals(positions: &[[f32; 3]], faces: &[[u32; 3]]) -> Vec<[f32; 3]> {
    let mut acc = vec![Vec3::ZERO; positions.len()];
    for &tri in faces {
        let (Some(&p0), Some(&p1), Some(&p2)) = (
            positions.get(tri[0] as usize),
            positions.get(tri[1] as usize),
            positions.get(tri[2] as usize),
        ) else {
            continue;
        };
        let e1 = Vec3::from_array(p1) - Vec3::from_array(p0);
        let e2 = Vec3::from_array(p2) - Vec3::from_array(p0);
        let n = e1.cross(e2);
        for idx in tri {
            if let Some(slot) = acc.get_mut(idx as usize) {
                *slot += n;
            }
        }
    }
    acc.into_iter()
        .map(|n| {
            let l = n.length();
            if l > 1e-6 {
                (n / l).to_array()
            } else {
                [0.0, 1.0, 0.0]
            }
        })
        .collect()
}

/// Edge-preserving bilateral filter suppressing flying stereo depth outliers.
pub fn bilateral_depth_filter(
    depth: &[f32],
    width: usize,
    height: usize,
    sigma_depth: f32,
) -> Vec<f32> {
    if depth.len() != width.saturating_mul(height) || width < 3 || height < 3 {
        return depth.to_vec();
    }
    let sigma = sigma_depth.max(0.005);
    let inv_2s2 = 1.0 / (2.0 * sigma * sigma);
    let mut out = vec![0.0_f32; depth.len()];
    for y in 0..height {
        for x in 0..width {
            let idx = y * width + x;
            let center = depth.get(idx).copied().unwrap_or(0.0);
            if center <= 0.0 || !center.is_finite() {
                continue;
            }
            let mut sum = 0.0_f32;
            let mut w_sum = 0.0_f32;
            let y0 = y.saturating_sub(1);
            let y1 = (y + 1).min(height - 1);
            let x0 = x.saturating_sub(1);
            let x1 = (x + 1).min(width - 1);
            for ny in y0..=y1 {
                for nx in x0..=x1 {
                    let v = depth.get(ny * width + nx).copied().unwrap_or(0.0);
                    if v <= 0.0 || !v.is_finite() {
                        continue;
                    }
                    let diff = v - center;
                    let w = (-(diff * diff) * inv_2s2).exp();
                    sum += v * w;
                    w_sum += w;
                }
            }
            if let Some(slot) = out.get_mut(idx) {
                *slot = if w_sum > 1e-6 { sum / w_sum } else { center };
            }
        }
    }
    out
}

/// Colors mesh vertices from the best sharp, frontal photo observation in `bundle_dir`.
pub fn color_mesh_from_photos(
    mesh: &mut MeshData,
    bundle_dir: &Path,
    photos: &[PhotoRecord],
) -> Result<f32> {
    let v_len = mesh.positions.len();
    if v_len == 0 {
        return Ok(0.0);
    }
    mesh.colors.resize(v_len, [176, 180, 186]);
    mesh.coverage.resize(v_len, 0.0);
    let mut best_score = vec![0.0_f32; v_len];

    for ph in photos {
        let Ok(rel_photo) = crate::safe_zip::validate_archive_entry_path(&ph.file) else {
            continue;
        };
        let img_path = bundle_dir.join(rel_photo);
        if !img_path.exists() {
            continue;
        }
        let Ok(img) = image::open(&img_path) else {
            continue;
        };
        let rgb = img.to_rgb8();
        let (iw, ih) = rgb.dimensions();
        if iw == 0 || ih == 0 {
            continue;
        }
        let cam_pos = col_major_to_mat4(&ph.transform).w_axis.truncate();
        let fx = ph.intrinsics[0].max(1.0);
        let blur = ph.blur_pixels.unwrap_or(0.0);
        let sharp = if blur <= 1.5 {
            1.0
        } else {
            (1.0 - (blur - 1.5) / 6.0).max(0.3)
        };

        for i in 0..v_len {
            let (Some(&pos), Some(&norm)) = (mesh.positions.get(i), mesh.normals.get(i)) else {
                continue;
            };
            let Some(uvd) = project_world_point(pos, &ph.transform, &ph.intrinsics) else {
                continue;
            };
            let [u, v, d] = uvd;
            if d < 0.2 || d > 5.0 || u < 1.0 || u >= (iw - 1) as f32 || v < 1.0 || v >= (ih - 1) as f32 {
                continue;
            }
            let to_cam = cam_pos - Vec3::from_array(pos);
            let dist = to_cam.length();
            if dist < 1e-4 {
                continue;
            }
            let cos = Vec3::from_array(norm).dot(to_cam / dist);
            if cos <= 0.15 {
                continue;
            }
            let score = cos * (fx / (dist * 320.0)) * sharp;
            let best_slot = best_score.get_mut(i);
            if let Some(best) = best_slot {
                if score > *best {
                    *best = score;
                    let px = rgb.get_pixel(u.round() as u32, v.round() as u32);
                    if let Some(c_slot) = mesh.colors.get_mut(i) {
                        *c_slot = px.0;
                    }
                    if let Some(cov_slot) = mesh.coverage.get_mut(i) {
                        *cov_slot = score.min(2.0);
                    }
                }
            }
        }
    }

    let colored = best_score.iter().filter(|&&s| s > 0.0).count();
    Ok(colored as f32 / v_len as f32)
}
