package com.movtery.zalithlauncher.horizon

import android.os.Bundle
import android.util.Log
import android.view.ViewGroup
import android.view.WindowManager
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import com.google.androidgamesdk.GameActivity
import com.movtery.zalithlauncher.R
import net.kdt.pojavlaunch.Tools
import net.kdt.pojavlaunch.customcontrols.ControlLayout
import net.kdt.pojavlaunch.customcontrols.mouse.Touchpad
import org.lwjgl.glfw.CallbackBridge
import java.io.File

/**
 * Layar game: Surface milik winit/Horizon di dalam GameActivity
 * (lib_name=horizon_android), overlay-nya kontrol virtual Zalith 1
 * utuh (LayerController). Input tombol/touchpad masuk lewat
 * CallbackBridge ke antrean seam Rust, bukan GLFW/JVM lagi.
 *
 * Kenapa bukan NativeActivity: NativeActivity memanggil
 * getWindow().takeSurface(this) di onCreate, yang mematikan gambar
 * seluruh view hierarchy activity itu, jadi overlay kontrol yang
 * dipasang lewat addContentView tidak akan pernah tampil (terbukti
 * di tes #44: layar hitam, kontrol kosong). GameActivity memasang
 * SurfaceView sebagai content view biasa, jadi overlay Zalith bisa
 * digambar dan menerima sentuhan di atas surface game.
 */
class HorizonGameActivity : GameActivity() {

    private fun shellLog(message: String) {
        Log.i("HorizonShell", message)
        try {
            val dir = File(
                android.os.Environment.getExternalStorageDirectory(),
                "games/com.mojang"
            ).apply { mkdirs() }
            File(dir, "horizon-shell.log").appendText(
                "${java.util.Date()} $message\n"
            )
        } catch (e: Exception) {
            Log.w("HorizonShell", "gagal menulis horizon-shell.log", e)
        }
    }

    /**
     * Proses :game yang mati tidak sempat menulis pesan abort/panic ke
     * file. Buffer logcat milik app sendiri masih menyimpannya (termasuk
     * tag RustStdoutStderr), jadi proses berikutnya menyalinnya ke file.
     */
    private fun dumpLogcat() {
        try {
            val dir = File(
                android.os.Environment.getExternalStorageDirectory(),
                "games/com.mojang"
            ).apply { mkdirs() }
            val out = File(dir, "horizon-logcat.log")
            Runtime.getRuntime()
                .exec(arrayOf("logcat", "-d", "-t", "600", "-f", out.absolutePath))
                .waitFor()
        } catch (e: Exception) {
            Log.w("HorizonShell", "gagal menyalin logcat", e)
        }
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        // Sebelum super.onCreate (yang memuat library native): salin dulu
        // jejak crash proses sebelumnya.
        File(
            android.os.Environment.getExternalStorageDirectory(),
            "games/com.mojang/horizon-logcat.log"
        ).delete()
        dumpLogcat()
        super.onCreate(savedInstanceState)
        shellLog("HorizonGameActivity.onCreate selesai, memasang overlay kontrol")
        // Proses :game tidak pernah melewati inisialisasi launcher:
        // PathManager (lateinit) wajib diisi sebelum loadLayout
        // membaca FILE_CTRLDEF_FILE, kalau tidak kontrolnya kosong.
        com.movtery.zalithlauncher.utils.path.PathManager.initContextConstants(this)
        Tools.currentDisplayMetrics = resources.displayMetrics
        window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        // Fullscreen disembunyikan saat window fokus (onWindowFocusChanged),
        // bukan di onCreate, supaya tidak memicu recreate berulang.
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
            shellLog("layout kontrol Zalith termuat")
        } catch (e: Exception) {
            // Jangan ditelan diam-diam: catat persis errornya.
            shellLog("loadLayout kontrol GAGAL: ${Log.getStackTraceString(e)}")
        }
        controlLayout.toggleControlVisible()
        CallbackBridge.addGrabListener(
            overlay.findViewById<Touchpad>(R.id.horizon_touchpad)
        )
        shellLog("overlay kontrol terpasang dan ditampilkan")
    }

    override fun onWindowFocusChanged(hasFocus: Boolean) {
        super.onWindowFocusChanged(hasFocus)
        shellLog("onWindowFocusChanged hasFocus=$hasFocus")
        if (hasFocus) {
            WindowCompat.setDecorFitsSystemWindows(window, false)
            WindowInsetsControllerCompat(window, window.decorView).apply {
                hide(WindowInsetsCompat.Type.systemBars())
                systemBarsBehavior =
                    WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
            }
        }
    }

    override fun onResume() {
        super.onResume()
        shellLog("onResume")
    }

    override fun onPause() {
        shellLog("onPause isFinishing=$isFinishing isChangingConfigurations=$isChangingConfigurations")
        super.onPause()
    }

    override fun onStop() {
        shellLog("onStop isFinishing=$isFinishing isChangingConfigurations=$isChangingConfigurations")
        super.onStop()
    }

    override fun onDestroy() {
        shellLog("onDestroy isFinishing=$isFinishing isChangingConfigurations=$isChangingConfigurations")
        super.onDestroy()
    }
}
