//! Pure glTF 2.0 binary (`.glb`) exporter preserving unbatched named objects for Blender.

use crate::math::{srgb_to_linear, y_up_to_blender_z_up};
use crate::models::NamedMesh;
use crate::{Result, ScanError};
use serde_json::{json, Value};

const GLB_MAGIC: u32 = 0x4654_6C67; // "glTF"
const GLB_VERSION: u32 = 2;
const CHUNK_JSON: u32 = 0x4E4F_534A; // "JSON"
const CHUNK_BIN: u32 = 0x004E_4942; // "BIN\0"

/// Summary returned by [`validate_glb_header`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GlbSummary {
    /// glTF version (must be `2`).
    pub version: u32,
    /// Declared total container length in bytes.
    pub total_length: u32,
    /// JSON chunk length in bytes.
    pub json_length: u32,
    /// Number of meshes declared in JSON.
    pub mesh_count: usize,
    /// Number of nodes declared in JSON.
    pub node_count: usize,
}

fn pad4(buf: &mut Vec<u8>, fill: u8) {
    while !buf.len().is_multiple_of(4) {
        buf.push(fill);
    }
}

fn push_f32s(bin: &mut Vec<u8>, vals: impl Iterator<Item = f32>) {
    for v in vals {
        let safe = if v.is_finite() { v } else { 0.0 };
        bin.extend_from_slice(&safe.to_le_bytes());
    }
}

/// Writes multi-object glTF 2.0 binary bytes preserving named objects and PBR factors.
pub fn write_glb_bytes(objects: &[NamedMesh], convert_to_z_up: bool) -> Result<Vec<u8>> {
    let mut bin: Vec<u8> = Vec::new();
    let mut buffer_views: Vec<Value> = Vec::new();
    let mut accessors: Vec<Value> = Vec::new();
    let mut materials: Vec<Value> = Vec::new();
    let mut meshes: Vec<Value> = Vec::new();
    let mut nodes: Vec<Value> = Vec::new();
    let mut scene_nodes: Vec<usize> = Vec::new();

    for obj in objects {
        let v_count = obj.mesh.positions.len();
        let f_count = obj.mesh.faces.len();
        if v_count == 0 || f_count == 0 {
            continue;
        }
        let has_colors = obj.mesh.colors.len() == v_count;
        let has_normals = obj.mesh.normals.len() == v_count;
        let has_uvs = obj.mesh.uvs.len() == v_count;

        let mut min_p = [f32::INFINITY; 3];
        let mut max_p = [f32::NEG_INFINITY; 3];

        // POSITION
        let pos_offset = bin.len();
        for &p_raw in &obj.mesh.positions {
            let p = if convert_to_z_up { y_up_to_blender_z_up(p_raw) } else { p_raw };
            for i in 0..3 {
                if let (Some(&c), Some(mn), Some(mx)) = (p.get(i), min_p.get_mut(i), max_p.get_mut(i)) {
                    let safe = if c.is_finite() { c } else { 0.0 };
                    *mn = mn.min(safe);
                    *mx = mx.max(safe);
                }
            }
            push_f32s(&mut bin, p.into_iter());
        }
        let pos_len = bin.len().saturating_sub(pos_offset);
        pad4(&mut bin, 0);
        let pos_bv = buffer_views.len();
        buffer_views.push(json!({
            "buffer": 0, "byteOffset": pos_offset, "byteLength": pos_len, "target": 34962
        }));
        let pos_acc = accessors.len();
        accessors.push(json!({
            "bufferView": pos_bv, "componentType": 5126, "count": v_count, "type": "VEC3",
            "min": min_p, "max": max_p
        }));

        let mut attributes = serde_json::Map::new();
        attributes.insert("POSITION".to_string(), json!(pos_acc));

        // NORMAL
        if has_normals {
            let n_offset = bin.len();
            for &n_raw in &obj.mesh.normals {
                let n = if convert_to_z_up { y_up_to_blender_z_up(n_raw) } else { n_raw };
                push_f32s(&mut bin, n.into_iter());
            }
            let n_len = bin.len().saturating_sub(n_offset);
            pad4(&mut bin, 0);
            let n_bv = buffer_views.len();
            buffer_views.push(json!({
                "buffer": 0, "byteOffset": n_offset, "byteLength": n_len, "target": 34962
            }));
            let n_acc = accessors.len();
            accessors.push(json!({
                "bufferView": n_bv, "componentType": 5126, "count": v_count, "type": "VEC3"
            }));
            attributes.insert("NORMAL".to_string(), json!(n_acc));
        }

        // COLOR_0 (linear RGB floats per glTF 2.0 spec)
        if has_colors {
            let c_offset = bin.len();
            for &rgb in &obj.mesh.colors {
                let lin = [
                    srgb_to_linear(f32::from(rgb[0]) / 255.0),
                    srgb_to_linear(f32::from(rgb[1]) / 255.0),
                    srgb_to_linear(f32::from(rgb[2]) / 255.0),
                ];
                push_f32s(&mut bin, lin.into_iter());
            }
            let c_len = bin.len().saturating_sub(c_offset);
            pad4(&mut bin, 0);
            let c_bv = buffer_views.len();
            buffer_views.push(json!({
                "buffer": 0, "byteOffset": c_offset, "byteLength": c_len, "target": 34962
            }));
            let c_acc = accessors.len();
            accessors.push(json!({
                "bufferView": c_bv, "componentType": 5126, "count": v_count, "type": "VEC3"
            }));
            attributes.insert("COLOR_0".to_string(), json!(c_acc));
        }

        // TEXCOORD_0
        if has_uvs {
            let uv_offset = bin.len();
            for &uv in &obj.mesh.uvs {
                push_f32s(&mut bin, uv.into_iter());
            }
            let uv_len = bin.len().saturating_sub(uv_offset);
            pad4(&mut bin, 0);
            let uv_bv = buffer_views.len();
            buffer_views.push(json!({
                "buffer": 0, "byteOffset": uv_offset, "byteLength": uv_len, "target": 34962
            }));
            let uv_acc = accessors.len();
            accessors.push(json!({
                "bufferView": uv_bv, "componentType": 5126, "count": v_count, "type": "VEC2"
            }));
            attributes.insert("TEXCOORD_0".to_string(), json!(uv_acc));
        }

        // INDICES
        let idx_offset = bin.len();
        for &tri in &obj.mesh.faces {
            for &idx in &tri {
                if (idx as usize) >= v_count {
                    return Err(ScanError::Bounds(format!(
                        "mesh '{}' face index {idx} >= {v_count}",
                        obj.name
                    )));
                }
                bin.extend_from_slice(&idx.to_le_bytes());
            }
        }
        let idx_len = bin.len().saturating_sub(idx_offset);
        pad4(&mut bin, 0);
        let idx_bv = buffer_views.len();
        buffer_views.push(json!({
            "buffer": 0, "byteOffset": idx_offset, "byteLength": idx_len, "target": 34963
        }));
        let idx_count = f_count
            .checked_mul(3)
            .ok_or_else(|| ScanError::Bounds("index count overflow".to_string()))?;
        let idx_acc = accessors.len();
        accessors.push(json!({
            "bufferView": idx_bv, "componentType": 5125, "count": idx_count, "type": "SCALAR"
        }));

        let mat_idx = materials.len();
        materials.push(json!({
            "name": format!("mat_{}", obj.name),
            "pbrMetallicRoughness": {
                "baseColorFactor": obj.base_color,
                "metallicFactor": obj.metallic.clamp(0.0, 1.0),
                "roughnessFactor": obj.roughness.clamp(0.0, 1.0),
            }
        }));

        let mesh_idx = meshes.len();
        meshes.push(json!({
            "name": obj.name,
            "primitives": [{
                "attributes": attributes,
                "indices": idx_acc,
                "material": mat_idx,
                "mode": 4
            }]
        }));

        let node_idx = nodes.len();
        nodes.push(json!({
            "name": obj.name,
            "mesh": mesh_idx,
            "extras": { "collection": obj.collection }
        }));
        scene_nodes.push(node_idx);
    }

    let gltf = json!({
        "asset": { "version": "2.0", "generator": "turn-anything-to-3d-scan-core" },
        "scene": 0,
        "scenes": [{ "name": "Scene", "nodes": scene_nodes }],
        "nodes": nodes,
        "meshes": meshes,
        "materials": materials,
        "accessors": accessors,
        "bufferViews": buffer_views,
        "buffers": [{ "byteLength": bin.len() }]
    });

    let mut json_bytes = serde_json::to_vec(&gltf)
        .map_err(|e| ScanError::Serialization(format!("glb json error: {e}")))?;
    pad4(&mut json_bytes, b' ');
    pad4(&mut bin, 0);

    let json_len_u32 = u32::try_from(json_bytes.len())
        .map_err(|_| ScanError::Bounds("GLB JSON exceeds u32".to_string()))?;
    let bin_len_u32 = u32::try_from(bin.len())
        .map_err(|_| ScanError::Bounds("GLB BIN exceeds u32".to_string()))?;
    let total_len = 12u32
        .checked_add(8)
        .and_then(|n| n.checked_add(json_len_u32))
        .and_then(|n| n.checked_add(8))
        .and_then(|n| n.checked_add(bin_len_u32))
        .ok_or_else(|| ScanError::Bounds("GLB container exceeds 4GB".to_string()))?;

    let mut out = Vec::with_capacity(total_len as usize);
    out.extend_from_slice(&GLB_MAGIC.to_le_bytes());
    out.extend_from_slice(&GLB_VERSION.to_le_bytes());
    out.extend_from_slice(&total_len.to_le_bytes());
    out.extend_from_slice(&json_len_u32.to_le_bytes());
    out.extend_from_slice(&CHUNK_JSON.to_le_bytes());
    out.extend_from_slice(&json_bytes);
    out.extend_from_slice(&bin_len_u32.to_le_bytes());
    out.extend_from_slice(&CHUNK_BIN.to_le_bytes());
    out.extend_from_slice(&bin);
    Ok(out)
}

fn read_u32(bytes: &[u8], offset: usize) -> Result<u32> {
    let end = offset
        .checked_add(4)
        .ok_or_else(|| ScanError::Bounds("GLB offset overflow".to_string()))?;
    let arr: [u8; 4] = bytes
        .get(offset..end)
        .ok_or_else(|| ScanError::InvalidInput("truncated GLB header".to_string()))?
        .try_into()
        .map_err(|_| ScanError::InvalidInput("invalid GLB u32 width".to_string()))?;
    Ok(u32::from_le_bytes(arr))
}

/// Validates a GLB container header and JSON chunk bounds.
pub fn validate_glb_header(bytes: &[u8]) -> Result<GlbSummary> {
    if bytes.len() < 20 {
        return Err(ScanError::InvalidInput("GLB smaller than 20 bytes".to_string()));
    }
    let magic = read_u32(bytes, 0)?;
    let version = read_u32(bytes, 4)?;
    let total_length = read_u32(bytes, 8)?;
    if magic != GLB_MAGIC || version != GLB_VERSION {
        return Err(ScanError::InvalidInput("invalid GLB magic or version".to_string()));
    }
    if (total_length as usize) != bytes.len() {
        return Err(ScanError::Bounds("GLB declared length mismatch".to_string()));
    }
    let json_length = read_u32(bytes, 12)?;
    let chunk_type = read_u32(bytes, 16)?;
    if chunk_type != CHUNK_JSON || !json_length.is_multiple_of(4) {
        return Err(ScanError::InvalidInput("first GLB chunk must be aligned JSON".to_string()));
    }
    let json_end = 20usize
        .checked_add(json_length as usize)
        .ok_or_else(|| ScanError::Bounds("GLB JSON length overflow".to_string()))?;
    let json_slice = bytes
        .get(20..json_end)
        .ok_or_else(|| ScanError::Bounds("GLB JSON chunk truncated".to_string()))?;
    let doc: Value = serde_json::from_slice(json_slice)
        .map_err(|e| ScanError::Serialization(format!("invalid GLB JSON: {e}")))?;
    let mesh_count = doc.get("meshes").and_then(Value::as_array).map_or(0, Vec::len);
    let node_count = doc.get("nodes").and_then(Value::as_array).map_or(0, Vec::len);
    Ok(GlbSummary { version, total_length, json_length, mesh_count, node_count })
}
