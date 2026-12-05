plugins {
    id("com.android.application")
}

// Release builds pass -PsabiVersion=1.2.3 (from the git tag); the version
// code follows it: 1.2.3 -> 1002003.
val sabiVersion = (findProperty("sabiVersion") as String?) ?: "0.1.0"
val sabiVersionCode = sabiVersion.split(".").map { it.toInt() }.let { (a, b, c) -> a * 1_000_000 + b * 1_000 + c }

android {
    namespace = "io.github.kemonoelite.sabiresonance"
    // GeckoView 161 is built against Android 17 QPR2 (API 37.2), so the app
    // must compile against at least that. AGP downloads the platform if needed.
    compileSdk {
        version = release(37) {
            minorApiLevel = 2
        }
    }

    defaultConfig {
        applicationId = "io.github.kemonoelite.sabiresonance"
        minSdk = 26
        targetSdk = 35
        versionCode = sabiVersionCode
        versionName = sabiVersion
        // GeckoView ships native code for every ABI; keep only 64-bit ARM
        // (practically every phone from the last years) to keep the APK small.
        ndk { abiFilters += listOf("arm64-v8a") }
    }

    buildTypes {
        release {
            isMinifyEnabled = false
            // Signed by CI with apksigner.
        }
    }

    buildFeatures { buildConfig = true }

    // Android's default for assets also skips every folder whose name starts
    // with "_" (and files starting with "."). uBlock Origin keeps all its text
    // in `_locales`, so with the default the built-in uBlock Origin would be
    // missing its language files. This is the default minus the "_" rule.
    androidResources {
        ignoreAssetsPattern = "!.svn:!.git:!.ds_store:!*.scc:.*:!CVS:!thumbs.db:!picasa.ini:!*~"
    }

    // Compress the native libraries inside the APK. Newer build tools store
    // them uncompressed by default (Android can then run them straight from
    // the APK), which roughly doubles the size of a GeckoView APK: libxul.so
    // alone is far bigger uncompressed. Compressed, Android unpacks them once
    // at install instead: a much smaller download for a bit more storage.
    packaging {
        jniLibs { useLegacyPackaging = true }
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
}

dependencies {
    // Always the newest GeckoView release at build time: the browser engine
    // gets security fixes every few weeks, so each Sabi Resonance release should
    // carry the latest one.
    implementation("org.mozilla.geckoview:geckoview:+")
    implementation("androidx.core:core-ktx:1.19.1")
    implementation("androidx.activity:activity-ktx:1.9.3")
}
