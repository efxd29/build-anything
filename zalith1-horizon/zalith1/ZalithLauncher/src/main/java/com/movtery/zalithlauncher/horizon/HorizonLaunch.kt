package com.movtery.zalithlauncher.horizon

import android.content.Context
import android.content.Intent
import android.os.Environment
import android.util.DisplayMetrics
import android.view.WindowManager
import android.widget.Toast
import com.movtery.zalithlauncher.feature.accounts.AccountType
import com.movtery.zalithlauncher.feature.accounts.AccountsManager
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
        get() = File(Environment.getExternalStorageDirectory(), "Minecraft")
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
        gameDir.mkdirs()
        homeDir.mkdirs()
        resourcesDir.mkdirs()
        if (!resourcesReady()) {
            Toast.makeText(
                context,
                "Data Horizon ${HorizonBridge.MINECRAFT_VERSION} belum ada di " +
                    "${resourcesDir.absolutePath}. Engine-nya sudah tertanam, " +
                    "data prepare-nya yang belum diunduh.",
                Toast.LENGTH_LONG
            ).show()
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
