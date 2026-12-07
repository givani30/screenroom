set shell := ["bash", "-eu", "-o", "pipefail", "-c"]

android_target := "armv7-linux-androideabi"
android_abi := "armeabi-v7a"
android_api := "29"

linux:
    cargo run --locked -p screenroom-ui

test:
    cargo test --workspace --locked

fmt:
    cargo +stable fmt --all --check

android-debug:
    rustup target add {{android_target}}
    cargo ndk -t {{android_abi}} -P {{android_api}} -o screenroom/preview/build/rust/jniLibs build --locked -p screenroom-ui --lib
    cd screenroom && ./gradlew :preview:assembleDebug

android-release:
    rustup target add {{android_target}}
    cargo ndk -t {{android_abi}} -P {{android_api}} -o screenroom/preview/build/rust/releaseJniLibs build --release --locked -p screenroom-ui --lib
    cd screenroom && ./gradlew :preview:assembleRelease
