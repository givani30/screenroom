plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
}

val rustLibraries = layout.buildDirectory.dir("rust/jniLibs")

android {
    namespace = "local.screenroom"
    compileSdk = 36
    ndkVersion = "27.2.12479018"

    defaultConfig {
        applicationId = "local.screenroom.v2"
        minSdk = 29
        targetSdk = 34
        versionCode = 1
        versionName = "0.1-preview"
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
