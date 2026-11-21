plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
    id("org.jetbrains.kotlin.plugin.compose")
}

android {
    namespace = "id.go.gorontaloprov.goshell"
    compileSdk = 36
    // NDK dipakai Gradle untuk men-strip simbol debug dari libgoshell_core.so
    ndkVersion = "29.0.14206865"

    defaultConfig {
        // Keputusan terbuka T2 (docs/RANCANGAN-ANDROID.md §13)
        applicationId = "id.go.gorontaloprov.goshell"
        minSdk = 28
        targetSdk = 36
        versionCode = 1
        versionName = "0.1.0-poc"
        ndk { abiFilters += listOf("arm64-v8a", "x86_64") }
    }

    buildTypes {
        release {
            isMinifyEnabled = true
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"), "proguard-rules.pro")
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
        jniLibs { useLegacyPackaging = false }
    }
}

dependencies {
    // Binding UniFFI (Kotlin) membutuhkan JNA dan coroutines
    implementation("net.java.dev.jna:jna:5.17.0@aar")
    implementation("org.jetbrains.kotlinx:kotlinx-coroutines-android:1.10.2")

    implementation(platform("androidx.compose:compose-bom:2025.06.01"))
    implementation("androidx.compose.ui:ui")
    implementation("androidx.compose.material3:material3")
    implementation("androidx.activity:activity-compose:1.10.1")
    implementation("androidx.lifecycle:lifecycle-runtime-ktx:2.9.1")
}
