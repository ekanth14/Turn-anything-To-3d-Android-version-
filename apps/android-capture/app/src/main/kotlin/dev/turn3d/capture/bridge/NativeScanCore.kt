package dev.turn3d.capture.bridge

/**
 * Panic-guarded JNI wrapper around the pure-Rust `libscan_core.so` engine.
 *
 * Returns structured error codes and degrades gracefully if the native library is absent
 * (for example, inside host-side JVM unit tests).
 */
object NativeScanCore {
    const val STATUS_OK = 0
    const val STATUS_ERR_INPUT = 1
    const val STATUS_ERR_IO = 2
    const val STATUS_ERR_UNAVAILABLE = -1

    val isLoaded: Boolean = runCatching {
        System.loadLibrary("scan_core_jni")
        true
    }.getOrDefault(false)

    private external fun nativeVersion(): String?
    private external fun nativeEncodeDepthF16z(
        depthMm: ShortArray,
        width: Int,
        height: Int,
        minM: Float,
        maxM: Float,
    ): ByteArray

    private external fun nativeExportEditableGlb(
        bundleDir: String,
        outGlb: String,
        isObjectMode: Boolean,
    ): Int

    private external fun nativeZipBundle(srcDir: String, dstZip: String): Int
    private external fun nativeUnzipBundleSafe(srcZip: String, dstDir: String, maxBytes: Long): Int
    private external fun nativeBuildSampleBundle(outDir: String): Int

    fun version(): String = if (isLoaded) {
        runCatching { nativeVersion() ?: "unknown" }.getOrDefault("unavailable")
    } else {
        "jvm-stub"
    }

    fun encodeDepthF16z(
        depthMm: ShortArray,
        width: Int,
        height: Int,
        minM: Float,
        maxM: Float,
    ): ByteArray? {
        if (!isLoaded) return null
        return runCatching {
            val bytes = nativeEncodeDepthF16z(depthMm, width, height, minM, maxM)
            bytes.takeIf { it.isNotEmpty() }
        }.getOrNull()
    }

    fun exportEditableGlb(bundleDir: String, outGlb: String, isObjectMode: Boolean): Int {
        if (!isLoaded) return STATUS_ERR_UNAVAILABLE
        return runCatching { nativeExportEditableGlb(bundleDir, outGlb, isObjectMode) }
            .getOrDefault(STATUS_ERR_IO)
    }

    fun zipBundle(srcDir: String, dstZip: String): Int {
        if (!isLoaded) return STATUS_ERR_UNAVAILABLE
        return runCatching { nativeZipBundle(srcDir, dstZip) }.getOrDefault(STATUS_ERR_IO)
    }

    fun unzipBundleSafe(srcZip: String, dstDir: String, maxBytes: Long = 512L * 1024L * 1024L): Int {
        if (!isLoaded) return STATUS_ERR_UNAVAILABLE
        return runCatching { nativeUnzipBundleSafe(srcZip, dstDir, maxBytes) }
            .getOrDefault(STATUS_ERR_IO)
    }

    fun buildSampleBundle(outDir: String): Int {
        if (!isLoaded) return STATUS_ERR_UNAVAILABLE
        return runCatching { nativeBuildSampleBundle(outDir) }.getOrDefault(STATUS_ERR_IO)
    }
}
