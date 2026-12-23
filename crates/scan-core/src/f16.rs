//! Pure IEEE-754 binary16 conversion and raw DEFLATE (`.f16z`) depth codec.

use crate::{Result, ScanError};

/// Converts an `f32` value to IEEE-754 binary16 bits (round-to-nearest-even).
pub fn f32_to_f16(v: f32) -> u16 {
    let bits = v.to_bits();
    let sign = ((bits >> 16) & 0x8000) as u16;
    let exp = ((bits >> 23) & 0xFF) as i32;
    let frac = bits & 0x007F_FFFF;

    if exp == 0xFF {
        // NaN or Inf
        if frac != 0 {
            return sign | 0x7E00;
        }
        return sign | 0x7C00;
    }

    let new_exp = exp - 127 + 15;
    if new_exp >= 31 {
        return sign | 0x7C00; // overflow -> +/- Inf
    }
    if new_exp <= 0 {
        if new_exp < -10 {
            return sign; // underflow -> +/- 0
        }
        // Subnormal binary16
        let mant = frac | 0x0080_0000;
        let shift = (14 - new_exp) as u32;
        let half_mant = (mant >> shift) + ((mant >> shift.saturating_sub(1)) & 1);
        return sign | (half_mant as u16);
    }

    let half_exp = (new_exp as u16) << 10;
    let round_bit = (frac >> 12) & 1;
    let half_frac = ((frac >> 13) as u16).saturating_add(round_bit as u16);
    if half_frac >= 0x0400 {
        // Carry into exponent
        let carried_exp = (new_exp + 1) as u16;
        if carried_exp >= 31 {
            sign | 0x7C00
        } else {
            sign | (carried_exp << 10)
        }
    } else {
        sign | half_exp | half_frac
    }
}

/// Converts IEEE-754 binary16 bits back to `f32`.
pub fn f16_to_f32(bits: u16) -> f32 {
    let sign = ((bits & 0x8000) as u32) << 16;
    let exp = ((bits >> 10) & 0x1F) as u32;
    let frac = (bits & 0x03FF) as u32;

    let out = if exp == 0 {
        if frac == 0 {
            sign
        } else {
            // Normalize subnormal
            let mut e: i32 = -14;
            let mut m = frac;
            while (m & 0x0400) == 0 {
                m <<= 1;
                e -= 1;
            }
            m &= 0x03FF;
            let f_exp = ((e + 127) as u32) << 23;
            sign | f_exp | (m << 13)
        }
    } else if exp == 0x1F {
        if frac == 0 {
            sign | 0x7F80_0000
        } else {
            sign | 0x7FC0_0000
        }
    } else {
        let f_exp = (exp + 112) << 23;
        sign | f_exp | (frac << 13)
    };
    f32::from_bits(out)
}

/// Converts an ARCore millimeter depth sample with confidence gating into meters.
/// Returns `0.0` for invalid, low-confidence, or out-of-range samples.
pub fn arcore_mm_to_meters(mm: u16, confidence: u8, min_conf: u8, min_m: f32, max_m: f32) -> f32 {
    if mm == 0 || confidence < min_conf {
        return 0.0;
    }
    let m = f32::from(mm) / 1000.0;
    if !m.is_finite() || m < min_m || m > max_m {
        return 0.0;
    }
    m
}

/// Encodes millimeter depth pixels into raw-DEFLATE little-endian Float16 meters (`.f16z`).
pub fn encode_depth_f16z(
    depth_mm: &[u16],
    width: usize,
    height: usize,
    min_m: f32,
    max_m: f32,
) -> Result<Vec<u8>> {
    let expected = width
        .checked_mul(height)
        .ok_or_else(|| ScanError::Bounds("depth dimensions overflow".to_string()))?;
    if depth_mm.len() != expected {
        return Err(ScanError::InvalidInput(format!(
            "depth length {} != {}x{}",
            depth_mm.len(),
            width,
            height
        )));
    }
    let byte_len = expected
        .checked_mul(2)
        .ok_or_else(|| ScanError::Bounds("depth byte length overflow".to_string()))?;
    let mut raw = Vec::with_capacity(byte_len);
    for &mm in depth_mm {
        let m = arcore_mm_to_meters(mm, 255, 0, min_m, max_m);
        raw.extend_from_slice(&f32_to_f16(m).to_le_bytes());
    }
    Ok(miniz_oxide::deflate::compress_to_vec(&raw, 6))
}

/// Decodes raw-DEFLATE little-endian Float16 meters (`.f16z`) with strict size limits.
pub fn decode_depth_f16z(data: &[u8], width: usize, height: usize) -> Result<Vec<f32>> {
    let expected_pixels = width
        .checked_mul(height)
        .ok_or_else(|| ScanError::Bounds("depth dimensions overflow".to_string()))?;
    let expected_bytes = expected_pixels
        .checked_mul(2)
        .ok_or_else(|| ScanError::Bounds("depth byte length overflow".to_string()))?;
    let raw = miniz_oxide::inflate::decompress_to_vec_with_limit(data, expected_bytes)
        .map_err(|e| ScanError::Codec(format!("f16z inflate failed: {e:?}")))?;
    if raw.len() != expected_bytes {
        return Err(ScanError::Codec(format!(
            "f16z payload {} bytes != expected {}",
            raw.len(),
            expected_bytes
        )));
    }
    let mut out = Vec::with_capacity(expected_pixels);
    let (pairs, _) = raw.as_chunks::<2>();
    for &[lo, hi] in pairs {
        let v = f16_to_f32(u16::from_le_bytes([lo, hi]));
        out.push(if v.is_finite() && v >= 0.0 { v } else { 0.0 });
    }
    Ok(out)
}
