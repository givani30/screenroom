plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
}

val rustLibraries = layout.buildDirectory.dir("rust/jniLibs")
val upgradeVersion = providers.gradleProperty("screenroomUpgradeVersionCode").map { value ->
    value.toIntOrNull()?.takeIf { it in 2..2_100_000_000 }
        ?: error("screenroomUpgradeVersionCode must be an Android version code greater than 1.")
}.orNull
val localTmdbToken = providers.environmentVariable("SCREENROOM_PREVIEW_TMDB_TOKEN").orElse("").get()
require(localTmdbToken.isEmpty() || localTmdbToken.matches(Regex("[A-Za-z0-9._-]+"))) {
    "SCREENROOM_PREVIEW_TMDB_TOKEN has an invalid format."
}

android {
    namespace = "local.screenroom"
    compileSdk = 36
    ndkVersion = "27.2.12479018"

    defaultConfig {
        applicationId = if (upgradeVersion == null) "local.screenroom.v2" else "local.screenroom"
        manifestPlaceholders["screenroomLabel"] = if (upgradeVersion == null) "Screenroom Rust Preview" else "Screenroom"
        minSdk = 29
        targetSdk = 34
        versionCode = upgradeVersion ?: 1
        versionName = "0.1-preview"
        buildConfigField("String", "TMDB_ACCESS_TOKEN", "\"\"")
    }

    buildFeatures { buildConfig = true }
    buildTypes.named("debug") {
        if (upgradeVersion == null) {
            buildConfigField("String", "TMDB_ACCESS_TOKEN", "\"$localTmdbToken\"")
        }
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    sourceSets["main"].apply {
        java.srcDir("../shared/src/main/java")
        res.srcDir("../app/src/main/res")
        assets.srcDir("../app/src/main/assets")
        jniLibs.srcDir(rustLibraries)
    }
}

kotlin { compilerOptions { jvmTarget.set(org.jetbrains.kotlin.gradle.dsl.JvmTarget.JVM_17) } }

tasks.register("verifyRustLibraries") {
    val directory = rustLibraries
    doLast {
        check(directory.get().asFile.walkTopDown().any { it.name == "libscreenroom_ui.so" }) {
            "Build the Rust library with cargo ndk before packaging. See preview/README.md."
        }
    }
}

tasks.named("preBuild") { dependsOn("verifyRustLibraries") }
