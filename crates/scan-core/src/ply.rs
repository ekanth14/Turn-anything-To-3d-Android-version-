//! Binary little-endian PLY writer and reader matching `house-capture/5` layout:
//! - vertex (32 bytes): `x y z nx ny nz coverage` (f32 LE) + `red green blue inroom` (u8)
//! - face   (14 bytes): `count=3` (u8) + `i0 i1 i2` (u32 LE) + `class` (u8)

use crate::models::MeshData;
use crate::{Result, ScanError};

const VERTEX_STRIDE: usize = 32;
const FACE_STRIDE: usize = 14;

/// Serializes `MeshData` into binary little-endian PLY bytes.
pub fn write_ply_bytes(mesh: &MeshData) -> Result<Vec<u8>> {
    let v_count = mesh.positions.len();
    let f_count = mesh.faces.len();
    let header = format!(
        "ply\n\
         format binary_little_endian 1.0\n\
         element vertex {v_count}\n\
         property float x\n\
         property float y\n\
         property float z\n\
         property float nx\n\
         property float ny\n\
         property float nz\n\
         property float coverage\n\
         property uchar red\n\
         property uchar green\n\
         property uchar blue\n\
         property uchar inroom\n\
         element face {f_count}\n\
         property list uchar uint vertex_indices\n\
         property uchar class\n\
         end_header\n"
    );
    let v_bytes = v_count
        .checked_mul(VERTEX_STRIDE)
        .ok_or_else(|| ScanError::Bounds("PLY vertex buffer overflow".to_string()))?;
    let f_bytes = f_count
        .checked_mul(FACE_STRIDE)
        .ok_or_else(|| ScanError::Bounds("PLY face buffer overflow".to_string()))?;
    let total = header
        .len()
        .checked_add(v_bytes)
        .and_then(|n| n.checked_add(f_bytes))
        .ok_or_else(|| ScanError::Bounds("PLY total size overflow".to_string()))?;

    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(header.as_bytes());
    for i in 0..v_count {
        let pos = mesh.positions.get(i).copied().unwrap_or([0.0; 3]);
        let norm = mesh.normals.get(i).copied().unwrap_or([0.0, 1.0, 0.0]);
        let cov = mesh.coverage.get(i).copied().unwrap_or(0.0);
        let col = mesh.colors.get(i).copied().unwrap_or([180, 180, 180]);
        let in_r = mesh.in_room.get(i).copied().unwrap_or(1);
        for c in pos {
            out.extend_from_slice(&c.to_le_bytes());
        }
        for c in norm {
            out.extend_from_slice(&c.to_le_bytes());
        }
        out.extend_from_slice(&cov.to_le_bytes());
        out.extend_from_slice(&col);
        out.push(in_r);
    }
    for (fi, &tri) in mesh.faces.iter().enumerate() {
        for &idx in &tri {
            if (idx as usize) >= v_count {
                return Err(ScanError::Bounds(format!(
                    "face {fi} index {idx} >= vertex count {v_count}"
                )));
            }
        }
        out.push(3);
        for idx in tri {
            out.extend_from_slice(&idx.to_le_bytes());
        }
        out.push(mesh.face_classes.get(fi).copied().unwrap_or(0));
    }
    Ok(out)
}

fn read_f32_le(slice: &[u8], offset: usize) -> Result<f32> {
    let end = offset
        .checked_add(4)
        .ok_or_else(|| ScanError::Bounds("PLY f32 offset overflow".to_string()))?;
    let bytes = slice
        .get(offset..end)
        .ok_or_else(|| ScanError::InvalidInput("truncated PLY float".to_string()))?;
    let arr: [u8; 4] = bytes
        .try_into()
        .map_err(|_| ScanError::InvalidInput("bad PLY float width".to_string()))?;
    let val = f32::from_le_bytes(arr);
    if !val.is_finite() {
        return Err(ScanError::Bounds("non-finite float in PLY".to_string()));
    }
    Ok(val)
}

fn read_u32_le(slice: &[u8], offset: usize) -> Result<u32> {
    let end = offset
        .checked_add(4)
        .ok_or_else(|| ScanError::Bounds("PLY u32 offset overflow".to_string()))?;
    let bytes = slice
        .get(offset..end)
        .ok_or_else(|| ScanError::InvalidInput("truncated PLY u32".to_string()))?;
    let arr: [u8; 4] = bytes
        .try_into()
        .map_err(|_| ScanError::InvalidInput("bad PLY u32 width".to_string()))?;
    Ok(u32::from_le_bytes(arr))
}

/// Parses binary little-endian PLY bytes produced by `write_ply_bytes` or `house-capture/5`.
pub fn read_ply_bytes(bytes: &[u8]) -> Result<MeshData> {
    let marker = b"end_header\n";
    let header_end = bytes
        .windows(marker.len())
        .position(|w| w == marker)
        .map(|pos| pos + marker.len())
        .ok_or_else(|| ScanError::InvalidInput("missing PLY end_header".to_string()))?;
    let header_bytes = bytes
        .get(..header_end)
        .ok_or_else(|| ScanError::InvalidInput("invalid PLY header bounds".to_string()))?;
    let header = std::str::from_utf8(header_bytes)
        .map_err(|_| ScanError::InvalidInput("non-UTF8 PLY header".to_string()))?;
    if !header.starts_with("ply\n") || !header.contains("format binary_little_endian") {
        return Err(ScanError::InvalidInput(
            "only binary_little_endian PLY is supported".to_string(),
        ));
    }

    let mut v_count = 0usize;
    let mut f_count = 0usize;
    for line in header.lines() {
        let mut parts = line.split_whitespace();
        if parts.next() == Some("element") {
            let kind = parts.next();
            let count = parts
                .next()
                .ok_or_else(|| ScanError::InvalidInput("missing PLY element count".to_string()))?
                .parse::<usize>()
                .map_err(|_| ScanError::InvalidInput("bad PLY element count".to_string()))?;
            match kind {
                Some("vertex") => v_count = count,
                Some("face") => f_count = count,
                _ => {}
            }
        }
    }

    let payload = bytes
        .get(header_end..)
        .ok_or_else(|| ScanError::InvalidInput("missing PLY payload".to_string()))?;
    let need_v = v_count
        .checked_mul(VERTEX_STRIDE)
        .ok_or_else(|| ScanError::Bounds("PLY vertex count overflow".to_string()))?;
    let need_f = f_count
        .checked_mul(FACE_STRIDE)
        .ok_or_else(|| ScanError::Bounds("PLY face count overflow".to_string()))?;
    let need_total = need_v
        .checked_add(need_f)
        .ok_or_else(|| ScanError::Bounds("PLY payload overflow".to_string()))?;
    if payload.len() < need_total {
        return Err(ScanError::InvalidInput("truncated PLY payload".to_string()));
    }

    let mut mesh = MeshData::default();
    mesh.positions.reserve(v_count);
    mesh.normals.reserve(v_count);
    mesh.coverage.reserve(v_count);
    mesh.colors.reserve(v_count);
    mesh.in_room.reserve(v_count);

    for i in 0..v_count {
        let base = i * VERTEX_STRIDE;
        let x = read_f32_le(payload, base)?;
        let y = read_f32_le(payload, base + 4)?;
        let z = read_f32_le(payload, base + 8)?;
        let nx = read_f32_le(payload, base + 12)?;
        let ny = read_f32_le(payload, base + 16)?;
        let nz = read_f32_le(payload, base + 20)?;
        let cov = read_f32_le(payload, base + 24)?;
        let r = payload.get(base + 28).copied().unwrap_or(180);
        let g = payload.get(base + 29).copied().unwrap_or(180);
        let b = payload.get(base + 30).copied().unwrap_or(180);
        let in_r = payload.get(base + 31).copied().unwrap_or(1);
        mesh.positions.push([x, y, z]);
        mesh.normals.push([nx, ny, nz]);
        mesh.coverage.push(cov);
        mesh.colors.push([r, g, b]);
        mesh.in_room.push(in_r);
    }

    mesh.faces.reserve(f_count);
    mesh.face_classes.reserve(f_count);
    for fi in 0..f_count {
        let base = need_v + fi * FACE_STRIDE;
        let cnt = payload.get(base).copied().unwrap_or(0);
        if cnt != 3 {
            return Err(ScanError::InvalidInput(format!(
                "only triangle faces supported, got {cnt}"
            )));
        }
        let i0 = read_u32_le(payload, base + 1)?;
        let i1 = read_u32_le(payload, base + 5)?;
        let i2 = read_u32_le(payload, base + 9)?;
        if (i0 as usize) >= v_count || (i1 as usize) >= v_count || (i2 as usize) >= v_count {
            return Err(ScanError::Bounds("PLY face index out of bounds".to_string()));
        }
        let cls = payload.get(base + 13).copied().unwrap_or(0);
        mesh.faces.push([i0, i1, i2]);
        mesh.face_classes.push(cls);
    }
    Ok(mesh)
}
