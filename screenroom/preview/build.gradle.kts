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
val env = rootProject.layout.projectDirectory.file("../.env")
val envValues = providers.fileContents(env).asText.orNull.orEmpty().lineSequence().mapNotNull { line ->
    val parts = line.trim().removePrefix("export ").split('=', limit = 2)
    if (parts.size == 2) parts[0].trim() to parts[1].trim().trim('"', '\'') else null
}.toMap()
val tmdbToken = envValues["TMDB_ACCESS_TOKEN"].orEmpty()
require(tmdbToken.isEmpty() || tmdbToken.matches(Regex("[A-Za-z0-9._-]+"))) {
    "TMDB_ACCESS_TOKEN in the repository .env has an invalid format."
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
        buildConfigField("String", "TMDB_ACCESS_TOKEN", "\"$tmdbToken\"")
    }

    buildFeatures { buildConfig = true }
    // Cargo emits this dependency's standalone cdylib too. Screenroom links its Rust code statically.
    packaging.jniLibs.excludes += "**/libgpui_mobile.so"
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
