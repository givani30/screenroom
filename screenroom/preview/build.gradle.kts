plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
}

val debugRustLibraries = layout.buildDirectory.dir("rust/jniLibs")
val releaseRustLibraries = layout.buildDirectory.dir("rust/releaseJniLibs")
val graphicsBackend = providers.gradleProperty("screenroomGraphicsBackend").orElse("auto").get()
require(graphicsBackend in setOf("auto", "vulkan", "gles")) {
    "screenroomGraphicsBackend must be auto, vulkan, or gles."
}
val upgradeVersion = providers.gradleProperty("screenroomUpgradeVersionCode").map { value ->
    value.toIntOrNull()?.takeIf { it in 2..2_100_000_000 }
        ?: error("screenroomUpgradeVersionCode must be an Android version code greater than 1.")
}.orNull
val localTmdbToken = providers.environmentVariable("SCREENROOM_PREVIEW_TMDB_TOKEN").orElse("").get()
require(localTmdbToken.isEmpty() || localTmdbToken.matches(Regex("[A-Za-z0-9._-]+"))) {
    "SCREENROOM_PREVIEW_TMDB_TOKEN has an invalid format."
}
// Explicit opt-in for embedding the owner's personal TMDB token in the separate
// optimized preview. The file path is provided; the token value itself is read at
// build time and never recorded in this repository.
val personalTmdbTokenFile = providers.gradleProperty("screenroomPersonalTmdbTokenFile")
    .orElse(providers.environmentVariable("SCREENROOM_PERSONAL_TMDB_TOKEN_FILE"))
    .orElse("")
    .get()
val personalTmdbToken = if (personalTmdbTokenFile.isEmpty()) "" else run {
    val file = file(personalTmdbTokenFile)
    check(file.isFile) { "screenroomPersonalTmdbTokenFile does not point to a readable file." }
    val lines = file.readLines().mapNotNull { line ->
        val separator = line.indexOf('=')
        if (separator <= 0) return@mapNotNull null
        line.substring(0, separator).trim() to line.substring(separator + 1).trim()
    }.toMap()
    val token = lines["TMDB_ACCESS_TOKEN"] ?: lines["TVDB_LOCAL_ACCESS_TOKEN"] ?: ""
    check(token.matches(Regex("[A-Za-z0-9._-]+"))) {
        "The TMDB token file has no valid TMDB_ACCESS_TOKEN (or TVDB_LOCAL_ACCESS_TOKEN) entry."
    }
    token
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
        buildConfigField("String", "GRAPHICS_BACKEND", "\"$graphicsBackend\"")
        buildConfigField("String", "TMDB_ACCESS_TOKEN", "\"\"")
    }

    buildFeatures { buildConfig = true }
    // Cargo emits this dependency's standalone cdylib too. Screenroom links its Rust code statically.
    packaging.jniLibs.excludes += "**/libgpui_mobile.so"
    buildTypes.named("debug") {
        if (upgradeVersion == null) {
            buildConfigField("String", "TMDB_ACCESS_TOKEN", "\"$localTmdbToken\"")
        }
    }
    buildTypes.named("release") {
        if (upgradeVersion == null && personalTmdbToken.isNotEmpty()) {
            buildConfigField("String", "TMDB_ACCESS_TOKEN", "\"$personalTmdbToken\"")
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
    }
    sourceSets["debug"].jniLibs.srcDir(debugRustLibraries)
    sourceSets["release"].jniLibs.srcDir(releaseRustLibraries)
}

kotlin { compilerOptions { jvmTarget.set(org.jetbrains.kotlin.gradle.dsl.JvmTarget.JVM_17) } }

listOf("Debug" to debugRustLibraries, "Release" to releaseRustLibraries).forEach { (variant, directory) ->
    val verify = tasks.register("verify${variant}RustLibraries") {
        doLast {
            check(directory.get().asFile.listFiles().orEmpty().any { abi ->
                abi.resolve("libscreenroom_ui.so").isFile
            }) {
                "Build the $variant Rust library into ${directory.get().asFile}. See preview/README.md."
            }
        }
    }
    tasks.matching { it.name == "pre${variant}Build" }.configureEach { dependsOn(verify) }
}
