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
        versionCode = 1
        versionName = "0.1-proto"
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

// Prototype ini sengaja tanpa dependency sama sekali: semua API yang dipakai
// (WifiP2pManager, WifiP2pWfdInfo, ServerSocket) adalah API framework Android.
dependencies {
}
