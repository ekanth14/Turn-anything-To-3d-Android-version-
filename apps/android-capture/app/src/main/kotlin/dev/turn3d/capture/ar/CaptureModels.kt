package dev.turn3d.capture.ar

import kotlinx.serialization.Serializable

@Serializable
enum class CaptureProfile(
    val label: String,
    val minDepthM: Float,
    val maxDepthM: Float,
    val hint: String,
) {
    ROOM("room", 0.25f, 4.0f, "Sweep walls slowly with gentle sideways steps for depth."),
    OBJECT("object", 0.15f, 1.5f, "Orbit smoothly around the object at 0.4–1.0 m distance."),
}

@Serializable
data class LocalPlaneRecord(
    val id: String,
    val planeType: String,
    val transform: List<Float>,
    val extentX: Float,
    val extentZ: Float,
    val polygon: List<List<Float>> = emptyList(),
)

@Serializable
data class LocalPhotoRecord(
    val file: String,
    val room: Int,
    val timestamp: Double,
    val width: Int,
    val height: Int,
    val transform: List<Float>,
    val intrinsics: List<Float>,
    val tracking: String,
    val manual: Boolean,
    val blurPixels: Float? = null,
    val pass: String = "detail",
)

@Serializable
data class LocalDepthRecord(
    val file: String,
    val confidence: String,
    val room: Int,
    val timestamp: Double,
    val width: Int,
    val height: Int,
    val transform: List<Float>,
    val intrinsics: List<Float>,
)

@Serializable
data class LocalRoomRecord(
    val index: Int,
    val name: String,
    val file: String,
    val capturedAt: String,
    val walls: Int,
    val doors: Int,
    val windows: Int,
    val openings: Int,
    val objects: Int,
    val coverage: Float? = null,
)

@Serializable
data class LocalManifest(
    val format: String = "house-capture/5",
    val platform: String = "android",
    val captureMode: String = "room",
    val depthMode: String = "UNKNOWN",
    val arcoreVersion: String = "1.48.0",
    val createdAt: String,
    val endedAt: String? = null,
    val device: String,
    val systemVersion: String,
    val coordinateSystem: String = "ARCore world space: meters, +Y up, right-handed",
    val house: String = "pixel9-house",
    val houseName: String = "My Captures",
    val session: String,
    val zone: String = "zone-0",
    val rooms: List<LocalRoomRecord>,
    val planes: String = "planes.json",
    val photos: String = "photos/photos.json",
    val photoCount: Int,
    val depthFrames: String = "depth/frames.json",
    val depthFrameCount: Int,
)

@Serializable
data class DiagnosticsSnapshot(
    val timestampSec: Double,
    val trackingState: String,
    val depthMode: String,
    val thermalStatus: String,
    val availableStorageMB: Long,
    val photoCount: Int,
    val depthFrameCount: Int,
    val planeCount: Int,
    val warnings: List<String>,
)

data class CaptureSummary(
    val sessionId: String,
    val displayName: String,
    val bundlePath: String,
    val mode: String,
    val depthMode: String,
    val photoCount: Int,
    val depthFrameCount: Int,
    val planeCount: Int,
    val photoDetailPercent: Int,
    val exportedGlbPath: String? = null,
)

data class LiveCaptureHudState(
    val isTracking: Boolean = false,
    val isPaused: Boolean = false,
    val depthMode: String = "CHECKING",
    val statusMessage: String = "Move phone slowly to initialize tracking",
    val trackingWarning: String? = null,
    val photoCount: Int = 0,
    val depthFrameCount: Int = 0,
    val planeCount: Int = 0,
    val photoDetailPercent: Int = 0,
    val freeStorageMB: Long = 0,
    val thermalLabel: String = "Nominal",
)
