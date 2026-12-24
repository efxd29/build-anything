package com.movtery.zalithlauncher.horizon

/**
 * Mesin game = Horizon Rust original tertanam di APK (libhorizon_android.so).
 * Tidak ada JVM/JRE/LWJGL Java. Data game hasil prepare diunduh belakangan
 * dari file Minecraft milik pengguna sesudah login Microsoft resmi.
 */
object HorizonBridge {
    const val MINECRAFT_VERSION = "26.4.1"
    const val HORIZON_NIGHTLY = "2026-12-23-4d72ee1"

    init {
        System.loadLibrary("horizon_android")
    }

    external fun nativeVersion(): String
}
