package moe.n4tsu.dextop

import android.content.Context
import android.content.pm.PackageManager
import android.hardware.display.DisplayManager
import android.provider.Settings
import android.view.SurfaceControl

internal data class CapabilityProbeResult(
    val supported: Boolean,
    val detail: String
)

/** Read-only probes. Version/manufacturer is never treated as proof of support. */
internal class CapabilityProbe(
    private val context: Context,
    private val privilegedAccess: PrivilegedAccess
) {
    fun run(): Map<String, CapabilityProbeResult> = linkedMapOf(
        "privilegedAccess" to CapabilityProbeResult(privilegedAccess.isAvailable(), "Shizuku binder"),
        "overlayDisplaySetting" to probe("Settings.Global overlay_display_devices") {
            Settings.Global.getString(context.contentResolver, DisplayMirrorBackend.DISPLAY_SPECIFICATION)
        },
        "displayManager" to probe("DisplayManager") {
            context.getSystemService(DisplayManager::class.java).displays.size
        },
        "windowManagerMirror" to probe("IWindowManager.mirrorDisplay") {
            findWindowManagerMirrorOperation(
                Class.forName("android.view.IWindowManager"), SurfaceControl::class.java
            )
        },
        // Diagnostic only. DisplayManager requires this of the caller for a
        // mirroring VirtualDisplay; the shell package gained it in Android 14.
        "shellCaptureVideoOutput" to probe("com.android.shell CAPTURE_VIDEO_OUTPUT") {
            check(
                context.packageManager.checkPermission(
                    "android.permission.CAPTURE_VIDEO_OUTPUT", "com.android.shell"
                ) == PackageManager.PERMISSION_GRANTED
            ) { "not granted to the shell package" }
        },
        "surfaceControlMirror" to probe("SurfaceControl.mirrorDisplay") {
            SurfaceControl::class.java.getDeclaredMethod("mirrorDisplay", Int::class.javaPrimitiveType)
        },
        "surfaceControlTransaction" to probe("SurfaceControl.Transaction transforms") {
            SurfaceControl.Transaction::class.java.getMethod(
                "setWindowCrop", SurfaceControl::class.java,
                Int::class.javaPrimitiveType, Int::class.javaPrimitiveType
            )
        }
    )

    private inline fun probe(detail: String, block: () -> Any?): CapabilityProbeResult =
        runCatching { block(); CapabilityProbeResult(true, detail) }
            .getOrElse { CapabilityProbeResult(false, "$detail: ${it.javaClass.simpleName}: ${it.message}") }
}
