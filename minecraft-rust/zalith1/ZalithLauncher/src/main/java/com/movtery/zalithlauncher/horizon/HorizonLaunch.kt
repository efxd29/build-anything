package com.movtery.zalithlauncher.horizon

import android.content.Context
import android.content.Intent
import android.os.Environment
import android.util.DisplayMetrics
import android.view.WindowManager
import com.movtery.zalithlauncher.feature.accounts.AccountType
import com.movtery.zalithlauncher.feature.accounts.AccountsManager
import com.kdt.mcgui.ProgressLayout
import com.movtery.zalithlauncher.R
import org.json.JSONObject
import java.io.File

/**
 * Play -> Horizon Rust tertanam. Satu versi saja: 26.4.1.
 * Data game di folder publik /storage/emulated/0/Minecraft (gampang
 * diakses file manager, bukan Android/data). Yang diunduh belakangan
 * hanya data hasil prepare (resources/26.4.1) dari file Minecraft
 * milik pengguna sesudah login Microsoft resmi.
 */
object HorizonLaunch {
    val gameDir: File
        get() = File(Environment.getExternalStorageDirectory(), "games/com.mojang")
            .apply { mkdirs() }
    val homeDir: File
        get() = File(gameDir, ".horizon-home")
    val resourcesDir: File
        get() = File(gameDir, "resources/${HorizonBridge.MINECRAFT_VERSION}")

    /** Data prepare sudah ada? Penandanya horizon-resources.json. */
    fun resourcesReady(): Boolean =
        File(resourcesDir, "horizon-resources.json").isFile

    /**
     * Tulis session file resmi Horizon (dibaca sekali lalu dihapus game)
     * dari akun Microsoft Zalith yang sudah login. Akun lokal/offline
     * tidak dibuatkan sesi: game jalan tanpa sesi (singleplayer).
     */
    private fun writeSessionFile(context: Context): File? {
        val account = AccountsManager.currentAccount ?: return null
        if (account.accountType != AccountType.MICROSOFT.type) return null
        if (account.accessToken.isNullOrEmpty() || account.accessToken == "0") return null
        val json = JSONObject()
            .put("name", account.username)
            .put("uuid", account.profileId)
            .put("access_token", account.accessToken)
            .put("user_type", "msa")
        if (!account.xuid.isNullOrEmpty()) json.put("xuid", account.xuid)
        val file = File(context.filesDir, "horizon-session.json")
        file.writeText(json.toString())
        // Game menolak session file yang bisa dibaca pengguna lain.
        file.setReadable(false, false)
        file.setReadable(true, true)
        file.setWritable(false, false)
        file.setWritable(true, true)
        return file
    }

    fun launch(context: Context) {
        if (android.os.Build.VERSION.SDK_INT >= android.os.Build.VERSION_CODES.R &&
            !Environment.isExternalStorageManager()
        ) {
            android.widget.Toast.makeText(
                context,
                "Izinkan akses semua file dulu, lalu tekan Launch lagi",
                android.widget.Toast.LENGTH_LONG
            ).show()
            val intent = Intent(
                android.provider.Settings.ACTION_MANAGE_APP_ALL_FILES_ACCESS_PERMISSION,
                android.net.Uri.parse("package:" + context.packageName)
            )
            context.startActivity(intent)
            return
        }
        gameDir.mkdirs()
        homeDir.mkdirs()
        resourcesDir.mkdirs()
        if (!resourcesReady()) {
            android.widget.Toast.makeText(
                context, "Prepare Minecraft mulai", android.widget.Toast.LENGTH_SHORT
            ).show()
            ProgressLayout.setProgress(
                ProgressLayout.DOWNLOAD_MINECRAFT, 0,
                R.string.newdl_downloading_game_files, 0L, 0L, 0.0
            )
            Thread {
                try {
                    var lastDone = 0L
                    var lastTime = System.currentTimeMillis()
                    var speed = 0.0
                    var lastShown = 0L
                    val progressLock = Any()
                    HorizonPrepare.prepare(context, gameDir, resourcesDir) { message, done, total ->
                        // Progress datang dari banyak thread download:
                        // kunci hitungan kecepatan dan batasi update UI
                        // maks 10x/detik, angka terakhir selalu tampil.
                        synchronized(progressLock) {
                        val nowMs = System.currentTimeMillis()
                        if (done < total && nowMs - lastShown < 100) {
                            return@prepare
                        }
                        lastShown = nowMs
                        val percent =
                            if (total > 0) (done * 100 / total).toInt() else 0
                        // Ikuti original Zalith 1 (MinecraftDownloader):
                        // download pakai string ukuran
                        // "(MB/MB, MB/s)", ekstrak pakai hitungan file.
                        if (total > 100000) {
                            val now = System.currentTimeMillis()
                            if (now > lastTime && done >= lastDone) {
                                speed = (done - lastDone) / 1048576.0 /
                                    ((now - lastTime) / 1000.0)
                                lastDone = done
                                lastTime = now
                            }
                            ProgressLayout.setProgress(
                                ProgressLayout.DOWNLOAD_MINECRAFT, percent,
                                R.string.newdl_downloading_game_files_size,
                                done / 1048576.0, total / 1048576.0, speed
                            )
                        } else {
                            ProgressLayout.setProgress(
                                ProgressLayout.DOWNLOAD_MINECRAFT, percent,
                                R.string.newdl_extracting_native_libraries,
                                done, total
                            )
                        }
                        }
                    }
                    ProgressLayout.clearProgress(ProgressLayout.DOWNLOAD_MINECRAFT)
                    android.os.Handler(android.os.Looper.getMainLooper()).post {
                        launch(context)
                    }
                } catch (e: Exception) {
                    ProgressLayout.clearProgress(ProgressLayout.DOWNLOAD_MINECRAFT)
                    android.os.Handler(android.os.Looper.getMainLooper()).post {
                        android.widget.Toast.makeText(
                            context,
                            "Prepare gagal: ${e.message}",
                            android.widget.Toast.LENGTH_LONG
                        ).show()
                    }
                }
            }.start()
            return
        }
        val sessionFile = writeSessionFile(context)
        val metrics = DisplayMetrics()
        @Suppress("DEPRECATION")
        (context.getSystemService(Context.WINDOW_SERVICE) as WindowManager)
            .defaultDisplay.getRealMetrics(metrics)
        val config = JSONObject()
            .put("gameDir", gameDir.absolutePath)
            .put("home", homeDir.absolutePath)
            .put("resources", resourcesDir.absolutePath)
            .put("sessionFile", sessionFile?.absolutePath ?: "")
            .put("width", metrics.widthPixels)
            .put("height", metrics.heightPixels)
        // Dibaca bridge Rust dari internal_data_path saat android_main.
        File(context.filesDir, "horizon-launch.json").writeText(config.toString())
        context.startActivity(Intent(context, HorizonGameActivity::class.java))
    }
}
