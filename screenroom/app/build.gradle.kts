plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
    id("org.jetbrains.kotlin.plugin.compose")
}
// A checkout with no local .env builds without TMDB artwork.
val env = rootProject.layout.projectDirectory.file("../.env")
val envValues = providers.fileContents(env).asText.orNull.orEmpty().lineSequence().mapNotNull { line ->
    val parts = line.trim().removePrefix("export ").split('=', limit = 2)
    if (parts.size == 2) parts[0].trim() to parts[1].trim().trim('"', '\'') else null
}.toMap()
val rehearsalVersion = providers.gradleProperty("screenroomLegacyVersionCode").map { value ->
    value.toIntOrNull()?.takeIf { it in 1..2_100_000_000 }
        ?: error("screenroomLegacyVersionCode must be a positive Android version code.")
}.orNull
val tmdbToken = if (rehearsalVersion != null) ""
    else (envValues["TMDB_ACCESS_TOKEN"] ?: envValues["TVDB_LOCAL_ACCESS_TOKEN"]).orEmpty()
require(tmdbToken.isEmpty() || tmdbToken.matches(Regex("[A-Za-z0-9._-]+"))) {
    "The TMDB token in .env has an invalid format."
}

android {
    namespace = "local.screenroom"
    compileSdk = 36
    defaultConfig {
        applicationId = "local.screenroom"
        minSdk = 29
        targetSdk = 34
        versionCode = rehearsalVersion ?: 1
        versionName = "0.1"
        buildConfigField("String", "TMDB_ACCESS_TOKEN", "\"$tmdbToken\"")
    }
    compileOptions { sourceCompatibility = JavaVersion.VERSION_17; targetCompatibility = JavaVersion.VERSION_17 }
    buildTypes {
        create("tvPreview") {
            initWith(getByName("release"))
            signingConfig = signingConfigs.getByName("debug")
            matchingFallbacks += "release"
            isMinifyEnabled = true
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"))
        }
    }
    sourceSets["main"].java.srcDir("../shared/src/main/java")
    buildFeatures { compose = true; buildConfig = true }
}
dependencies {
    implementation("androidx.activity:activity-compose:1.10.1")
    implementation("androidx.compose.foundation:foundation:1.8.2")
    implementation("androidx.tv:tv-material:1.0.0")
    implementation("io.coil-kt:coil-compose:2.7.0")
    implementation("com.squareup.okhttp3:okhttp:4.12.0")
    implementation("androidx.palette:palette:1.0.0")
}
kotlin { compilerOptions { jvmTarget.set(org.jetbrains.kotlin.gradle.dsl.JvmTarget.JVM_17) } }
