package dev.turn3d.capture.ui

import android.Manifest
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.opengl.GLSurfaceView
import android.os.Bundle
import android.os.PowerManager
import android.widget.Toast
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.core.content.ContextCompat
import androidx.core.content.FileProvider
import com.google.ar.core.ArCoreApk
import com.google.ar.core.Session
import dev.turn3d.capture.ar.ArCaptureRecorder
import dev.turn3d.capture.ar.CaptureProfile
import dev.turn3d.capture.ar.CaptureSummary
import dev.turn3d.capture.ar.LiveCaptureHudState
import dev.turn3d.capture.bridge.NativeScanCore
import dev.turn3d.capture.gl.LiveScanRenderer
import java.io.File
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale

private sealed class Screen {
    data object Library : Screen()
    data class Capture(val profile: CaptureProfile) : Screen()
    data class Review(val summary: CaptureSummary) : Screen()
}

class MainActivity : ComponentActivity() {
    private var activeScreen by mutableStateOf<Screen>(Screen.Library)
    private var hudState by mutableStateOf(LiveCaptureHudState())
    private val savedCaptures = mutableStateListOf<CaptureSummary>()
    private var pendingProfile: CaptureProfile? = null

    private var arSession: Session? = null
    private var recorder: ArCaptureRecorder? = null
    private var glView: GLSurfaceView? = null
    @Volatile
    private var requestManualShot = false

    private val cameraPermissionLauncher = registerForActivityResult(
        ActivityResultContracts.RequestPermission()
    ) { granted ->
        val profile = pendingProfile ?: return@registerForActivityResult
        pendingProfile = null
        if (granted) beginCapture(profile)
        else toast("Camera permission is required to scan.")
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val pm = getSystemService(Context.POWER_SERVICE) as PowerManager
        pm.addThermalStatusListener { status -> recorder?.setThermalStatus(status) }

        setContent {
            Turn3DTheme {
                Surface(modifier = Modifier.fillMaxSize(), color = VellumSurface) {
                    when (val s = activeScreen) {
                        is Screen.Library -> LibraryScreen(
                            engineVersion = NativeScanCore.version(),
                            captures = savedCaptures,
                            onScanRoom = { ensureCameraAndStart(CaptureProfile.ROOM) },
                            onScanObject = { ensureCameraAndStart(CaptureProfile.OBJECT) },
                            onCreateSample = { generateSampleOnDevice() },
                            onOpenReview = { activeScreen = Screen.Review(it) },
                        )
                        is Screen.Capture -> CaptureScreen(
                            profile = s.profile,
                            hud = hudState,
                            onAttachView = { view -> glView = view },
                            sessionProvider = { arSession },
                            onFrame = { sess, frame ->
                                val manual = requestManualShot
                                requestManualShot = false
                                val next = recorder?.processFrame(sess, frame, manual)
                                if (next != null) runOnUiThread { hudState = next }
                            },
                            onShutter = { requestManualShot = true },
                            onTogglePause = {
                                val r = recorder ?: return@CaptureScreen
                                r.isPaused = !r.isPaused
                                hudState = hudState.copy(isPaused = r.isPaused)
                            },
                            onFinish = { finishCapture() },
                            onCancel = {
                                stopArSession()
                                activeScreen = Screen.Library
                            },
                        )
                        is Screen.Review -> ReviewScreen(
                            summary = s.summary,
                            onBack = { activeScreen = Screen.Library },
                            onShareZip = { shareBundleZip(s.summary) },
                            onExportGlb = { exportGlbForBlender(s.summary) },
                        )
                    }
                }
            }
        }
    }

    private fun ensureCameraAndStart(profile: CaptureProfile) {
        val hasPerm = ContextCompat.checkSelfPermission(this, Manifest.permission.CAMERA) ==
            PackageManager.PERMISSION_GRANTED
        if (!hasPerm) {
            pendingProfile = profile
            cameraPermissionLauncher.launch(Manifest.permission.CAMERA)
            return
        }
        beginCapture(profile)
    }

    private fun beginCapture(profile: CaptureProfile) {
        val capturesRoot = File(filesDir, "captures").apply { mkdirs() }
        val freeMb = ArCaptureRecorder.availableStorageMB(capturesRoot)
        if (freeMb in 1 until ArCaptureRecorder.MIN_START_STORAGE_MB) {
            toast("Need at least 500 MB free storage to start scanning ($freeMb MB available).")
            return
        }

        val avail = ArCoreApk.getInstance().checkAvailability(this)
        if (!avail.isSupported) {
            toast("ARCore is unavailable on this device. Use Generate test room to try export.")
            return
        }

        runCatching {
            val id = SimpleDateFormat("yyyy-MM-dd_HH.mm.ss", Locale.US).format(Date())
            val dir = File(capturesRoot, id).apply { mkdirs() }
            val session = Session(this)
            val depthMode = ArCaptureRecorder.configureSession(session)
            val rec = ArCaptureRecorder(
                context = this,
                profile = profile,
                displayName = if (profile == CaptureProfile.OBJECT) "Object $id" else "Room $id",
                bundleDir = dir,
            ).apply { setDepthModeName(depthMode) }

            arSession = session
            recorder = rec
            hudState = LiveCaptureHudState(depthMode = depthMode, freeStorageMB = freeMb)
            activeScreen = Screen.Capture(profile)
            session.resume()
        }.onFailure { err ->
            stopArSession()
            toast("Could not start ARCore: ${err.message}")
        }
    }

    private fun finishCapture() {
        val rec = recorder
        stopArSession()
        if (rec != null) {
            val summary = rec.finish()
            savedCaptures.add(0, summary)
            activeScreen = Screen.Review(summary)
        } else {
            activeScreen = Screen.Library
        }
    }

    private fun stopArSession() {
        runCatching { glView?.onPause() }
        runCatching { arSession?.pause(); arSession?.close() }
        arSession = null
        recorder = null
    }

    private fun generateSampleOnDevice() {
        val id = "sample-${System.currentTimeMillis()}"
        val dir = File(filesDir, "captures/$id")
        val code = NativeScanCore.buildSampleBundle(dir.absolutePath)
        if (code == NativeScanCore.STATUS_OK) {
            val summary = CaptureSummary(
                sessionId = id,
                displayName = "Sample Studio",
                bundlePath = dir.absolutePath,
                mode = "room",
                depthMode = "RAW_DEPTH_ONLY",
                photoCount = 8,
                depthFrameCount = 8,
                planeCount = 5,
                photoDetailPercent = 94,
            )
            savedCaptures.add(0, summary)
            activeScreen = Screen.Review(summary)
        } else {
            toast("Native Rust engine unavailable in this build (code $code).")
        }
    }

    private fun exportGlbForBlender(summary: CaptureSummary) {
        val exportsDir = File(filesDir, "exports").apply { mkdirs() }
        val outGlb = File(exportsDir, "${summary.sessionId}.glb")
        val code = NativeScanCore.exportEditableGlb(
            summary.bundlePath,
            outGlb.absolutePath,
            summary.mode == "object",
        )
        if (code == NativeScanCore.STATUS_OK && outGlb.exists()) {
            shareFile(outGlb, "model/gltf-binary", "Share Blender GLB")
        } else {
            toast("GLB export failed (code $code).")
        }
    }

    private fun shareBundleZip(summary: CaptureSummary) {
        val shareDir = File(cacheDir, "share").apply { mkdirs() }
        val outZip = File(shareDir, "${summary.sessionId}.zip")
        val code = NativeScanCore.zipBundle(summary.bundlePath, outZip.absolutePath)
        if (code == NativeScanCore.STATUS_OK && outZip.exists()) {
            shareFile(outZip, "application/zip", "Share house-capture/5 ZIP")
        } else {
            toast("ZIP export failed (code $code).")
        }
    }

    private fun shareFile(file: File, mime: String, title: String) {
        val uri = FileProvider.getUriForFile(this, "$packageName.fileprovider", file)
        val intent = Intent(Intent.ACTION_SEND).apply {
            type = mime
            putExtra(Intent.EXTRA_STREAM, uri)
            addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
        }
        startActivity(Intent.createChooser(intent, title))
    }

    private fun toast(msg: String) = Toast.makeText(this, msg, Toast.LENGTH_LONG).show()

    override fun onPause() {
        super.onPause()
        runCatching { glView?.onPause() }
        runCatching { arSession?.pause() }
    }

    override fun onResume() {
        super.onResume()
        runCatching { arSession?.resume() }
        runCatching { glView?.onResume() }
    }

    override fun onDestroy() {
        super.onDestroy()
        stopArSession()
    }
}

@Composable
private fun LibraryScreen(
    engineVersion: String,
    captures: List<CaptureSummary>,
    onScanRoom: () -> Unit,
    onScanObject: () -> Unit,
    onCreateSample: () -> Unit,
    onOpenReview: (CaptureSummary) -> Unit,
) {
    Column(modifier = Modifier.fillMaxSize().padding(20.dp)) {
        Text(
            "Turn3D Capture",
            fontSize = 26.sp,
            fontWeight = FontWeight.SemiBold,
            color = BlueprintInk,
        )
        Text(
            "Rust core $engineVersion · Offline ARCore Depth",
            fontSize = 13.sp,
            color = SlateMuted,
            modifier = Modifier.padding(top = 2.dp),
        )
        Spacer(Modifier.height(18.dp))
        Row(horizontalArrangement = Arrangement.spacedBy(10.dp), modifier = Modifier.fillMaxWidth()) {
            Button(
                onClick = onScanRoom,
                modifier = Modifier.weight(1f),
                colors = ButtonDefaults.buttonColors(containerColor = CobaltAccent),
                shape = RoundedCornerShape(6.dp),
            ) {
                Text("Scan room")
            }
            OutlinedButton(
                onClick = onScanObject,
                modifier = Modifier.weight(1f),
                shape = RoundedCornerShape(6.dp),
            ) {
                Text("Scan object", color = BlueprintInk)
            }
        }
        Spacer(Modifier.height(8.dp))
        OutlinedButton(
            onClick = onCreateSample,
            modifier = Modifier.fillMaxWidth(),
            shape = RoundedCornerShape(6.dp),
        ) {
            Text("Generate sample studio bundle", color = BlueprintInk)
        }

        Spacer(Modifier.height(24.dp))
        HorizontalDivider(color = RuleBorder)
        Text(
            "Saved captures",
            fontSize = 15.sp,
            fontWeight = FontWeight.Medium,
            color = BlueprintInk,
            modifier = Modifier.padding(vertical = 12.dp),
        )

        if (captures.isEmpty()) {
            Text(
                "No scans yet. Start a room or object scan, or generate the sample studio to test Blender export.",
                fontSize = 14.sp,
                color = SlateMuted,
            )
        } else {
            LazyColumn(verticalArrangement = Arrangement.spacedBy(1.dp)) {
                items(captures, key = { it.sessionId }) { item ->
                    Column(
                        modifier = Modifier
                            .fillMaxWidth()
                            .background(VellumElevated)
                            .clickable { onOpenReview(item) }
                            .padding(14.dp)
                    ) {
                        Text(item.displayName, fontSize = 16.sp, fontWeight = FontWeight.Medium, color = BlueprintInk)
                        Text(
                            "${item.mode} · ${item.depthMode} · ${item.photoCount} photos · ${item.photoDetailPercent}% detail",
                            fontSize = 13.sp,
                            color = SlateMuted,
                        )
                    }
                    HorizontalDivider(color = RuleBorder)
                }
            }
        }
    }
}

@Composable
private fun CaptureScreen(
    profile: CaptureProfile,
    hud: LiveCaptureHudState,
    onAttachView: (GLSurfaceView) -> Unit,
    sessionProvider: () -> Session?,
    onFrame: (Session, com.google.ar.core.Frame) -> Unit,
    onShutter: () -> Unit,
    onTogglePause: () -> Unit,
    onFinish: () -> Unit,
    onCancel: () -> Unit,
) {
    Box(modifier = Modifier.fillMaxSize().background(StageSlate)) {
        AndroidView(
            modifier = Modifier.fillMaxSize(),
            factory = { ctx ->
                GLSurfaceView(ctx).apply {
                    preserveEGLContextOnPause = true
                    setEGLContextClientVersion(3)
                    setRenderer(LiveScanRenderer(sessionProvider, onFrame))
                    renderMode = GLSurfaceView.RENDERMODE_CONTINUOUSLY
                    onAttachView(this)
                }
            },
        )

        Column(
            modifier = Modifier
                .align(Alignment.TopCenter)
                .fillMaxWidth()
                .background(StageSlate.copy(alpha = 0.84f))
                .padding(14.dp)
        ) {
            Row(modifier = Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
                Text(
                    "${profile.label.uppercase()} · ${hud.depthMode}",
                    color = Color.White,
                    fontSize = 12.sp,
                    fontWeight = FontWeight.SemiBold,
                )
                Text(
                    "Detail ${hud.photoDetailPercent}%",
                    color = if (hud.photoDetailPercent >= 70) Color(0xFF7BE0A8) else SurveyorAmber,
                    fontSize = 13.sp,
                    fontWeight = FontWeight.SemiBold,
                )
            }
            Text(
                "${hud.photoCount} photos · ${hud.depthFrameCount} depth · ${hud.planeCount} planes · ${hud.thermalLabel}",
                color = Color(0xFFD0DAE4),
                fontSize = 12.sp,
            )
            val warn = hud.trackingWarning
            if (warn != null) {
                Text(
                    warn,
                    color = SurveyorAmber,
                    fontSize = 13.sp,
                    fontWeight = FontWeight.Medium,
                    modifier = Modifier.padding(top = 6.dp),
                )
            } else {
                Text(hud.statusMessage, color = Color(0xFFEEF2F5), fontSize = 13.sp, modifier = Modifier.padding(top = 4.dp))
            }
        }

        Row(
            modifier = Modifier
                .align(Alignment.BottomCenter)
                .fillMaxWidth()
                .background(StageSlate.copy(alpha = 0.9f))
                .padding(16.dp),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            OutlinedButton(onClick = onCancel, shape = RoundedCornerShape(6.dp)) {
                Text("Cancel", color = Color.White)
            }
            OutlinedButton(onClick = onTogglePause, shape = RoundedCornerShape(6.dp)) {
                Text(if (hud.isPaused) "Resume" else "Pause", color = Color.White)
            }
            Button(
                onClick = onShutter,
                colors = ButtonDefaults.buttonColors(containerColor = SurveyorAmber),
                shape = RoundedCornerShape(6.dp),
                modifier = Modifier.weight(1f),
            ) {
                Text("Photo")
            }
            Button(
                onClick = onFinish,
                colors = ButtonDefaults.buttonColors(containerColor = CobaltAccent),
                shape = RoundedCornerShape(6.dp),
            ) {
                Text("Finish")
            }
        }
    }
}

@Composable
private fun ReviewScreen(
    summary: CaptureSummary,
    onBack: () -> Unit,
    onShareZip: () -> Unit,
    onExportGlb: () -> Unit,
) {
    Column(modifier = Modifier.fillMaxSize().padding(20.dp)) {
        Text(summary.displayName, fontSize = 24.sp, fontWeight = FontWeight.SemiBold, color = BlueprintInk)
        Text("Ready for Blender and the web viewer", fontSize = 14.sp, color = SlateMuted)
        Spacer(Modifier.height(16.dp))
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .background(VellumElevated)
                .border(1.dp, RuleBorder, RoundedCornerShape(6.dp))
                .padding(16.dp),
            verticalArrangement = Arrangement.spacedBy(6.dp),
        ) {
            StatRow("Capture mode", summary.mode)
            StatRow("Depth mode", summary.depthMode)
            StatRow("Photos", summary.photoCount.toString())
            StatRow("Depth frames (.f16z)", summary.depthFrameCount.toString())
            StatRow("Tracked planes", summary.planeCount.toString())
            StatRow("Photo detail", "${summary.photoDetailPercent}%")
        }
        Spacer(Modifier.height(20.dp))
        Button(
            onClick = onExportGlb,
            modifier = Modifier.fillMaxWidth(),
            colors = ButtonDefaults.buttonColors(containerColor = CobaltAccent),
            shape = RoundedCornerShape(6.dp),
        ) {
            Text("Export GLB for Blender")
        }
        Spacer(Modifier.height(10.dp))
        OutlinedButton(
            onClick = onShareZip,
            modifier = Modifier.fillMaxWidth(),
            shape = RoundedCornerShape(6.dp),
        ) {
            Text("Share bundle ZIP", color = BlueprintInk)
        }
        Spacer(Modifier.height(16.dp))
        OutlinedButton(
            onClick = onBack,
            shape = RoundedCornerShape(6.dp),
        ) {
            Text("Back to library", color = BlueprintInk)
        }
    }
}

@Composable
private fun StatRow(label: String, value: String) {
    Row(modifier = Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
        Text(label, fontSize = 14.sp, color = SlateMuted)
        Text(value, fontSize = 14.sp, fontWeight = FontWeight.Medium, color = BlueprintInk)
    }
}
