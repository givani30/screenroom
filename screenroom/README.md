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

Screenroom opens with focus on Favorites. The Stremio and general Continue Watching shelves are above Favorites. Trending Movies, SmartTube recommendations, and Trending TV appear below in that order by default.

Focus a card to preview its artwork and press Select to open it. **Ambient glow** colors the surface behind the shelves using the focused artwork and can be turned off in Settings.


## TMDB artwork and trending

A local `.env` at the repository root can contain `TMDB_ACCESS_TOKEN` with a TMDB API Read Access Token. The build also accepts the existing `TVDB_LOCAL_ACCESS_TOKEN` variable name for a TMDB token. Every variant reads the same local file. Keep the file ignored, and build shared APKs from a checkout without it if you want to keep your token private. APKs built with the file contain the credential.

When you focus a Continue Watching entry, Screenroom looks for an unambiguous TMDB match using the title and any available release year, media type, or provider ID. Matched artwork can upgrade the card and fill in a missing wide hero backdrop. Publisher artwork stays available while TMDB loads or if it fails. Successful matches are cached for up to 30 days and misses for six hours.

With a TMDB token, the home screen shows weekly Trending Movies and Trending TV shelves. Trending Movies includes films with a streaming, digital rental, or digital purchase offer listed by JustWatch in any market. Select a title to see its overview and TMDB rating where available. If Stremio is installed and TMDB supplies an IMDb ID, **Open in Stremio** opens the title there. You can hide or reorder both shelves in Settings → Home rows. TMDB attribution appears under Settings → Credits.
