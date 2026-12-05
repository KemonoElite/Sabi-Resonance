# Sabi Resonance

A lightweight Android app for a web music player, built on Mozilla's
**GeckoView** engine with **uBlock Origin** built in, and its logic written in
**Rust**.

Sabi Resonance carries its own browser engine instead of using Android's
built-in WebView, so it can run real browser extensions.

> **Unofficial app.** Sabi Resonance opens the player's website. It isn't the
> service's own app and isn't supported by the service. You need an account
> (a paid plan may be required for full-length, on-demand playback), the web
> player isn't designed for phones, and it may not work in every region or at
> all times. See [Status](#status) before relying on it.

## How it fits together

```
sabi-resonance/               Rust: everything that decides something
  src/app.rs                  App, Message, update() + the effects Android carries out
  src/config.rs               the user's settings (settings.json)
  src/view.rs                 the settings screen (rendered as HTML)
  src/back.rs                 the back button
  src/links.rs                which links stay in the app, link cleaning
  src/localize.rs             translations: fl!() over i18n/<lang>/sabi-resonance.ftl
  i18n/                       one folder per language
  data/settings.css           the settings screen's style
sabi-resonance-jni/           the two functions Kotlin calls (builds libsabi_core.so)
android/                      Kotlin shell around GeckoView
  app/src/main/java/…/        MainActivity, Effects, Prompts, Gecko, UblockActivity,
                              Playback, PlaybackService (background playback)
  app/src/main/assets/extensions/
    bridge/                   Sabi Resonance's own built-in extension
      content.js              page bridge, settings button and screen, back button
      background.js           runs scripts/*.js in the player's page
      shields.js              network ad blocking: ad hosts, ad audio -> silence
      silence/                the one-second silent clip shields.js swaps ads for
      scripts/                page scripts: theme colour, ad blocking, pinch-to-zoom lock
    ublock/                   uBlock Origin (downloaded by CI, not committed)
fdroid/                       F-Droid repo config and app listing
icons/                        app icon (SVG master)
```

The Rust side is laid out like [cosmic-applets](https://github.com/pop-os/cosmic-applets):
a Cargo workspace with shared `[workspace.dependencies]`, a pinned
`rust-toolchain.toml`, a `justfile` for every task, Fluent translations with a
compile-checked `fl!()` macro, `tracing` for logs (logcat on Android), clippy's
pedantic lints, and a Nix flake. The core is one `App` with a `Message` for
everything that can happen and an `update()` that handles it, like an applet.

Every call goes the same way. The page or Android sends a command to the Rust
core (`Core.call("classify", {...})`), which becomes a `Message`. `update()`
returns a value plus a list of effects, such as *colour the bars*, *go back* or
*open this link in the browser*. The Kotlin side carries those out and decides
nothing itself.

Kotlin is only needed where Android requires it: GeckoView, the window and
system bars, file pickers, and the foreground service for background playback.

## How it behaves

- **First launch.** The first time the app opens after install it goes straight
  to the player's sign-in page (and on to the home page once you've signed in),
  and shows Android's "Let Sabi Resonance always run in the background?" prompt
  so battery optimisation can be switched off. Both happen once; later launches
  open the home page and don't ask again. A player link that opens the app
  still takes you to that link. The prompt needs the
  `REQUEST_IGNORE_BATTERY_OPTIMIZATIONS` permission, which Google Play restricts
  (F-Droid and sideloading are fine).
- **Background playback.** When the player starts playing, a foreground service
  (`PlaybackService`, type `mediaPlayback`) starts and shows a media
  notification: track and artist, previous, play/pause, next and stop. The same
  media session puts controls on the lock screen and takes headset and
  Bluetooth buttons. While audio plays the service holds a CPU and a Wi-Fi lock
  so the stream doesn't stall with the screen off; both are released when it
  pauses. The service stops from the notification's Stop button, 15 seconds
  after the player's media session has ended, or when the app is closed.
  Pressing Back to leave while audio plays sends the app to the background
  instead of closing it. On Android 13 and later the app asks to allow
  notifications the first time something plays; if you say no, playback still
  continues in the background, but the notification and lock-screen controls
  stay hidden. Needs the `FOREGROUND_SERVICE`,
  `FOREGROUND_SERVICE_MEDIA_PLAYBACK`, `POST_NOTIFICATIONS`, `WAKE_LOCK` and
  `ACCESS_WIFI_STATE` permissions.
- **Links.** Pages on the player's own domain load inside the app. The sign-in
  providers the player offers are allowed to stay in the app too, so that
  redirect-style sign-in can finish. Any other site opens in your browser.
- **DRM.** The player needs DRM (Widevine), so the app allows GeckoView's DRM
  permission request (`PERMISSION_MEDIA_KEY_SYSTEM_ACCESS`). Everything else a
  page asks for is refused.
- **User agent.** No override: GeckoView's own Firefox user agent is sent
  (`sabi-resonance/src/links.rs`).
- **Desktop layout** is **off** by default and never switches on by itself on
  tablets or in landscape. Community reports say the desktop site can reload in
  a loop in Android browsers. It's still a switch in Settings.
- **uBlock Origin** is built in, with its own switch and lists in its dashboard
  (Settings → uBlock Origin).

## Ad blocking

Three layers, because ads come in different kinds. Together they work the way
Brave's Shields do: ad servers are blocked on the network, banners are hidden,
and the audio ad's file is swapped for a one-second silent clip, so the player
treats the ad as played and moves on.

- **uBlock Origin** (built in) blocks ad and tracker requests and hides the
  banners that the public filter lists know. It uses the same kinds of lists
  Brave does (EasyList, EasyPrivacy, uBlock's own).
- **`shields.js`** (Sabi Resonance's own, in the bridge's background page;
  switch: *Block ads* in Settings, on by default) is the part uBlock Origin's
  lists have not been catching: Spotify's audio ads. Its lists at the top name
  Spotify's ad-only hosts, ad networks and the paths ad audio is served from.
  Requests to ad networks are cancelled. A *media* request for ad audio is
  answered with `silence/silence-1s.wav`, as Brave's and uBlock Origin's
  `redirect=noop-1s` rules do, because cancelling it would leave the player
  waiting for an ad that never loads. While the page says an ad is playing,
  every media request to Spotify's CDNs gets the silent clip. It works on its
  own: it doesn't need uBlock Origin to have loaded.
- **`scripts/adblock.js`** (also behind *Block ads*) is the safety net, in the
  page. It notices when the player reports an ad (the system media title, the tab
  title, or the ad elements in the now-playing bar), tells `shields.js`, mutes
  the player's `<audio>` and `<video>` elements, and jumps a playing ad that has
  a plain web address to its end. Music is never touched: it reaches the player
  through MediaSource (a `blob:` address). Your own mute setting is put back as
  it was. If the ad signal ever sticks for more than three minutes, the sound
  comes back anyway. It also hides ad containers by name.

Everything that depends on how the player serves ads or looks is in the lists at
the top of `shields.js` and `adblock.js`; when ads get through after a site
update, that is the place to adjust. In a debug build, `shields.js` logs every
request it catches ("sabi shields: …"), which shows what to add. The detection is
English-leaning (a few other languages are listed). Spotify changes how it
serves ads from time to time, and in late 2026 Brave and uBlock Origin were
both reported to have lost track of the web player's audio ads, so expect to
adjust the lists. Nothing here has been run against the real player yet.

**If a built-in uBlock Origin shows nothing blocked:** the app shows a
"uBlock Origin failed to load" toast when it can't install it. Android's asset
packager skips folders that start with `_` by default; `app/build.gradle.kts`
turns that off so uBlock Origin keeps its `_locales`, and CI checks the APK for
it.

## Settings

Use the gear button in the top right corner of the home page, or long-press the
app icon and pick **Settings**, which works on every page.

## Building

GitHub Actions (`.github/workflows/android.yml`) does everything on each push:

1. `ci.yml` checks formatting, runs clippy (pedantic) and tests the Rust core;
2. `android.yml` tests the core again, then builds `libsabi_core.so` for arm64
   (`just build-android`);
3. downloads the newest uBlock Origin Firefox build from its GitHub releases
   and unpacks it into `assets/extensions/ublock/` (`just ublock`);
4. builds the APK with Gradle, using the **newest GeckoView release**;
5. signs it. On a `vX.Y.Z` tag it also creates a release and updates the F-Droid repo.

The run summary shows the GeckoView and uBlock Origin versions and the APK size.

### Keeping it secure

GeckoView is a full browser engine, and Mozilla ships security fixes for it every
few weeks. Android's system WebView is updated by Google; this one isn't. **Tag a
new release regularly**, at least once a month, so users get the latest
GeckoView. Each build picks it up automatically.

### Releasing

The version lives in one place, `version` under `[workspace.package]` in
`Cargo.toml`. `just tag 1.2.3` sets it, commits, and creates the `v1.2.3` tag;
push the tag to release. CI refuses a tag that doesn't match `Cargo.toml`.

### Signing

Add these repository secrets. Releases refuse to build without them, because
Android and F-Droid only install updates signed with the same key.

| Secret | Value |
|---|---|
| `KEYSTORE_FILE` | `base64 -w0 release.jks` |
| `KEYSTORE_PASSWORD` / `KEY_PASSWORD` | keystore and key passwords |
| `KEY_ALIAS` | key alias |

### Locally

Needs [just](https://github.com/casey/just), the Android SDK and NDK
(`ANDROID_NDK_HOME`), `cargo-ndk`, JDK 17, `curl`, `jq` and `unzip`. Rust and
its Android target come from `rust-toolchain.toml`. Gradle comes from the
wrapper in `android/` (it downloads 9.6.1).

On NixOS, `nix develop` gives you all of that except the SDK that Gradle
builds the APK with (GeckoView needs Android platform 37.2, which Gradle
installs into a writable SDK such as Android Studio's; point `ANDROID_HOME` at
it). `nix flake check` runs the tests, clippy and rustfmt.

```sh
just test            # the core's tests
just check           # clippy, pedantic
just fmt             # rustfmt
just build-android   # libsabi_core.so into android/app/src/main/jniLibs
just ublock          # newest uBlock Origin into the app's assets
just debug=1 apk     # a debug APK (fetches uBlock Origin if it's missing)
just install         # build a debug APK and adb install it
just tag 1.2.3       # bump the version and tag a release
```

## F-Droid repo

Once the signing secrets are in place and the first tag is pushed, set
*Settings → Pages → Source* to the `gh-pages` branch. Then add
<https://kemonoelite.github.io/sabi-resonance/repo> in F-Droid, Droid-ify or Neo
Store. The fingerprint is on that page and in each release run's summary.

## Status

The Rust core's unit tests pass (`just test`) and clippy's pedantic lints are clean (`just check`). The Android app and the
extension have **not** been built or run on a device yet, and nothing has been
tried against the live player. That includes `adblock.js` and `shields.js`:
their logic was exercised against simulated pages and requests, but their lists
of page markers, hosts and ad-audio paths are unconfirmed until they have run on
the real player. The first CI run and the first install
will be the real test.

When something on the page side fails, Sabi Resonance shows a toast starting
with "Sabi Resonance:". A screenshot of that toast is the quickest way to get it
fixed.

**Not done yet**

- Album art and a seek bar in the media notification: the player's artwork and
  playback position aren't read yet.
- Notifications, and the per-site uBlock Origin popup (its full dashboard is
  under Settings).
- Back button: it goes back in the page history, or exits. Nothing closes the
  player's own dialogs or menus first.
- Sign-in flows that open a pop-up window (`window.open`) aren't handled.
  Email or username with password is the safest way to sign in.
- If nothing plays, DRM is the first thing to check (the debug build has
  `about:config`, where `media.eme.enabled` should be true).

## License

GPL-3.0. Bundles uBlock Origin (GPL-3.0) and GeckoView (MPL-2.0). Sabi
Resonance isn't affiliated with or endorsed by the service it connects to.
