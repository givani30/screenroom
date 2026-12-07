# Screenroom TV setup

Build and install the Rust launcher using the [project build guide](preview/README.md). The default development package is `local.screenroom.v2`. The Rust build can also update the main `local.screenroom` package, as deployed on the tested Xiaomi TV. Its Home activity is `local.screenroom.HomeActivity`.

## Permissions and media

Open Settings → Sources to allow TV listings or refresh media. TV listings provide recommendations and Watch Next entries published by installed Android TV apps. Jellyfin account setup remains in the Jellyfin app. Eligible Jellyfin resume items can appear through Watch Next. Direct server pairing and playback are not provided by the Rust launcher. TMDB shelves use the build-time `TMDB_ACCESS_TOKEN` from the repository-root `.env` file.

The optional Home button fallback needs Display over other apps and the Screenroom Home button accessibility service. The fallback can open Screenroom when Google TV Home comes to the foreground. It does not retrieve window contents or intercept remote keys. Internet access loads artwork and TMDB discovery.

## Home setup and recovery

Record the current Home component before changing it:

```sh
adb shell cmd package resolve-activity --brief -a android.intent.action.MAIN -c android.intent.category.HOME
```

To set the side-by-side preview as Home:

```sh
adb shell cmd package set-home-activity --user 0 local.screenroom.v2/local.screenroom.HomeActivity
```

Restore the component you recorded with the same command. On the tested Xiaomi firmware it was `com.google.android.apps.tv.launcherx/.home.HomeActivity`.

The Xiaomi MiTV-AFMU0 on Android 14 continued opening Google TV Home after a preferred Home change. On this model, the optional fallback also needs overlay access and the accessibility service enabled. Turn off competing Home overrides. Verify Home behavior again after reboot. HDMI-CEC One Touch Play is handled by Android before Screenroom opens. Keep `com.google.android.tv.remote.service` enabled if you use the remote microphone for voice typing.

## Artwork credentials

The build reads `TMDB_ACCESS_TOKEN` from the repository-root `.env` file for every variant. The value is embedded in the APK. Rebuild and reinstall after changing it.
