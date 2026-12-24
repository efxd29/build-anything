package com.movtery.zalithlauncher.horizon

/**
 * Mesin game = Horizon Rust original tertanam di APK (libhorizon_android.so).
 * Tidak ada JVM/JRE/LWJGL Java. Data game hasil prepare diunduh belakangan
 * dari file Minecraft milik pengguna sesudah login Microsoft resmi.
 */
object HorizonBridge {
    const val MINECRAFT_VERSION = "26.4.1"
    const val HORIZON_NIGHTLY = "2026-12-24-ee172b7"

    // Library TIDAK dimuat saat objek disentuh: konstanta versi dipakai
    // launcher, dan memuat engine 163 MB di proses launcher membuat
    // startup crash sebelum UI tampil (build #5). Panggil
    // ensureNativeLoaded() dulu di proses game sebelum nativeVersion().
    @Volatile
    private var nativeLoaded = false

    fun ensureNativeLoaded() {
        if (!nativeLoaded) {
            synchronized(this) {
                if (!nativeLoaded) {
                    System.loadLibrary("horizon_android")
                    nativeLoaded = true
                }
            }
        }
    }

    external fun nativeVersion(): String
}
