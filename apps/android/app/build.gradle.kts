plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
    id("org.jetbrains.kotlin.plugin.compose")
}

android {
    namespace = "id.my.elkhair.goshell"
    compileSdk = 36
    // NDK dipakai Gradle untuk men-strip simbol debug dari libgoshell_core.so
    ndkVersion = "29.0.14206865"

    defaultConfig {
        // Keputusan terbuka T2 (docs/RANCANGAN-ANDROID.md §13)
        applicationId = "id.my.elkhair.goshell"
        minSdk = 28
        targetSdk = 36
        versionCode = 132
        versionName = "1.3.2"
        // armeabi-v7a: HP 32-bit lama (mis. Galaxy A10s) masih dipakai di lapangan
        ndk { abiFilters += listOf("arm64-v8a", "armeabi-v7a", "x86_64") }
    }

    // Kunci rilis dari environment (CI: secret repo). Tanpa itu, build rilis ditandatangani kunci debug — UJI SAJA.
    val releaseKeystore = System.getenv("GOSHELL_KEYSTORE")?.let { file(it) }?.takeIf { it.exists() }
    signingConfigs {
        if (releaseKeystore != null) create("release") {
            storeFile = releaseKeystore
            storePassword = System.getenv("GOSHELL_KEYSTORE_PASSWORD")
            keyAlias = System.getenv("GOSHELL_KEY_ALIAS")
            keyPassword = System.getenv("GOSHELL_KEY_PASSWORD")
        }
    }

    buildTypes {
        release {
            isMinifyEnabled = true
            isShrinkResources = true
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"), "proguard-rules.pro")
            signingConfig = if (releaseKeystore != null) signingConfigs.getByName("release") else signingConfigs.getByName("debug")
        }
    }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
    kotlin { jvmToolchain(17) }
    buildFeatures { compose = true }
    packaging {
        // .so dari scripts/build-core-android.ps1 (src/main/jniLibs)
        jniLibs {
            useLegacyPackaging = false
            // JNI terminal-emulator hanya untuk proses lokal (TerminalSession Termux) — tidak dipakai GoShell
            excludes += "**/libtermux.so"
        }
    }
}

dependencies {
    // Binding UniFFI (Kotlin) membutuhkan JNA dan coroutines
    implementation("net.java.dev.jna:jna:5.17.0@aar")
    implementation("org.jetbrains.kotlinx:kotlinx-coroutines-android:1.10.2")

    // Mesin terminal Termux (Apache 2.0) — RANCANGAN-ANDROID K2. Tampilannya (terminal-view) disalin & diubah
    // di paket termview karena TerminalSession Termux hanya bisa menjalankan proses lokal, bukan sesi SSH.
    // 0.118.3 belum dibangun JitPack; 0.118.0 adalah versi terbaru yang tersedia.
    implementation("com.termux.termux-app:terminal-emulator:0.118.0")
    implementation("androidx.annotation:annotation:1.9.1")

    implementation(platform("androidx.compose:compose-bom:2025.06.01"))
    implementation("androidx.compose.ui:ui")
    implementation("androidx.compose.material3:material3")
    // Ikon Material (R8 membuang ikon yang tidak dipakai di build rilis)
    implementation("androidx.compose.material:material-icons-extended")
    implementation("androidx.activity:activity-compose:1.10.1")
    implementation("androidx.lifecycle:lifecycle-runtime-ktx:2.9.1")
    // Kunci otomatis saat app ke latar (ProcessLifecycleOwner)
    implementation("androidx.lifecycle:lifecycle-process:2.9.1")
    // Buka vault dengan biometrik + kunci Android Keystore (RANCANGAN-ANDROID §6.1)
    implementation("androidx.biometric:biometric:1.1.0")
    implementation("androidx.fragment:fragment-ktx:1.8.8")
    // Google Drive (appDataFolder) lewat Google Identity Services — token berumur pendek, tanpa client secret
    implementation("com.google.android.gms:play-services-auth:21.3.0")
    implementation("org.jetbrains.kotlinx:kotlinx-coroutines-play-services:1.10.2")
    testImplementation("junit:junit:4.13.2")
}
