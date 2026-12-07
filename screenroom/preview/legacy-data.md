# Kotlin launcher data to preserve on update

The source reference is `f7d525b`. The update rehearsal must use the `local.screenroom` package and the same signing key as the legacy APK. The separate `local.screenroom.v2` preview has its own app storage and Keystore identity.

| SharedPreferences file | Key | Legacy encoding and behavior |
| --- | --- | --- |
| `screenroom` | `pins` | Comma-delimited, ordered package IDs. The missing key uses the built-in favorites. |
| `screenroom` | `compactUi` | Boolean, default false. |
| `screenroom` | `clock24` | Boolean, default true. |
| `screenroom` | `glow` | Boolean, default true. |
| `screenroom` | `discoveryRowOrder` | Pipe-delimited row IDs. The legacy reader drops unknown IDs, deduplicates entries and appends missing known rows. |
| `screenroom` | `hiddenRows` | String set of hidden row IDs, default empty. |
| `sources` | `jellyfin` | Trimmed server base URL. |
| `sources` | `jellyUser` | Jellyfin user ID. |
| `sources` | `jellyToken` | Two no-wrap Base64 fields separated by a colon. The first is the AES-GCM IV and the second is authenticated ciphertext. An empty value disconnects Jellyfin. |

`MediaRepository` uses Android Keystore alias `screenroom-sources` with AES/GCM/NoPadding and a 128-bit authentication tag. Preserve this alias and keep plaintext credentials out of migration markers, diagnostics, and fixtures.

The release rehearsal also needs to check system state keyed by package or component. That includes preferred Home, the opt-in `local.screenroom.HomeOverride` accessibility service, display-over-other-apps access, and TV listings permission. TMDB's token is supplied through build configuration. The TMDB match and trending preference files are caches whose compatibility must be checked separately.

## Rehearsal APKs

Build the ARMv7 Rust library as described in the [preview build guide](README.md), then run these commands from `screenroom/`. Copy each APK after its build because the next build of that module writes to the same output path.

```sh
mkdir -p build/rehearsal
./gradlew -PscreenroomLegacyVersionCode=1 :app:assembleDebug
cp app/build/outputs/apk/debug/app-debug.apk build/rehearsal/legacy-v1.apk
./gradlew -PscreenroomUpgradeVersionCode=2 :preview:assembleDebug
cp preview/build/outputs/apk/debug/preview-debug.apk build/rehearsal/rust-v2.apk
./gradlew -PscreenroomLegacyVersionCode=3 :app:assembleDebug
cp app/build/outputs/apk/debug/app-debug.apk build/rehearsal/recovery-v3.apk
```

All three locally built APKs reported package `local.screenroom`, API 29 minimum, versions 1, 2, and 3, and an identical debug signing certificate. These rehearsal builds omit the build-time TMDB credential. The default preview build remains a side-by-side installation with its own app storage.

The Rust update retains `local.screenroom.HomeActivity` as Home and `local.screenroom.HomeOverride` as the accessibility service. Its `local.screenroom.MainActivity` alias preserves the legacy launch component. The Rust host reads and writes the legacy launcher preference keys in place, including favorites, display settings, hidden rows, and row order. The preview host has no Jellyfin credential store or direct pairing flow. Jellyfin credentials remain owned by the Kotlin app and its Android Keystore alias `screenroom-sources`. Preserve the Kotlin app as the credential recovery path and verify its existing data remains readable after any same-package upgrade rehearsal. Rust media caches use separate stores and keys.

On a test installation with the same signing key, configure the legacy APK first. Include changed favorites and order, all display switches, and a hidden and reordered shelf. Use an in-place install of version 2 and verify both launch components, Home routing, and settings. Verify the Kotlin recovery build can still decrypt its existing Jellyfin credentials and connect through its own pairing flow. Switch to an installed fallback launcher to verify recovery of Home access, then install version 3 in place and verify that the legacy UI reads its original settings and still decrypts Jellyfin credentials. Retain the package data throughout the run. The APK metadata and signer checks have passed locally. The on-device upgrade and rollback remain open.
