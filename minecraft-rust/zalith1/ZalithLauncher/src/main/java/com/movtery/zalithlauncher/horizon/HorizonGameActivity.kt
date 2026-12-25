package com.movtery.zalithlauncher.horizon

import android.app.NativeActivity
import android.os.Bundle
import android.view.ViewGroup
import android.view.WindowManager
import com.movtery.zalithlauncher.R
import net.kdt.pojavlaunch.Tools
import net.kdt.pojavlaunch.customcontrols.ControlLayout
import net.kdt.pojavlaunch.customcontrols.mouse.Touchpad
import org.lwjgl.glfw.CallbackBridge

/**
 * Layar game: Surface milik winit/Horizon (NativeActivity,
 * lib_name=horizon_android), overlay-nya kontrol virtual Zalith 1
 * utuh (LayerController). Input tombol/touchpad masuk lewat
 * CallbackBridge ke antrean seam Rust, bukan GLFW/JVM lagi.
 */
class HorizonGameActivity : NativeActivity() {

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        Tools.currentDisplayMetrics = resources.displayMetrics
        window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        @Suppress("DEPRECATION")
        window.decorView.systemUiVisibility =
            android.view.View.SYSTEM_UI_FLAG_IMMERSIVE_STICKY or
            android.view.View.SYSTEM_UI_FLAG_FULLSCREEN or
            android.view.View.SYSTEM_UI_FLAG_HIDE_NAVIGATION or
            android.view.View.SYSTEM_UI_FLAG_LAYOUT_FULLSCREEN or
            android.view.View.SYSTEM_UI_FLAG_LAYOUT_HIDE_NAVIGATION or
            android.view.View.SYSTEM_UI_FLAG_LAYOUT_STABLE
        val overlay = layoutInflater.inflate(R.layout.activity_horizon_game, null)
        addContentView(
            overlay,
            ViewGroup.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.MATCH_PARENT
            )
        )
        val controlLayout = overlay.findViewById<ControlLayout>(R.id.horizon_control_layout)
        controlLayout.setModifiable(false)
        try {
            controlLayout.loadLayout(null as String?)
        } catch (e: Exception) {
            // Layout default gagal dimuat: game tetap jalan, kontrol kosong.
        }
        controlLayout.toggleControlVisible()
        CallbackBridge.addGrabListener(
            overlay.findViewById<Touchpad>(R.id.horizon_touchpad)
        )
    }
}
