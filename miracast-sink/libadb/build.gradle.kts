// Modul libadb-android 3.1.1 yang DIVENDOR dari project scrcpy-remote-mod
// (third_party/libadb di sana), termasuk patch lokal yang tercatat di PATCHES.txt.
// Lihat COPYING / LICENSES / upstream-manifest.json untuk lisensi dan asal file.
//
// Perbedaan dari build.gradle.kts asal di scrcpy-remote-mod: blok diagnostik
// penonaktifan unit test tidak ikut disalin (itu urusan CI project asal, dan
// assembleDebug tidak menjalankan unit test).
plugins {
    alias(libs.plugins.android.library)
}

android {
    namespace = "io.github.muntashirakon.adb"
    compileSdk = 36
    defaultConfig { minSdk = 26 }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_1_8
        targetCompatibility = JavaVersion.VERSION_1_8
    }
}

dependencies {
    implementation(libs.androidx.annotation)
    implementation(libs.bouncycastle.pkix)
}
