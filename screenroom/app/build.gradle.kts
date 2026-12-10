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
val sideBySide = providers.gradleProperty("screenroomSideBySide").orElse("false").get().toBoolean()
val versionOverride = providers.gradleProperty("screenroomVersionCode").map { value ->
    value.toIntOrNull()?.takeIf { it in 1..2_100_000_000 }
        ?: error("screenroomVersionCode must be a positive Android version code.")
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
val keystorePath = (envValues["SCREENROOM_KEYSTORE_PATH"] ?: System.getenv("SCREENROOM_KEYSTORE_PATH"))
    ?.takeIf { it.isNotBlank() }
val releaseKeystorePassword = (envValues["SCREENROOM_KEYSTORE_PASSWORD"] ?: System.getenv("SCREENROOM_KEYSTORE_PASSWORD"))
    ?.takeIf { it.isNotBlank() }
val releaseKeyAlias = (envValues["SCREENROOM_KEY_ALIAS"] ?: System.getenv("SCREENROOM_KEY_ALIAS"))
    ?.takeIf { it.isNotBlank() }
val releaseKeyPassword = (envValues["SCREENROOM_KEY_PASSWORD"] ?: System.getenv("SCREENROOM_KEY_PASSWORD"))
    ?.takeIf { it.isNotBlank() }
val releaseKeystoreFile = keystorePath?.let { path ->
    val candidate = File(path)
    val resolved = if (candidate.isAbsolute) candidate else rootProject.layout.projectDirectory.dir("..").asFile.resolve(path)
    require(resolved.isFile) {
        "SCREENROOM_KEYSTORE_PATH does not point to a file: ${resolved.path}"
    }
    require(!releaseKeystorePassword.isNullOrBlank() && !releaseKeyAlias.isNullOrBlank() && !releaseKeyPassword.isNullOrBlank()) {
        "SCREENROOM_KEYSTORE_PASSWORD, SCREENROOM_KEY_ALIAS, and SCREENROOM_KEY_PASSWORD must be set when SCREENROOM_KEYSTORE_PATH is set."
    }
    resolved
}

android {
    namespace = "local.screenroom"
    compileSdk = 36
    ndkVersion = "27.2.12479018"

    defaultConfig {
        applicationId = if (sideBySide) "local.screenroom.v2" else "local.screenroom"
        manifestPlaceholders["screenroomLabel"] = if (sideBySide) "Screenroom Dev" else "Screenroom"
        minSdk = 29
        targetSdk = 34
        versionCode = versionOverride ?: 6
        versionName = "0.3"
        buildConfigField("String", "GRAPHICS_BACKEND", "\"$graphicsBackend\"")
        buildConfigField("String", "TMDB_ACCESS_TOKEN", "\"$tmdbToken\"")
    }

    buildFeatures { buildConfig = true }
    if (releaseKeystoreFile != null) {
        signingConfigs {
            create("release") {
                storeFile = releaseKeystoreFile
                storePassword = releaseKeystorePassword
                keyAlias = releaseKeyAlias
                keyPassword = releaseKeyPassword
            }
        }
    }
    buildTypes {
        getByName("release") {
            signingConfig = signingConfigs.findByName("release") ?: signingConfigs.getByName("debug")
        }
    }
    // Cargo emits this dependency's standalone cdylib too. Screenroom links its Rust code statically.
    packaging.jniLibs.excludes += "**/libgpui_mobile.so"
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    sourceSets["debug"].jniLibs.srcDir(debugRustLibraries)
    sourceSets["release"].jniLibs.srcDir(releaseRustLibraries)
}

kotlin { compilerOptions { jvmTarget.set(org.jetbrains.kotlin.gradle.dsl.JvmTarget.JVM_17) } }

val requiredDebugAbis = listOf("armeabi-v7a")
val requiredReleaseAbis = listOf("armeabi-v7a", "arm64-v8a")

listOf(
    Triple("Debug", debugRustLibraries, requiredDebugAbis),
    Triple("Release", releaseRustLibraries, requiredReleaseAbis),
).forEach { (variant, directory, abis) ->
    val verify = tasks.register("verify${variant}RustLibraries") {
        doLast {
            val root = directory.get().asFile
            val missing = abis.filterNot { abi -> root.resolve("$abi/libscreenroom_ui.so").isFile }
            check(missing.isEmpty()) {
                "Missing $variant Rust libraries for ABIs ${missing.joinToString()} in $root. Run `just android-${variant.lowercase()}`."
            }
        }
    }
    tasks.matching { it.name == "pre${variant}Build" }.configureEach { dependsOn(verify) }
}
