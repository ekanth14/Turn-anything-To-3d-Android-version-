package dev.turn3d.capture.ar

import android.content.Context
import android.graphics.ImageFormat
import android.graphics.Rect
import android.graphics.YuvImage
import android.media.Image
import android.os.Build
import android.os.PowerManager
import android.os.StatFs
import com.google.ar.core.Config
import com.google.ar.core.Frame
import com.google.ar.core.Plane
import com.google.ar.core.Pose
import com.google.ar.core.Session
import com.google.ar.core.TrackingState
import com.google.ar.core.exceptions.NotYetAvailableException
import dev.turn3d.capture.bridge.NativeScanCore
import kotlinx.serialization.encodeToString
import kotlinx.serialization.json.Json
import java.io.ByteArrayOutputStream
import java.io.File
import java.nio.ByteOrder
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale
import java.util.TimeZone
import kotlin.math.sqrt

/**
 * Manages a single ARCore capture session for Pixel 9 and other Android devices.
 *
 * Uses `RAW_DEPTH_ONLY` when supported (Pixel 9 family), falling back to `AUTOMATIC` or `DISABLED`.
 * Encodes raw depth frames through the panic-guarded Rust JNI engine (`NativeScanCore`).
 */
class ArCaptureRecorder(
    private val context: Context,
    val profile: CaptureProfile,
    val displayName: String,
    val bundleDir: File,
) {
    private val json = Json { prettyPrint = true; encodeDefaults = true }
    private val photosDir = File(bundleDir, "photos").apply { mkdirs() }
    private val depthDir = File(bundleDir, "depth").apply { mkdirs() }
    private val roomsDir = File(bundleDir, "rooms").apply { mkdirs() }

    private val photos = mutableListOf<LocalPhotoRecord>()
    private val depths = mutableListOf<LocalDepthRecord>()
    private val planesById = linkedMapOf<String, LocalPlaneRecord>()
    private val warnings = mutableListOf<String>()

    private var createdAtIso = nowIso()
    private var startTimeMs = System.currentTimeMillis()
    private var lastAutoCaptureMs = 0L
    private var lastCheckpointMs = 0L
    private var lastNormalTrackingMs = 0L
    private var lastPhotoPose: Pose? = null
    private var activeDepthMode = "DISABLED"
    private var thermalLabel = "Nominal"

    @Volatile
    var isPaused: Boolean = false

    companion object {
        const val MIN_START_STORAGE_MB = 500L
        const val MIN_CONTINUE_STORAGE_MB = 200L
        const val TRACKING_RESUME_HOLD_MS = 1500L
        const val AUTO_CAPTURE_INTERVAL_MS = 900L
        const val CHECKPOINT_INTERVAL_MS = 5000L

        fun availableStorageMB(dir: File): Long = runCatching {
            val stats = StatFs(dir.absolutePath)
            stats.availableBytes / (1024L * 1024L)
        }.getOrDefault(0L)

        fun nowIso(): String = SimpleDateFormat("yyyy-MM-dd'T'HH:mm:ss'Z'", Locale.US).apply {
            timeZone = TimeZone.getTimeZone("UTC")
        }.format(Date())

        fun configureSession(session: Session): String {
            val config = Config(session)
            val depthMode = when {
                session.isDepthModeSupported(Config.DepthMode.RAW_DEPTH_ONLY) ->
                    Config.DepthMode.RAW_DEPTH_ONLY
                session.isDepthModeSupported(Config.DepthMode.AUTOMATIC) ->
                    Config.DepthMode.AUTOMATIC
                else -> Config.DepthMode.DISABLED
            }
            config.depthMode = depthMode
            config.planeFindingMode = Config.PlaneFindingMode.HORIZONTAL_AND_VERTICAL
            config.lightEstimationMode = Config.LightEstimationMode.AMBIENT_INTENSITY
            config.focusMode = Config.FocusMode.AUTO
            config.updateMode = Config.UpdateMode.LATEST_CAMERA_IMAGE
            session.configure(config)
            return depthMode.name
        }
    }

    fun setThermalStatus(status: Int) {
        thermalLabel = when (status) {
            PowerManager.THERMAL_STATUS_NONE -> "Nominal"
            PowerManager.THERMAL_STATUS_LIGHT -> "Warm"
            PowerManager.THERMAL_STATUS_MODERATE -> "Moderate"
            PowerManager.THERMAL_STATUS_SEVERE -> "Hot"
            else -> "Critical"
        }
    }

    fun setDepthModeName(modeName: String) {
        activeDepthMode = modeName
    }

    fun processFrame(
        session: Session,
        frame: Frame,
        forceManualPhoto: Boolean,
    ): LiveCaptureHudState {
        val nowMs = System.currentTimeMillis()
        val freeMb = availableStorageMB(bundleDir)
        if (freeMb in 1 until MIN_CONTINUE_STORAGE_MB) {
            isPaused = true
            recordWarning("Paused: low storage ($freeMb MB free)")
        }

        val camera = frame.camera
        val tracking = camera.trackingState == TrackingState.TRACKING
        val warning: String? = when {
            isPaused -> "Capture paused"
            freeMb in 1 until MIN_CONTINUE_STORAGE_MB -> "Low storage (<200 MB)"
            !tracking -> "Tracking paused — aim at textured walls or floor"
            thermalLabel == "Hot" || thermalLabel == "Critical" -> "Device warm — rate limiting capture"
            else -> null
        }

        if (tracking) {
            if (lastNormalTrackingMs == 0L) lastNormalTrackingMs = nowMs
        } else {
            lastNormalTrackingMs = 0L
        }

        // Update tracked ARCore planes
        runCatching {
            val allPlanes = session.getAllTrackables(Plane::class.java)
            for (plane in allPlanes) {
                if (plane.trackingState != TrackingState.TRACKING) continue
                val id = plane.hashCode().toString(16)
                val polyFloats = mutableListOf<List<Float>>()
                val buf = plane.polygon
                buf.rewind()
                while (buf.remaining() >= 2) {
                    polyFloats.add(listOf(buf.get(), buf.get()))
                }
                planesById[id] = LocalPlaneRecord(
                    id = id,
                    planeType = plane.type.name,
                    transform = poseToMatrixList(plane.centerPose),
                    extentX = plane.extentX,
                    extentZ = plane.extentZ,
                    polygon = polyFloats,
                )
            }
        }

        val stableForResume = tracking && (nowMs - lastNormalTrackingMs) >= TRACKING_RESUME_HOLD_MS
        val thermalInterval = if (thermalLabel == "Hot" || thermalLabel == "Critical") 2200L else AUTO_CAPTURE_INTERVAL_MS
        val shouldCapture = !isPaused && stableForResume && (
            forceManualPhoto || (nowMs - lastAutoCaptureMs >= thermalInterval && movedEnough(camera.pose))
        )

        if (shouldCapture) {
            capturePhotoAndDepth(frame, camera.pose, manual = forceManualPhoto)
            lastAutoCaptureMs = nowMs
            lastPhotoPose = camera.pose
        }

        if (nowMs - lastCheckpointMs >= CHECKPOINT_INTERVAL_MS) {
            writeDiagnostics(camera.trackingState.name, freeMb)
            lastCheckpointMs = nowMs
        }

        val detailPct = estimatePhotoDetailPercent()
        val msg = when {
            isPaused -> "Paused. Tap Resume or Finish."
            !tracking -> "Hold steady to recover tracking."
            !stableForResume -> "Stabilizing tracking…"
            else -> profile.hint
        }

        return LiveCaptureHudState(
            isTracking = tracking,
            isPaused = isPaused,
            depthMode = activeDepthMode,
            statusMessage = msg,
            trackingWarning = warning,
            photoCount = photos.size,
            depthFrameCount = depths.size,
            planeCount = planesById.size,
            photoDetailPercent = detailPct,
            freeStorageMB = freeMb,
            thermalLabel = thermalLabel,
        )
    }

    private fun movedEnough(pose: Pose): Boolean {
        val prev = lastPhotoPose ?: return true
        val dx = pose.tx() - prev.tx()
        val dy = pose.ty() - prev.ty()
        val dz = pose.tz() - prev.tz()
        val dist = sqrt(dx * dx + dy * dy + dz * dz)
        val minStep = if (profile == CaptureProfile.OBJECT) 0.12f else 0.25f
        val dotQ = kotlin.math.abs(
            pose.qx() * prev.qx() + pose.qy() * prev.qy() +
                pose.qz() * prev.qz() + pose.qw() * prev.qw()
        )
        return dist >= minStep || dotQ < 0.97f
    }

    private fun capturePhotoAndDepth(frame: Frame, camPose: Pose, manual: Boolean) {
        val tSec = (System.currentTimeMillis() - startTimeMs) / 1000.0
        val matrix = poseToMatrixList(camPose)

        // 1. CPU landscape camera photo + matching intrinsics from the SAME Frame
        var camImage: Image? = null
        try {
            camImage = frame.acquireCameraImage()
            val intr = frame.camera.imageIntrinsics
            val k = listOf(
                intr.focalLength[0], 0f, 0f,
                0f, intr.focalLength[1], 0f,
                intr.principalPoint[0], intr.principalPoint[1], 1f,
            )
            val jpeg = yuvToJpeg(camImage, 88)
            val pIdx = photos.size
            val relPath = "photos/%04d.jpg".format(Locale.US, pIdx)
            File(bundleDir, relPath).writeBytes(jpeg)
            photos.add(
                LocalPhotoRecord(
                    file = relPath,
                    room = 0,
                    timestamp = tSec,
                    width = camImage.width,
                    height = camImage.height,
                    transform = matrix,
                    intrinsics = k,
                    tracking = "TRACKING",
                    manual = manual,
                    blurPixels = 0.5f,
                    pass = "detail",
                )
            )
        } catch (_: NotYetAvailableException) {
            // Skip frame cleanly
        } catch (e: Exception) {
            recordWarning("Photo capture skipped: ${e.message}")
        } finally {
            camImage?.close()
        }

        // 2. ARCore Raw Depth + Confidence -> Rust panic-free .f16z encoder
        if (activeDepthMode == "RAW_DEPTH_ONLY" || activeDepthMode == "AUTOMATIC") {
            var depthImg: Image? = null
            var confImg: Image? = null
            try {
                depthImg = if (activeDepthMode == "RAW_DEPTH_ONLY") {
                    frame.acquireRawDepthImage16Bits()
                } else {
                    frame.acquireDepthImage16Bits()
                }
                val w = depthImg.width
                val h = depthImg.height
                val depthMm = readDepthShorts(depthImg, w, h)

                val confBytes = if (activeDepthMode == "RAW_DEPTH_ONLY") {
                    confImg = frame.acquireRawDepthConfidenceImage()
                    readConfidenceBytes(confImg, w, h)
                } else {
                    ByteArray(w * h) { 200.toByte() }
                }

                val encoded = NativeScanCore.encodeDepthF16z(
                    depthMm, w, h, profile.minDepthM, profile.maxDepthM
                ) ?: return

                val dIdx = depths.size
                val dRel = "depth/%05d.f16z".format(Locale.US, dIdx)
                val cRel = "depth/%05d.conf".format(Locale.US, dIdx)
                File(bundleDir, dRel).writeBytes(encoded)
                File(bundleDir, cRel).writeBytes(confBytes)

                val imgIntr = frame.camera.imageIntrinsics
                val imgDims = imgIntr.imageDimensions
                val sx = w.toFloat() / imgDims[0].coerceAtLeast(1)
                val sy = h.toFloat() / imgDims[1].coerceAtLeast(1)
                val dk = listOf(
                    imgIntr.focalLength[0] * sx, 0f, 0f,
                    0f, imgIntr.focalLength[1] * sy, 0f,
                    imgIntr.principalPoint[0] * sx, imgIntr.principalPoint[1] * sy, 1f,
                )
                depths.add(
                    LocalDepthRecord(
                        file = dRel,
                        confidence = cRel,
                        room = 0,
                        timestamp = tSec,
                        width = w,
                        height = h,
                        transform = matrix,
                        intrinsics = dk,
                    )
                )
            } catch (_: NotYetAvailableException) {
                // Depth map still warming up
            } catch (e: Exception) {
                recordWarning("Depth frame skipped: ${e.message}")
            } finally {
                depthImg?.close()
                confImg?.close()
            }
        }
    }

    fun finish(): CaptureSummary {
        File(photosDir, "photos.json").writeText(json.encodeToString(photos))
        File(depthDir, "frames.json").writeText(json.encodeToString(depths))
        File(bundleDir, "planes.json").writeText(json.encodeToString(planesById.values.toList()))

        val detailPct = estimatePhotoDetailPercent()
        val manifest = LocalManifest(
            captureMode = profile.label,
            depthMode = activeDepthMode,
            createdAt = createdAtIso,
            endedAt = nowIso(),
            device = "${Build.MANUFACTURER} ${Build.MODEL}",
            systemVersion = "Android ${Build.VERSION.RELEASE}",
            session = bundleDir.name,
            rooms = listOf(
                LocalRoomRecord(
                    index = 0,
                    name = displayName,
                    file = "rooms/room-0.json",
                    capturedAt = nowIso(),
                    walls = planesById.values.count { it.planeType.contains("VERTICAL") },
                    doors = 0,
                    windows = 0,
                    openings = 0,
                    objects = 0,
                    coverage = detailPct / 100f,
                )
            ),
            photoCount = photos.size,
            depthFrameCount = depths.size,
        )
        File(bundleDir, "manifest.json").writeText(json.encodeToString(manifest))
        writeDiagnostics("FINISHED", availableStorageMB(bundleDir))

        return CaptureSummary(
            sessionId = bundleDir.name,
            displayName = displayName,
            bundlePath = bundleDir.absolutePath,
            mode = profile.label,
            depthMode = activeDepthMode,
            photoCount = photos.size,
            depthFrameCount = depths.size,
            planeCount = planesById.size,
            photoDetailPercent = detailPct,
        )
    }

    private fun estimatePhotoDetailPercent(): Int {
        // Honest heuristic on live preview until Rust TSDF mesh scorer runs on export
        val target = if (profile == CaptureProfile.OBJECT) 16 else 24
        val planeBonus = (planesById.size * 5).coerceAtMost(20)
        val photoScore = ((photos.size.toFloat() / target) * 80f).toInt().coerceAtMost(80)
        return (photoScore + planeBonus).coerceIn(0, 100)
    }

    private fun recordWarning(msg: String) {
        if (warnings.size >= 40) warnings.removeAt(0)
        warnings.add(msg)
    }

    private fun writeDiagnostics(trackingState: String, freeMb: Long) {
        val snap = DiagnosticsSnapshot(
            timestampSec = (System.currentTimeMillis() - startTimeMs) / 1000.0,
            trackingState = trackingState,
            depthMode = activeDepthMode,
            thermalStatus = thermalLabel,
            availableStorageMB = freeMb,
            photoCount = photos.size,
            depthFrameCount = depths.size,
            planeCount = planesById.size,
            warnings = warnings.toList(),
        )
        runCatching {
            File(bundleDir, "diagnostics.json").writeText(json.encodeToString(snap))
        }
    }

    private fun poseToMatrixList(pose: Pose): List<Float> {
        val m = FloatArray(16)
        pose.toMatrix(m, 0)
        return m.toList()
    }

    private fun readDepthShorts(img: Image, width: Int, height: Int): ShortArray {
        val plane = img.planes[0]
        val buf = plane.buffer.order(ByteOrder.LITTLE_ENDIAN)
        val rowStride = plane.rowStride
        val pxStride = plane.pixelStride
        val out = ShortArray(width * height)
        for (y in 0 until height) {
            val rowBase = y * rowStride
            for (x in 0 until width) {
                val off = rowBase + x * pxStride
                out[y * width + x] = buf.getShort(off)
            }
        }
        return out
    }

    private fun readConfidenceBytes(img: Image, width: Int, height: Int): ByteArray {
        val plane = img.planes[0]
        val buf = plane.buffer
        val rowStride = plane.rowStride
        val pxStride = plane.pixelStride
        val out = ByteArray(width * height)
        for (y in 0 until height) {
            val rowBase = y * rowStride
            for (x in 0 until width) {
                out[y * width + x] = buf.get(rowBase + x * pxStride)
            }
        }
        return out
    }

    private fun yuvToJpeg(img: Image, quality: Int): ByteArray {
        val yBuf = img.planes[0].buffer
        val uBuf = img.planes[1].buffer
        val vBuf = img.planes[2].buffer
        val w = img.width
        val h = img.height
        val nv21 = ByteArray(w * h + (w * h / 2))
        var pos = 0
        val yRow = img.planes[0].rowStride
        for (row in 0 until h) {
            yBuf.position(row * yRow)
            yBuf.get(nv21, pos, w)
            pos += w
        }
        val uvRow = img.planes[1].rowStride
        val uvPx = img.planes[1].pixelStride
        for (row in 0 until h / 2) {
            for (col in 0 until w / 2) {
                val idx = row * uvRow + col * uvPx
                nv21[pos++] = vBuf.get(idx)
                nv21[pos++] = uBuf.get(idx)
            }
        }
        val out = ByteArrayOutputStream()
        YuvImage(nv21, ImageFormat.NV21, w, h, null)
            .compressToJpeg(Rect(0, 0, w, h), quality, out)
        return out.toByteArray()
    }
}
