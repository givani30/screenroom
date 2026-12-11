#!/usr/bin/env bash
# Automated release recipe: `just release <version>`.
#
# 1. Guards against a debug-signed APK (SCREENROOM_KEYSTORE_PATH must be set,
#    in the environment or the repository-root .env).
# 2. Runs `just fmt` and `just test` as a gate, before any tree edits.
# 3. Bumps versionCode (monotonic counter) and versionName in screenroom/app/build.gradle.kts.
# 4. Builds the signed universal APK via `just android-release`.
# 5. Verifies the signature (and that it is not the Android debug cert) and both ABIs with apksigner.
# 6. Prints the APK SHA-256 and appends a README implementation-history stub.
set -euo pipefail

VERSION="${1:?usage: just release <version>  (e.g. just release 0.4)}"
if [[ ! "$VERSION" =~ ^[0-9]+(\.[0-9]+)*$ ]]; then
    echo "error: '$VERSION' is not a valid version (expected digits and dots, e.g. 0.4)" >&2
    exit 1
fi

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
GRADLE_FILE="$REPO_ROOT/screenroom/app/build.gradle.kts"
README_FILE="$REPO_ROOT/screenroom/README.md"
APK="$REPO_ROOT/screenroom/app/build/outputs/apk/release/app-release.apk"
ANDROID_HOME="${ANDROID_HOME:-/home/givanib/Android/Sdk}"
if [[ ! -d "$ANDROID_HOME/build-tools" ]]; then
    echo "error: ANDROID_HOME=$ANDROID_HOME does not look like an Android SDK (no build-tools directory)." >&2
    echo "Hint: pass a valid SDK, e.g. ANDROID_HOME=/home/givanib/Android/Sdk just release $VERSION" >&2
    exit 1
fi

step() { printf '\n=== %s ===\n' "$1"; }

# Release-signing guard: build.gradle.kts silently falls back to the Android
# debug keystore when SCREENROOM_KEYSTORE_PATH is unset, and `apksigner verify`
# succeeds on debug-signed APKs — shipping such an APK would look released but
# not be installable/publishable. Refuse to run without a release keystore.
# The keystore may be configured in the environment or in the repository-root
# .env (build.gradle.kts and the README support both), so source .env as a
# fallback before refusing.
if [[ -z "${SCREENROOM_KEYSTORE_PATH:-}" && -f "$REPO_ROOT/.env" ]]; then
    set -a
    # shellcheck disable=SC1091
    source "$REPO_ROOT/.env"
    set +a
fi
if [[ -z "${SCREENROOM_KEYSTORE_PATH:-}" ]]; then
    echo "error: SCREENROOM_KEYSTORE_PATH is not set (environment or repository-root .env)." >&2
    echo "build.gradle.kts would fall back to the Android debug keystore, producing a debug-signed release APK." >&2
    echo "Hint: export SCREENROOM_KEYSTORE_PATH (plus SCREENROOM_KEYSTORE_PASSWORD, SCREENROOM_KEY_ALIAS, SCREENROOM_KEY_PASSWORD) before running: just release $VERSION" >&2
    exit 1
fi

# Safety: refuse to run on top of uncommitted gradle/README edits, so a rerun
# after a failed release can never stack two version bumps unnoticed.
if ! git -C "$REPO_ROOT" diff --quiet HEAD -- screenroom/app/build.gradle.kts screenroom/README.md; then
    echo "error: build.gradle.kts or screenroom/README.md has uncommitted changes." >&2
    echo "Commit or revert them before releasing (the recipe edits both files)." >&2
    exit 1
fi

# Gates run before the version bump: a failing fmt/test gate must leave the
# working tree clean instead of dirtying build.gradle.kts with a bump that
# would then have to be reverted by hand.
step "Running fmt gate (just fmt)"
( cd "$REPO_ROOT" && just fmt )

step "Running test gate (just test)"
( cd "$REPO_ROOT" && just test )

step "Bumping versionCode and setting versionName to $VERSION in build.gradle.kts"
CURRENT_CODE="$(grep -oP 'versionCode = versionOverride \?: \K[0-9]+' "$GRADLE_FILE" || true)"
if [[ -z "$CURRENT_CODE" ]]; then
    echo "error: could not find 'versionCode = versionOverride ?: N' in $GRADLE_FILE" >&2
    exit 1
fi
NEW_CODE=$((CURRENT_CODE + 1))
sed -i \
    -e "s/^        versionCode = versionOverride ?: $CURRENT_CODE$/        versionCode = versionOverride ?: $NEW_CODE/" \
    -e "s/^        versionName = \".*\"$/        versionName = \"$VERSION\"/" \
    "$GRADLE_FILE"
if ! grep -q "versionCode = versionOverride ?: $NEW_CODE" "$GRADLE_FILE" \
    || ! grep -q "versionName = \"$VERSION\"" "$GRADLE_FILE"; then
    echo "error: version bump verification failed; $GRADLE_FILE may need manual fixing" >&2
    exit 1
fi
echo "versionCode: $CURRENT_CODE -> $NEW_CODE, versionName: $VERSION"

step "Building signed universal APK (just android-release)"
( cd "$REPO_ROOT" && ANDROID_HOME="$ANDROID_HOME" just android-release )

if [[ ! -f "$APK" ]]; then
    echo "error: expected APK not found at $APK" >&2
    exit 1
fi

step "Verifying signature and ABIs with apksigner"
APKSIGNER="$(ls -d "$ANDROID_HOME"/build-tools/*/apksigner 2>/dev/null | sort -V | tail -n1 || true)"
if [[ -z "$APKSIGNER" ]]; then
    echo "error: apksigner not found under $ANDROID_HOME/build-tools" >&2
    exit 1
fi
"$APKSIGNER" verify "$APK"
echo "signature verified: $APKSIGNER verify (v1/v2/v3 schemes checked by default)"
# Second half of the debug-signing guard: a present-but-debug keystore (e.g. a
# stale env var) would pass `apksigner verify` but must not ship.
if "$APKSIGNER" verify --print-certs "$APK" | grep -q "CN=Android Debug"; then
    echo "error: $APK is signed with the Android debug certificate (CN=Android Debug)." >&2
    echo "Check that SCREENROOM_KEYSTORE_PATH points at the release keystore, not a debug one." >&2
    exit 1
fi
echo "signing certificate is not the Android debug cert"
APK_LISTING="$(unzip -l "$APK")"
for abi in armeabi-v7a arm64-v8a; do
    if ! grep -q "lib/$abi/libscreenroom_ui.so" <<<"$APK_LISTING"; then
        echo "error: missing lib/$abi/libscreenroom_ui.so in $APK" >&2
        exit 1
    fi
    echo "ABI present: lib/$abi/libscreenroom_ui.so"
done

step "SHA-256"
SHA="$(sha256sum "$APK" | cut -d' ' -f1)"
echo "$SHA  $APK"

step "Appending README implementation-history stub"
DATE="$(date +%F)"
STUB="- **$DATE — Release $VERSION (versionCode $NEW_CODE) — TODO placeholder summary**: Released via \`just release $VERSION\` after the \`just fmt\` + \`just test\` gates; signed universal APK (SHA-256 \`$SHA\`) verified with apksigner, both \`lib/armeabi-v7a\` and \`lib/arm64-v8a\` present. TODO: replace this placeholder with the implementation summary, device verification results, and remaining gaps before sharing the APK."
if grep -qF "## Latest implementation record" "$README_FILE"; then
    # Insert directly under the "Latest implementation record" heading (newest first).
    awk -v stub="$STUB" '
        !inserted && /^## Latest implementation record/ { print; print ""; print stub; inserted = 1; next }
        { print }
    ' "$README_FILE" > "$README_FILE.tmp" && mv "$README_FILE.tmp" "$README_FILE"
else
    echo "error: '## Latest implementation record' heading not found in $README_FILE" >&2
    exit 1
fi

printf '\nDone: release %s (versionCode %s)\nAPK: %s\nSHA-256: %s\n' \
    "$VERSION" "$NEW_CODE" "$APK" "$SHA"
