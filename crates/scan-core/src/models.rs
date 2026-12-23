//! Data models matching `house-capture/5`, `house-project/1`, Android `planes.json`,
//! aligned `room.json`, and internal mesh containers.

use serde::{Deserialize, Serialize};

/// Format identifier preserved for compatibility with `wesbos/3d-model-anything`.
pub const HOUSE_CAPTURE_FORMAT: &str = "house-capture/5";
/// House container format identifier.
pub const HOUSE_PROJECT_FORMAT: &str = "house-project/1";

/// Capture profile tuning depth bounds and voxel resolution.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CaptureMode {
    /// Full room/interior capture (`0.25 - 4.0 m`).
    Room,
    /// Tight single-object capture for Blender asset scanning (`0.15 - 1.5 m`).
    Object,
}

/// Top-level `manifest.json` for a session or single-room capture bundle.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Manifest {
    /// Format version (`"house-capture/5"`).
    pub format: String,
    /// Source platform (`"android"` or `"ios"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub platform: Option<String>,
    /// Capture mode (`"room"` or `"object"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub capture_mode: Option<CaptureMode>,
    /// ARCore depth mode (`"RAW_DEPTH_ONLY"`, `"AUTOMATIC"`, `"DISABLED"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub depth_mode: Option<String>,
    /// ARCore SDK version string.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub arcore_version: Option<String>,
    /// ISO-8601 creation timestamp.
    pub created_at: String,
    /// ISO-8601 completion timestamp.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ended_at: Option<String>,
    /// Device model (e.g. `"Google Pixel 9"`).
    pub device: String,
    /// OS version string.
    pub system_version: String,
    /// Coordinate convention description.
    pub coordinate_system: String,
    /// House folder identifier.
    pub house: String,
    /// Human-readable house name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub house_name: Option<String>,
    /// Session folder identifier.
    pub session: String,
    /// Tracking zone identifier.
    pub zone: String,
    /// Rooms captured in this session.
    pub rooms: Vec<RoomRecord>,
    /// Relative path to merged `structure.json`, if present.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub structure: Option<String>,
    /// Relative path to Android ARCore `planes.json`, if present.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub planes: Option<String>,
    /// Optional mesh metadata.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mesh: Option<MeshRecord>,
    /// Relative path to `photos/photos.json`.
    pub photos: String,
    /// Number of photos recorded.
    pub photo_count: usize,
    /// Relative path to `depth/frames.json`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub depth_frames: Option<String>,
    /// Number of depth frames recorded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub depth_frame_count: Option<usize>,
}

/// Summary of one captured room inside a session manifest.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoomRecord {
    /// Original room index inside the session.
    pub index: u32,
    /// User-supplied room or object name.
    pub name: String,
    /// Relative path to room JSON (`rooms/room-N.json`).
    pub file: String,
    /// Capture timestamp (ISO-8601).
    pub captured_at: String,
    /// Element counts.
    pub walls: usize,
    /// Door count.
    pub doors: usize,
    /// Window count.
    pub windows: usize,
    /// Opening count.
    pub openings: usize,
    /// Object count.
    pub objects: usize,
    /// Optional saved mesh summary.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mesh: Option<MeshRecord>,
    /// Fraction `[0, 1]` of observed surface area with sharp photography.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub coverage: Option<f32>,
}

/// Saved binary PLY mesh metadata.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MeshRecord {
    /// Relative path to PLY mesh file.
    pub file: String,
    /// Anchor or voxel chunk count.
    pub anchors: usize,
    /// Vertex count.
    pub vertices: usize,
    /// Triangle face count.
    pub faces: usize,
}

/// One posed reference photo inside `photos/photos.json`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PhotoRecord {
    /// Relative path to JPEG (`photos/NNNN.jpg`).
    pub file: String,
    /// Room index during capture.
    pub room: u32,
    /// Capture timestamp in seconds.
    pub timestamp: f64,
    /// Raw landscape sensor image width in pixels.
    pub width: u32,
    /// Raw landscape sensor image height in pixels.
    pub height: u32,
    /// Column-major 4x4 camera-to-world transform (camera looks down -Z, +Y up, +X right).
    pub transform: [f32; 16],
    /// Column-major 3x3 intrinsics: `[fx, 0, 0, 0, fy, 0, cx, cy, 1]`.
    pub intrinsics: [f32; 9],
    /// ARCore tracking state (`"TRACKING"`, `"PAUSED"`, etc.).
    pub tracking: String,
    /// Whether captured by manual shutter.
    pub manual: bool,
    /// Exposure duration in seconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exposure: Option<f64>,
    /// Estimated motion blur in pixels.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blur_pixels: Option<f32>,
    /// Capture pass (`"layout"` or `"detail"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pass: Option<String>,
    /// Optional ambient lighting telemetry.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub camera: Option<CameraState>,
}

/// Exposure and light estimate snapshot for a photo frame.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CameraState {
    /// Sensor ISO sensitivity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub iso: Option<f32>,
    /// Shutter duration in seconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shutter: Option<f64>,
    /// Ambient light intensity (`~1000` neutral).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ambient_intensity: Option<f32>,
    /// Estimated color temperature in Kelvin.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color_temperature: Option<f32>,
}

/// One depth frame inside `depth/frames.json`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DepthFrameRecord {
    /// Relative path to raw DEFLATE Float16 depth file (`depth/NNNNN.f16z`).
    pub file: String,
    /// Relative path to UInt8 confidence file (`depth/NNNNN.conf`).
    pub confidence: String,
    /// Optional matched downscaled color JPEG (`depth/NNNNN.jpg`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rgb: Option<String>,
    /// Optional column-major 3x3 intrinsics for the RGB thumbnail.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rgb_intrinsics: Option<[f32; 9]>,
    /// Room index during capture.
    pub room: u32,
    /// Timestamp in seconds.
    pub timestamp: f64,
    /// Depth map width in pixels.
    pub width: u32,
    /// Depth map height in pixels.
    pub height: u32,
    /// Column-major 4x4 camera-to-world transform.
    pub transform: [f32; 16],
    /// Column-major 3x3 depth intrinsics.
    pub intrinsics: [f32; 9],
}

/// ARCore detected plane stored in `planes.json`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaneRecord {
    /// Stable plane ID.
    pub id: String,
    /// Plane type (`"HORIZONTAL_UPWARD_FACING"`, `"HORIZONTAL_DOWNWARD_FACING"`, `"VERTICAL"`).
    pub plane_type: String,
    /// Column-major 4x4 center pose (world space; local +Y is plane normal).
    pub transform: [f32; 16],
    /// Extent along local X in meters.
    pub extent_x: f32,
    /// Extent along local Z in meters.
    pub extent_z: f32,
    /// Optional local XZ boundary polygon `[[x, z], ...]`.
    #[serde(default)]
    pub polygon: Vec<[f32; 2]>,
}

/// RoomPlan-compatible `structure.json` synthesized for Android bundles.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct StructureJson {
    /// Detected walls.
    pub walls: Vec<StructureElement>,
    /// Detected doors.
    pub doors: Vec<StructureElement>,
    /// Detected windows.
    pub windows: Vec<StructureElement>,
    /// Detected openings.
    pub openings: Vec<StructureElement>,
    /// Detected floors.
    pub floors: Vec<StructureElement>,
    /// Detected furniture/objects.
    pub objects: Vec<StructureElement>,
    /// Optional provenance note (e.g. `"Synthesized from ARCore planes and TSDF mesh"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provenance: Option<String>,
}

/// Single architectural or furniture element in `structure.json`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StructureElement {
    /// Element UUID/identifier.
    pub identifier: String,
    /// Semantic kind (e.g. `"wall"`, `"door"`, `"window"`, `"floor"`, `"desk"`).
    pub category: String,
    /// Confidence label (`"high"`, `"medium"`, `"low"`).
    pub confidence: String,
    /// `[width, height, depth]` in meters.
    pub dimensions: [f32; 3],
    /// Column-major 4x4 element-center-to-world transform.
    pub transform: [f32; 16],
    /// Parent wall identifier for doors/windows/openings.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_identifier: Option<String>,
    /// Optional local polygon corners `[x, y, z]`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub polygon_corners: Vec<[f32; 3]>,
}

/// Room-aligned JSON consumed by the Three.js viewer and `blender/build_blend.py`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoomJson {
    /// Room identifier / name.
    pub name: String,
    /// Column-major 4x4 matrix mapping session world coordinates to room coordinates.
    pub world_to_room: [f32; 16],
    /// Detected floor Y offset subtracted from world coordinates.
    pub floor_y: f32,
    /// Dominant ceiling height in meters (`y = 0` is floor).
    pub ceiling_height: f32,
    /// CCW floor outline `[[x, z], ...]` in room space.
    pub polygon: Vec<[f32; 2]>,
    /// Room walls with local `(u, v)` openings.
    pub walls: Vec<WallJson>,
    /// Furniture/object bounding boxes in room coordinates.
    pub objects: Vec<ObjectJson>,
    /// Matched upright reference photo poses in room coordinates.
    pub photos: Vec<PhotoPoseJson>,
}

/// One room wall defined from its interior face left end at floor level.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WallJson {
    /// Wall index (`0..N`).
    pub index: usize,
    /// Interior start corner `[x, z]`.
    pub a: [f32; 2],
    /// Interior end corner `[x, z]`.
    pub b: [f32; 2],
    /// Wall height in meters.
    pub height: f32,
    /// Wall thickness in meters.
    pub thickness: f32,
    /// Wall interior left floor origin `[x, y, z]`.
    pub origin: [f32; 3],
    /// Unit tangent left-to-right seen from inside `[x, y, z]`.
    pub u: [f32; 3],
    /// Unit normal pointing into the room `[x, y, z]`.
    pub n: [f32; 3],
    /// Wall length in meters.
    pub length: f32,
    /// Rectangular openings along this wall.
    pub openings: Vec<OpeningJson>,
}

/// Rectangular doorway, window, or opening on a wall.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OpeningJson {
    /// Kind (`"door"`, `"window"`, `"opening"`).
    pub kind: String,
    /// Horizontal start along `u` in meters.
    pub u0: f32,
    /// Horizontal end along `u` in meters.
    pub u1: f32,
    /// Vertical bottom from floor in meters.
    pub v0: f32,
    /// Vertical top from floor in meters.
    pub v1: f32,
}

/// Oriented furniture/object bounding box in room space.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ObjectJson {
    /// Object name (e.g. `"Desk_0"`).
    pub name: String,
    /// Category label (e.g. `"desk"`, `"chair"`, `"storage"`).
    pub category: String,
    /// Center position `[x, y, z]` in meters.
    pub center: [f32; 3],
    /// Full extents `[width, height, depth]` in meters.
    pub size: [f32; 3],
    /// Yaw rotation around +Y in radians.
    pub rot_y: f32,
}

/// Reference camera pose in room space (ready for viewer comparison & Blender cameras).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PhotoPoseJson {
    /// Relative photo filename (`photos/NNNN.jpg`).
    pub file: String,
    /// Camera origin `[x, y, z]` in meters.
    pub position: [f32; 3],
    /// Unit forward vector `[x, y, z]`.
    pub forward: [f32; 3],
    /// Unit up vector `[x, y, z]`.
    pub up: [f32; 3],
    /// Vertical field of view in degrees.
    pub fov_y: f32,
    /// Image aspect ratio (`width / height`).
    pub aspect: f32,
}

/// Raw triangle mesh with per-vertex attributes matching the binary PLY format.
#[derive(Debug, Clone, Default)]
pub struct MeshData {
    /// Positions `[x, y, z]` in meters.
    pub positions: Vec<[f32; 3]>,
    /// Unit normals `[nx, ny, nz]`.
    pub normals: Vec<[f32; 3]>,
    /// Photo detail coverage score per vertex `[0.0, 2.0]`.
    pub coverage: Vec<f32>,
    /// sRGB vertex colors `[r, g, b]` (`0..=255`).
    pub colors: Vec<[u8; 3]>,
    /// Optional UV coordinates `[u, v]`.
    pub uvs: Vec<[f32; 2]>,
    /// In-room marker (`1` = target room, `0` = adjacent).
    pub in_room: Vec<u8>,
    /// Triangle vertex indices `[i0, i1, i2]`.
    pub faces: Vec<[u32; 3]>,
    /// Semantic class per face (`0 none, 1 wall, 2 floor, 3 ceiling, 4 table, 5 seat, 6 window, 7 door`).
    pub face_classes: Vec<u8>,
}

/// Named mesh object with PBR material hint for unbatched Blender `.glb` / `.obj` export.
#[derive(Debug, Clone)]
pub struct NamedMesh {
    /// Unique object name (e.g. `"Wall_0"`, `"Floor"`, `"Furniture_Desk_0"`).
    pub name: String,
    /// Parent collection hint (`"01_Reference_Scan"`, `"02_Architecture"`, `"03_Furniture"`).
    pub collection: String,
    /// Mesh geometry.
    pub mesh: MeshData,
    /// Linear RGBA base color factor.
    pub base_color: [f32; 4],
    /// PBR metallic factor `[0, 1]`.
    pub metallic: f32,
    /// PBR roughness factor `[0, 1]`.
    pub roughness: f32,
}
