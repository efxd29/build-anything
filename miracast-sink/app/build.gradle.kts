import org.jetbrains.kotlin.gradle.dsl.JvmTarget

plugins {
    alias(libs.plugins.android.application)
    alias(libs.plugins.kotlin.android)
}

android {
    namespace = "id.hirara.wfdsink"
    compileSdk = 36

    defaultConfig {
        applicationId = "id.hirara.wfdsink"
        minSdk = 26
        targetSdk = 36
        versionCode = 2
        versionName = "0.2-proto"
    }

    buildTypes {
        release {
            isMinifyEnabled = false
        }
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
}

kotlin {
    compilerOptions {
        jvmTarget.set(JvmTarget.JVM_17)
    }
}

dependencies {
    // Stack ADB untuk koneksi ke perangkat sendiri (Wireless Debugging):
    // modul libadb-android yang divendor + pola AdbIdentity/AdbDeviceConnection/
    // AdbSync/discovery mDNS di paket id.hirara.wfdsink.adb. Semua divendor dari
    // project scrcpy-remote-mod; versi disamakan di gradle/libs.versions.toml.
    implementation(project(":libadb"))
    implementation(libs.bouncycastle.pkix)
    implementation(libs.androidx.annotation)
    implementation(libs.kotlinx.coroutines.android)
    implementation(libs.conscrypt.android)
}

// Aset wfd-helper.dex TIDAK disimpan di repo: ia dihasilkan dari source Java di
// helper/ oleh helper/build-helper.sh (javac + d8) dan disalin ke
// app/src/main/assets/ sebelum assembleDebug — di CI oleh langkah khusus di
// workflow wfdsink, di lokal oleh build-helper.sh itu sendiri. Build tanpa
// langkah itu tetap lolos; app akan melaporkan aset helper tidak tersedia.
