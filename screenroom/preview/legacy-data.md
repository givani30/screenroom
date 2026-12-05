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
