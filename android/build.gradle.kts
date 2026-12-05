buildscript {
    repositories {
        google()
        mavenCentral()
    }
    dependencies {
        // AGP 9 compiles Kotlin itself (built-in Kotlin) using the Kotlin Gradle
        // plugin it ships with (2.2.x). Current GeckoView pulls in kotlin-stdlib
        // 2.4.x, which that compiler can't read, so raise the Kotlin version here.
        // Keep this at or above the kotlin-stdlib version GeckoView brings in.
        classpath("org.jetbrains.kotlin:kotlin-gradle-plugin:2.4.21")
    }
}

plugins {
    // No separate Kotlin plugin: AGP 9 applies Kotlin itself.
    // Current GeckoView pulls in AndroidX libraries that need AGP 9.1+.
    id("com.android.application") version "9.5.1" apply false
}
