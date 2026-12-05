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
core/                         Rust: everything that decides something
  src/app.rs                  commands + the "effects" Android carries out
  src/settings.rs, ui.rs      settings and the settings screen (rendered as HTML)
  src/urls.rs                 which links stay in the app, link cleaning
  src/jni_api.rs              the two functions Kotlin calls
android/                      Kotlin shell around GeckoView
  app/src/main/java/…/        MainActivity, Effects, Prompts, Gecko, UblockActivity,
                              Playback, PlaybackService (background playback),
                              SystemSession (lock screen / media buttons),
                              CarBrowserService (Android Auto)
  app/src/main/assets/extensions/
    bridge/                   Sabi Resonance's own built-in extension
      content.js              page bridge, Settings tab and screen, back button
      background.js           runs scripts/*.js in the player's page
      shields.js              network ad blocking: ad hosts, ad audio -> silence
      silence/                the one-second silent clip shields.js swaps ads for
      scripts/                page scripts: theme colour, stall guard, ad blocking,
                              pinch-to-zoom lock
    ublock/                   uBlock Origin (downloaded by CI, not committed)
fdroid/                       F-Droid repo config and app listing
icons/                        app icon (SVG master)
```

Every call goes the same way. The page or Android sends a command to the Rust
core (`Core.call("classify", {...})`). The core returns a value plus a list of
effects, such as *colour the bars*, *go back* or *open this link in the
browser*. The Kotlin side carries those out and decides nothing itself.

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
  notification: the track's cover, track and artist, previous, play/pause,
  next and stop. The same media session puts the cover and controls on the
  lock screen and takes headset and Bluetooth buttons. The cover is the one
  the player gives the browser for the track (fetched at 512 px); the last one
  stays up while the next loads, and a track without one clears it. While audio plays the service holds a CPU and a Wi-Fi lock
  so the stream doesn't stall with the screen off; both are released when it
  pauses, and taken again as soon as play is pressed from the notification,
  lock screen or a headset (for up to 20 seconds while the player gets going;
  if it hasn't started after 4 seconds, play is sent once more). The service stops from the notification's Stop button, 15 seconds
  after the player's media session has ended, or when the app is closed.
  Pressing Back to leave while audio plays sends the app to the background
  instead of closing it. On Android 13 and later the app asks to allow
  notifications the first time something plays; if you say no, playback still
  continues in the background, but the notification and lock-screen controls
  stay hidden. Needs the `FOREGROUND_SERVICE`,
  `FOREGROUND_SERVICE_MEDIA_PLAYBACK`, `POST_NOTIFICATIONS`, `WAKE_LOCK` and
  `ACCESS_WIFI_STATE` permissions.
- **Resuming after a long pause.** For as long as the player's media session
  lasts, paused included, the app tells GeckoView the player's page is high
  priority (`setPriorityHint`). Otherwise, once the player is paused with the
  app in the background or the screen off, Gecko gives up the page's process
  (no audio, no surface), Android treats it as cached, and Android 14 and later
  freeze it about ten seconds later: play then never reaches the page and
  the player seems locked up. The hint goes back to default when the session
  ends. Behind that, `scripts/stall_guard.js` (always on) watches for a player
  that says it's playing and has audio buffered but doesn't move for six
  seconds, and nudges it: first a seek to where it already is, then pause and
  play. It leaves a player that is waiting for data alone.
- **Android Auto.** Sabi Resonance shows up in Android Auto as a media app
  (`CarBrowserService`, `res/xml/automotive_app_desc.xml`). The car shows the
  track, artist and cover, with play/pause, previous and next, and the
  steering-wheel buttons work. Its list has one entry, the track that's
  playing or paused, and tapping it resumes. The player is the web page in
  the app on the phone, so the car can't start it from nothing or browse your
  library: start something on the phone first (the car says so when nothing
  is playing). Voice requests ("play … on Sabi Resonance") aren't supported.
  Only Android Auto, Android Automotive's media centre, the Google assistant
  and the system may connect. **Android Auto hides apps that weren't
  installed from Google Play**, so for an F-Droid or sideloaded install turn
  on Android Auto's developer settings (tap its version number about ten
  times in Android Auto's settings), then *Developer settings → Unknown
  sources*, and, if needed, add Sabi Resonance under *Customize launcher*.
- **Links.** Pages on the player's own domain load inside the app. The sign-in
  providers the player offers are allowed to stay in the app too, so that
  redirect-style sign-in can finish. Any other site opens in your browser.
- **DRM.** The player needs DRM (Widevine), so the app allows GeckoView's DRM
  permission request (`PERMISSION_MEDIA_KEY_SYSTEM_ACCESS`). Everything else a
  page asks for is refused.
- **User agent.** No override: GeckoView's own Firefox user agent is sent
  (`core/src/urls.rs`).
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
  comes back anyway. It also hides ad containers by name, and the Premium
  upsell cards on the home page ("Listen without limits. Try 3 months of
  Premium..."). Those have scrambled class names, so a card is found by what
  it does: a block, at least card-sized, around links to Spotify's Premium or
  purchase pages (or a button saying "Premium"), with a close button or a
  second way to buy, that holds no music and none of the app's own controls
  (search, navigation, now-playing bar). Each card is found from its own close
  button, so two cards are never merged into one block with the greeting.
  The player rebuilds the home page each time you go back to it; the script
  looks at what was just added before the page is drawn, so a rebuilt card
  never shows, not even for a frame. Music rows, the greeting, the top bar
  and the bottom navigation are never touched.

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

Tap **Settings** in the player's bottom bar. It takes the place of the
player's "Get App" tab (which only sends you to the app store), with a gear
icon and the label in the app's language. The bar is found from its "Get App"
tab (its link to the download page, its label, or failing both its place at
the right end of a row of equal tabs at the bottom of the screen) rather than
by the player's class names, so it should survive most redesigns; when there is no such bar (the desktop layout, or a
redesign it doesn't recognise) a gear button appears in the top right corner
of the home page instead. Long-pressing the app icon and picking **Settings**
works on every page.

## Building

GitHub Actions (`.github/workflows/android.yml`) does everything on each push:

1. tests the Rust core;
2. builds `libsabi_core.so` for arm64 with `cargo-ndk`;
3. downloads the newest uBlock Origin Firefox build from its GitHub releases
   and unpacks it into `assets/extensions/ublock/`;
4. builds the APK with Gradle, using the **newest GeckoView release**;
5. signs it. On a `vX.Y.Z` tag it also creates a release and updates the F-Droid repo.

The run summary shows the GeckoView and uBlock Origin versions and the APK size.

### Keeping it secure

GeckoView is a full browser engine, and Mozilla ships security fixes for it every
few weeks. Android's system WebView is updated by Google; this one isn't. **Tag a
new release regularly**, at least once a month, so users get the latest
GeckoView. Each build picks it up automatically.

### Signing

Add these repository secrets. Releases refuse to build without them, because
Android and F-Droid only install updates signed with the same key.

| Secret | Value |
|---|---|
| `KEYSTORE_FILE` | `base64 -w0 release.jks` |
| `KEYSTORE_PASSWORD` / `KEY_PASSWORD` | keystore and key passwords |
| `KEY_ALIAS` | key alias |

### Locally

Needs the Android SDK and NDK, Rust with `aarch64-linux-android`, `cargo-ndk`
and JDK 17. Gradle comes from the wrapper in `android/` (it downloads 9.6.1).

```sh
cargo ndk -t arm64-v8a --platform 26 -o android/app/src/main/jniLibs build --release -p sabi-core
gh release download -R gorhill/uBlock --pattern '*firefox*.xpi' -D /tmp/ublock
unzip -o /tmp/ublock/*.xpi -d android/app/src/main/assets/extensions/ublock
(cd android && ./gradlew assembleDebug)
```

## F-Droid repo

Once the signing secrets are in place and the first tag is pushed, set
*Settings → Pages → Source* to the `gh-pages` branch. Then add
<https://kemonoelite.github.io/sabi-resonance/repo> in F-Droid, Droid-ify or Neo
Store. The fingerprint is on that page and in each release run's summary.

## Status

The Rust core's unit tests pass (`cargo test`). The Android app and the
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
