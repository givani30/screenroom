# Screenroom TV setup

See the [project README](../README.md) for build and install instructions. The optimized local build is available with `./gradlew :app:assembleTvPreview`. It uses the debug signing key so it can update a debug installation built with the same key and retain preferences.

## Permissions

| Permission | What Screenroom uses it for |
| --- | --- |
| TV listings | Reads the recommendations and watch history entries that installed apps publish to Android TV. Favorites and the app drawer work without it. |
| Accessibility | The optional Home fallback listens for window changes from Google TV Home so it can open Screenroom. It does not retrieve window contents or intercept remote keys. |
| Display over other apps | Lets the optional Home fallback open Screenroom when Google TV Home comes to the foreground. |
| Internet | Loads artwork and connects to your Jellyfin server if configured. Jellyfin credentials are stored locally with Android Keystore encryption. |

## Set or restore Home

Record your existing Home component first.

```sh
adb shell cmd package resolve-activity --brief -a android.intent.action.MAIN -c android.intent.category.HOME
adb shell cmd package set-home-activity --user 0 local.screenroom/.HomeActivity
```

If your TV ignores the change, use the optional fallback where supported. To undo the change, run `set-home-activity` with the original component. On the tested Xiaomi firmware, that component was:

```sh
adb shell cmd package set-home-activity --user 0 com.google.android.apps.tv.launcherx/.home.HomeActivity
```

### Xiaomi MiTV-AFMU0

This Android 14 firmware continued opening Google TV Home after a preferred-Home change. For the fallback:

1. Under **Screenroom Settings → Home button**, open **Display over other apps** and grant access.
2. In Android Accessibility settings, enable **Screenroom Home button**. Turn off any competing Home override such as Projectivy's.
3. Press the physical Home button from another app. Android handles HDMI-CEC One Touch Play before Screenroom opens.

The physical remote and HDMI input switching were verified on this model. Verify Home again after reboot before relying on it. To undo the fallback, disable the Screenroom accessibility service, revoke display access, and restore your previous override if you used one. Keep `com.google.android.tv.remote.service` enabled if you use the physical remote microphone for voice typing.

## Media rows

SmartTube Recommended is the only discovery shelf. Continue Watching uses timestamped Android TV Watch Next entries and can include Jellyfin's resume list after Quick Connect. Stremio's preview channel appears as a separate Continue Watching row. Publisher support varies. Jellyfin Quick Connect against a live server and direct item playback still need hands-on verification.

Focus a card to preview its artwork and press Select to open it. **Ambient glow** colors the surface behind the shelves using the focused artwork and can be turned off in Settings.


## TMDB artwork

A local `.env` at the repository root can contain `TMDB_ACCESS_TOKEN` with a TMDB API Read Access Token. The build also accepts the existing `TVDB_LOCAL_ACCESS_TOKEN` variable name for a TMDB token. Every variant reads the same local file. Keep the file ignored, and build shared APKs from a checkout without it if you want to keep your token private. APKs built with the file contain the credential.

When a Continue Watching entry lacks wide provider artwork, Screenroom sends the title to TMDB to look for an unambiguous series or film backdrop. Screenroom keeps its current preview if TMDB has no match or is unavailable. TMDB attribution appears under Settings → Credits.
