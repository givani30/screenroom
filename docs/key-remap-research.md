# Key remapping on Android TV: the Mi TV+ button and a general remap mechanism

**td task:** td-2a3c22 · **Branch:** `remap-research` · **Type:** investigation, no implementation.

Investigate intercepting the Mi TV+ physical button on Mi Box remotes and remapping it to open
Screenroom search, designed as a general key-remapping mechanism so other keys can also be
remapped. Findings, options, a recommendation and open questions below.

**Every claim marked ⚠ UNVERIFIED is taken from public sources or vendor-project reports for other
Xiaomi devices, not from our own device. Nothing here has been confirmed on the MiTV-AFMU0 test
unit yet.**

## 1. How the Mi TV+ button surfaces on Android TV

### 1.1 The input path

A physical remote button never reaches an app as a raw scancode. The path is:

```
HID (EV_KEY, MSC_SCAN) → Linux kernel driver → EventHub → device key layout (.kl)
  → KeyEvent {keyCode, scanCode} → InputDispatcher (global keys, PhoneWindowManager)
  → focused app / accessibility key filter
```

`getevent -lt` shows the kernel's `EV_MSC MSC_SCAN` code; the Android key code is whatever the
vendor `.kl` maps that scancode to. The two can differ per build, and the framework can report a
scan code that differs from the kernel one (cleanyourtv measured Prime Video as kernel 398 but
framework scan 400 on one Xiaomi build). Presses injected with `adb shell input keyevent` bypass
the accessibility key filter entirely, so mapping work must be tested with the physical remote.

### 1.2 What the Mi TV+ button sends

The Mi Box / Mi TV Stick / Mi TV remote is a Bluetooth HID called `Xiaomi RC`, vendor/product
`0x2717/0x32b9`, mapped by `/vendor/usr/keylayout/Vendor_2717_Product_32b9.kl`. Mappings vary by
device and firmware build, and the same remote has been observed with different scancodes on
different builds of the same box (cleanyourtv: build 737 sends keycode 190 for YouTube, build 683
sends scancodes). Public reports for the Xiaomi Mi/PatchWall button:

- ⚠ UNVERIFIED (free-my-tv PR #208, Xiaomi MiTV-MSSP3, Android TV 9): the Mi button sends
  `KEYCODE_BUTTON_4` (scancode 399), handled as a global key by Xiaomi's
  `com.xiaomi.android.tvsetup.partnercustomizer` `GlobalKeyReceiver`, which opens PatchWall.
- ⚠ UNVERIFIED (Android TV 12 Mi Box S): Netflix arrives as `KEYCODE_BUTTON_6` (scancodes 393,
  240, 416 on different units), Prime Video as `BUTTON_7` (194), YouTube as scancodes 425/426.
  These are generic "button" codes: HID consumer-page codes mapped through the `.kl`, and their
  concrete meaning is whatever the vendor layout says.

The only trustworthy way to learn what our unit sends: enable the dev options, run
`adb shell getevent -lt` and press the button, then cross-check with
`adb shell logcat -v time -s WindowManager:D` (`interceptKeyTq keyCode=…`). On-device
`dumpsys input` lists the key layout file in use, and `dumpsys window policy` lists registered
global keys. **Do this first during implementation — it decides everything else.**

### 1.3 Who handles the button by default

On Xiaomi TV/streamer firmware the shortcut buttons are handled twice over:

1. `com.xiaomi.android.tvsetup.partnercustomizer` registers `GlobalKeyReceiver` entries (visible in
   `dumpsys window policy`) and starts the partner app (`com.netflix.action.NETFLIX_KEY_START`,
   PatchWall for the Mi button). ⚠ UNVERIFIED whether the Mi Box S build behaves exactly like the
   TV builds.
2. ⚠ UNVERIFIED (cleanyourtv on MiTV-AFKR0, Android TV 11): with the stock launcher disabled,
   presses still reach Xiaomi's GlobalKey log and fail (`startAppByLauncherX()` could not handle
   the target), i.e. the handler sits outside the launcher. Disabling `partnercustomizer` is part
   of the cleanyourtv recipe for scancode-based remapping.

A key that the partner pipeline owns can still be observed earlier in the pipeline (see §2);
that is exactly what accessibility key filtering exists for.

## 2. Can a foreground AccessibilityService observe it?

Yes — Screenroom already runs one. `HomeOverride.kt` is an `AccessibilityService` declared with
`canRequestFilterKeyEvents="true"` (screenroom/app/src/main/res/xml/home_override.xml) and it
already intercepts `KEYCODE_ALL_APPS` in `onKeyEvent` and consumes it (returns `true`). Key
filtering facts that matter:

- `FLAG_REQUEST_FILTER_KEY_EVENTS` delivers **all** keys (before the system and before apps). Only
  **one** service can filter at a time; if another one is bound, ours silently stops receiving
  keys (framework docs). The home_override.xml already requests the capability, so `onKeyEvent`
  will fire for whatever key code the Mi button maps to — including `BUTTON_*`/`F*`/vendor codes —
  with `event.getScanCode()` available to disambiguate vendor codes that collide.
- Home-override behaviour in `HomeOverride.onAccessibilityEvent` is event-based
  (`TYPE_WINDOW_STATE_CHANGED`) and independent of key filtering; both can coexist in one service.
- Known trade measured by cleanyourtv on two Xiaomi-class devices: with a key-filtering service
  bound, a held volume key steps one step per press (no key-repeat ramp); with no service bound the
  ramp returns. A non-filtering service (capabilities 0) plus a `READ_LOGS` log-reader was their
  workaround; for our purpose the ramp is an acceptable, documented cost, and we can restrict
  filtering to the keys we map (see §5).

Caveat for the fallback design: if the service's `packageNames` array is set (HomeOverride does
this dynamically), key filtering is unaffected — the key filter is not scoped by package — but keep
it empty in the meta-data so `onAccessibilityEvent` keeps seeing all packages.

### Other intercept mechanisms, and why they lose

| Mechanism | Without root? | Verdict |
|---|---|---|
| AccessibilityService `onKeyEvent` | Yes | Sees keys first, can consume. Already in-app. |
| Key/`.kl` file override in `/system` or `/vendor` | No | Root only. Out of scope. |
| `GlobalKeyReceiver` registration by third parties | No | System apps only; Xiaomi's partnercustomizer owns it here. |
| `dumpsys window policy`-visible global-key broadcast | Yes (observe) | Broadcasts are addressed to the partner app; not interceptable. |
| Automation app reading `logcat` (Automate/Tasker) | Yes (ADB grant READ_LOGS) | Proven (cleanyourtv) but fragile across builds, adds an app, cannot consume the key. |
| `input keyevent` injection | Yes | Bypasses the key filter; testing only. |

## 3. What Android TV 14 allows without root

- Accessibility key filtering: public API since API 18, `canRequestFilterKeyEvents` since 21. Works
  on the AFMU0 Android 14 unit today (Screenroom already filters ALL_APPS there). The Xiaomi
  AccessibilityService toggle must be re-enabled manually after app updates (documented caveat in
  screenroom/README.md from Sprint 6).
- Enabling the service requires the user (or ADB) to turn it on in system settings; a sideloaded
  launcher cannot silently enable it. This is fine for Screenroom: setup is part of onboarding and
  the README recovery instructions.
- Package-level work that other solutions need (disabling `partnercustomizer`) is not required if
  we filter keys in accessibility; it stays possible over ADB as a fallback for units where a
  partner handler races us (see §4.3).
- No new Android 14 permission model change affects key filtering. ⚠ UNVERIFIED: behaviour of
  background-activity-launch from `onKeyEvent` on Android TV 14 — Screenroom launches activities
  from the service today (ALL_APPS path) and it works on the AFMU0 unit, but the search-in-frontend
  path is the same mechanism, so risk is low.

## 4. OEM quirks on Mi Box

- **Firmware-dependent scancodes.** The same remote sends different codes on different builds;
  never hardcode a single scancode. Key on (keyCode, scanCode) pairs and treat both as
  configuration, not constants.
- **Partner app race.** If our service is not bound (disabled after an update, or a competing
  filter service enabled), Xiaomi's `GlobalKeyReceiver` opens the partner app. This is the expected
  degradation, not a bug: the button returns to factory behaviour.
- **Google Assistant/Mic goes through `com.google.android.tv.remote.service`** — leave that package
  enabled (README already warns about this for voice typing).
- **Volume ramp regression** with any filtering service bound (§2). Document in Settings UI if we
  ship this.
- ⚠ UNVERIFIED: whether Mi Box (as opposed to Mi TV) firmware delivers the Mi button through the
  accessibility filter at all. The free-my-tv PR reports the mechanism working on Xiaomi streamers
  ("Mi Box, Mi TV Stick — XIAOMI is true there too") but was not tested on a box. The first
  on-device check resolves this.

## 5. Designing the general remap mechanism

### 5.1 Data model

A persisted table (screenroom-core preference store; survives reboots like the rest of the
preferences already synced by `RustHost`):

```
RemapRule {
  match_keycode: i32?       // Android keyCode (KeyEvent.KEYCODE_*)
  match_scancode: i32?      // optional scanCode disambiguator
  action: Action            // enum: OpenSearch, OpenAppDrawer, OpenApp(component), Disabled
}
```

Match rule: a rule matches when keyCode equals and, when set, scancode equals. Unlisted keys keep
system behaviour. A per-rule `Disabled` action lets a user tame a button the system mishandles
(e.g. ALL_APPS going to `com.android.tv.settings`).

### 5.2 Evaluation

`HomeOverride.onKeyEvent` becomes: look up the table with `(event.keyCode, event.scanCode)`; on a
hit, dispatch the action (search → the same `nativeSearchRequested()` path
HomeActivity already uses for `KEYCODE_SEARCH`, see screenroom/app/.../HomeActivity.kt:60) and
return `true`; otherwise fall through to `super.onKeyEvent(event)`. Rebind `serviceInfo.packageNames`
as today if rules reference specific apps (not needed for built-in actions).

### 5.3 Settings surface

A "Remote buttons" tab in Settings, listing captured rules plus a "press to capture" flow that
displays the (keyCode, scanCode) of the next key seen by the service (the Button-Mapper pattern).
Editing while the service is disabled shows the documented enable path.

### 5.4 Reboot survival and conflicts

- Rules persist in the preference store; the service is re-bound by Android after reboot (proven by
  HomeOverride behaviour today on the AFMU0 unit).
- Conflict policy: if another key-filtering service is enabled, our service receives no keys. Detect
  and surface it in Settings (read `enabled_accessibility_services` and compare capabilities), so
  the failure is visible instead of silent.
- Conflict with the system launcher: `KEYCODE_ALL_APPS` already has a system handler (goes to
  `MATCH_SYSTEM_ONLY` Home, i.e. tv.settings FallbackHome when the stock launcher is disabled —
  cleanyourtv troubleshooting). Our interception happens *before* that, so a remapped ALL_APPS works
  even with the stock launcher enabled. ⚠ UNVERIFIED on Android 14 AFMU0; consistent with the
  observed `interceptKeyTq` ordering.

### 5.5 Options

| Option | Mechanism | Pros | Cons |
|---|---|---|---|
| A. Extend `HomeOverride` into a key-remap service | `onKeyEvent` + rule table in core | No new component; already running on the test unit; ~2 new files | Volume-ramp regression applies to every bound key; tied to the Home-fallback toggle |
| B. Separate `KeyRemap` AccessibilityService | New service, `canRequestFilterKeyEvents` | Independent lifecycle from Home fallback; can disable remapping without touching Home override | Second key-filtering candidate: **cannot coexist** with HomeOverride filtering — only one filter wins. Would force HomeOverride to drop key filtering. |
| C. Log-reader helper | Non-filtering service + READ_LOGS | Volume ramp preserved (cleanyourtv) | READ_LOGS needs ADB each boot or a workaround; cannot consume keys; Xiaomi partner handler still fires; fragile |

**Recommendation: Option A.** One key-filtering service exists per device regardless, so B buys
nothing and adds a conflict with the existing service. The volume-ramp regression is the only real
cost; restrict it by keeping the rule set small and documenting it. If the Mi Box firmware proves
to deliver the Mi button *outside* the accessibility filter (the §4 open question), C is the
fallback plan and B stays rejected.

## 6. Open questions (on-device verification needed)

1. **What does the Mi TV+ button actually send on our MiTV-AFMU0 Android 14 unit?** `getevent -lt`
   while pressing, cross-checked with `logcat -s WindowManager:D`. Nothing else in this doc is
   actionable before this is known.
2. Does the button reach `onKeyEvent` with the service bound on a *streamer* (Mi Box), not only on
   Xiaomi TVs (free-my-tv PR evidence is TV-side)?
3. Is `partnercustomizer` present and handling the Mi button on this firmware build
   (`dumpsys window policy` global keys), and does the partner handler race our filter when both
   are active?
4. Do activity launches from `onKeyEvent` on Android TV 14 hit any background-activity-launch
   restriction while Screenroom is not the foreground app?
5. Does `KEYCODE_SEARCH` reach `HomeActivity.onKeyDown` from inside other apps when launched via
   the service (search from anywhere, not just Screenroom)?
6. Acceptable UX for the volume-ramp trade: gate remapping behind an explicit opt-in toggle?

## 7. Verification plan for the implementation milestone (not this task)

- Capture the Mi button's (keyCode, scanCode) on the real remote; add it to a seed rule.
- Physical-remote acceptance: Mi button opens Search from Home and from inside a third-party app;
  D-pad/Back/Home unaffected; held volume ramp behaviour recorded before/after.
- Reboot test: service re-bound, rule still applied.
- Conflict test: enable another key-filtering service (e.g. Tasker), confirm Settings surfaces the
  conflict and remapping degrades to factory behaviour, not silence.
