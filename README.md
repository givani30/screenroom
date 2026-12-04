# Screenroom

Screenroom is a remote-first Android TV launcher with a pinned artwork preview, reorderable app favorites, and Continue Watching. It can show one SmartTube Recommended shelf and optionally connect to Jellyfin over HTTPS with Quick Connect.

![Screenroom home with the pinned artwork preview and favorite apps](docs/screenroom-home.jpg)

*Screenshot from an earlier build. Current app tiles use icons supplied by the installed apps.*

Tested on Xiaomi MiTV-AFMU0 running Android 14. The app requires Android TV with Android 10 or later. Available media rows and Home button behavior depend on the device and installed apps.

## Build and try it

Install JDK 17, Android SDK Platform 36, and Android Platform Tools. Connect your TV with ADB, then run:

```sh
cd screenroom
./gradlew :app:assembleDebug
adb install -r app/build/outputs/apk/debug/app-debug.apk
adb shell am start -n local.screenroom/.MainActivity
```

Open Screenroom manually to try it. Long-press Select on an app to pin or move it. See the [TV setup guide](screenroom/README.md) for Home setup, permission details, and how to restore your original launcher.

## License and credits

Screenroom source code is licensed under the [GNU General Public License, version 3 only](LICENSE) (GPL-3.0-only). Copyright © 2026 Givani Boekestijn. Third-party components retain their respective licenses and notices. Manrope and Instrument Serif use their bundled [SIL Open Font Licenses](screenroom/app/src/main/assets/licenses). The [Earth backdrop](https://images.unsplash.com/photo-1446776811953-b23d57bd21aa) is distributed under the [Unsplash License](https://unsplash.com/license). App icons and media artwork belong to their respective owners.
