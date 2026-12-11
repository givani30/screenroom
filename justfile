set shell := ["bash", "-eu", "-o", "pipefail", "-c"]

android_debug_target := "armv7-linux-androideabi"
android_debug_abi := "armeabi-v7a"
android_release_targets := "armv7-linux-androideabi aarch64-linux-android"
android_api := "29"

linux:
    cargo run --locked -p screenroom-ui

test:
    cargo test --workspace --locked

fmt:
    cargo +stable fmt --all --check

android-debug:
    rustup target add {{android_debug_target}}
    if [ -n "${ANDROID_HOME:-}" ]; then unset ANDROID_SDK_ROOT; fi; cargo ndk -t {{android_debug_abi}} -P {{android_api}} -o screenroom/app/build/rust/jniLibs build --locked -p screenroom-ui --lib
    cd screenroom && if [ -n "${ANDROID_HOME:-}" ]; then unset ANDROID_SDK_ROOT; fi; ./gradlew :app:assembleDebug

release VERSION:
    ANDROID_HOME="${ANDROID_HOME:-/home/givanib/Android/Sdk}" bash scripts/release.sh '{{VERSION}}'

android-release:
    rustup target add {{android_release_targets}}
    if [ -n "${ANDROID_HOME:-}" ]; then unset ANDROID_SDK_ROOT; fi; cargo ndk -t armeabi-v7a -t arm64-v8a -P {{android_api}} -o screenroom/app/build/rust/releaseJniLibs build --release --locked -p screenroom-ui --lib
    cd screenroom && if [ -n "${ANDROID_HOME:-}" ]; then unset ANDROID_SDK_ROOT; fi; ./gradlew :app:assembleRelease
