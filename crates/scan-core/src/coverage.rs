//! Honest Photo Detail coverage scoring on observed mesh vertices (capped at `2.0`).

use crate::math::{col_major_to_mat4, project_world_point};
use glam::Vec3;

/// Tracks per-vertex photographic coverage without inflating unobserved backfaces.
#[derive(Debug, Default, Clone)]
pub struct CoverageTracker {
    scores: Vec<f32>,
    observed: Vec<bool>,
}

impl CoverageTracker {
    /// Creates a new tracker for `vertex_count` vertices.
    pub fn new(vertex_count: usize) -> Self {
        Self {
            scores: vec![0.0; vertex_count],
            observed: vec![false; vertex_count],
        }
    }

    /// Updates vertex coverage scores from one posed photo observation.
    #[allow(clippy::too_many_arguments)]
    pub fn observe_photo(
        &mut self,
        positions: &[[f32; 3]],
        normals: &[[f32; 3]],
        cam_to_world: &[f32; 16],
        intrinsics: &[f32; 9],
        width: u32,
        height: u32,
        blur_pixels: f32,
    ) {
        let count = positions.len().min(normals.len()).min(self.scores.len());
        let cam_pos = col_major_to_mat4(cam_to_world).w_axis.truncate();
        let fx = intrinsics[0].max(1.0);
        let sharpness = if blur_pixels <= 1.5 {
            1.0
        } else {
            (1.0 - (blur_pixels - 1.5) / 6.0).max(0.3)
        };
        let w_f = width as f32;
        let h_f = height as f32;

        for i in 0..count {
            let Some(&pos_arr) = positions.get(i) else { continue };
            let Some(&n_arr) = normals.get(i) else { continue };
            let Some(score_slot) = self.scores.get_mut(i) else { continue };
            let Some(obs_slot) = self.observed.get_mut(i) else { continue };
            if *score_slot >= 2.0 {
                continue;
            }
            let Some(uvd) = project_world_point(pos_arr, cam_to_world, intrinsics) else {
                continue;
            };
            let [u, v, d] = uvd;
            if d < 0.15 || d > 4.5 || u < 1.0 || u >= w_f - 1.0 || v < 1.0 || v >= h_f - 1.0 {
                continue;
            }
            let to_cam = cam_pos - Vec3::from_array(pos_arr);
            let dist = to_cam.length();
            if dist < 1e-4 {
                continue;
            }
            let cos = Vec3::from_array(n_arr).dot(to_cam / dist);
            if cos <= 0.15 {
                continue;
            }
            *obs_slot = true;
            // Normalized quality score where a clear close-to-mid frontal shot reaches >= 1.0
            let q = cos * (fx / (dist * 320.0)) * sharpness;
            if q.is_finite() && q > *score_slot {
                *score_slot = q.min(2.0);
            }
        }
    }

    /// Fraction `[0, 1]` of *observed* vertices with useful sharp photography (`>= 0.8`).
    pub fn photo_detail_fraction(&self) -> f32 {
        let mut obs = 0usize;
        let mut good = 0usize;
        for (&is_obs, &score) in self.observed.iter().zip(self.scores.iter()) {
            if is_obs {
                obs += 1;
                if score >= 0.8 {
                    good += 1;
                }
            }
        }
        if obs == 0 {
            0.0
        } else {
            good as f32 / obs as f32
        }
    }

    /// Returns the capped coverage score `[0.0, 2.0]` for vertex `index`.
    pub fn score(&self, index: usize) -> f32 {
        self.scores.get(index).copied().unwrap_or(0.0)
    }

    /// Returns all vertex scores.
    pub fn scores(&self) -> &[f32] {
        &self.scores
    }

    /// Maps coverage score `[0, 2]` to RGB bands (slate-red unseen -> amber partial -> emerald good).
    pub fn vertex_coverage_rgb(score: f32) -> [u8; 3] {
        let s = score.clamp(0.0, 2.0);
        if s < 0.25 {
            [196, 72, 62]
        } else if s < 0.8 {
            [217, 130, 24]
        } else if s < 1.35 {
            [62, 168, 118]
        } else {
            [29, 99, 184]
        }
    }
}
