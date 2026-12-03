# Sabi Resonance

A lightweight Android app for Spotify's web player (`open.spotify.com`), built
on Mozilla's **GeckoView** engine with **uBlock Origin** built in, and its logic
written in **Rust**.

It started as a Facebook client and now opens Spotify instead. It's a separate
project from [Sabi](https://github.com/KemonoElite/Sabi), which uses Android's
built-in WebView through Tauri. Sabi Resonance carries its own browser engine, so
it can run real browser extensions.

> **Not the Spotify app, and not supported by Spotify.** Spotify says its web
> player isn't meant for phones. It needs a Spotify account (Premium for
> full-length, on-demand playback), and it may not work in every region or at
> all times. See [Status](#status) before relying on it.

## How it fits together

```
core/                         Rust: everything that decides something
  src/app.rs                  commands + the "effects" Android carries out
  src/settings.rs, ui.rs      settings and the settings screen (rendered as HTML)
  src/urls.rs                 which links stay in the app, link cleaning
  src/jni_api.rs              the two functions Kotlin calls
android/                      Kotlin shell around GeckoView
  app/src/main/java/…/        MainActivity, Effects, Prompts, Gecko, UblockActivity
  app/src/main/assets/extensions/
    bridge/                   Sabi Resonance's own built-in extension
      content.js              page bridge, settings button and screen, back button
      background.js           runs scripts/*.js in Spotify's page
      scripts/                page scripts: theme colour, ad blocking, pinch-to-zoom lock
    ublock/                   uBlock Origin (downloaded by CI, not committed)
fdroid/                       F-Droid repo config and app listing
icons/                        app icon (SVG master)
```

Every call goes the same way. The page or Android sends a command to the Rust
core (`Core.call("classify", {...})`). The core returns a value plus a list of
effects, such as *colour the bars*, *go back* or *open this link in the
browser*. The Kotlin side carries those out and decides nothing itself.

Kotlin is only needed where Android requires it: GeckoView, the window and
system bars, and file pickers.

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

Same setup as Sabi's. Once the signing secrets are in place and the first tag
is pushed, set *Settings → Pages → Source* to the `gh-pages` branch. Then add
<https://kemonoelite.github.io/sabi-resonance/repo> in F-Droid, Droid-ify or Neo
Store. The fingerprint is on that page and in each release run's summary.

## Status

This is the first Spotify version, converted from the Facebook one. The Rust
core's unit tests pass (`cargo test`). The Android app and the extension have
**not** been built or run on a device since the conversion, and nothing has
been tried against the live Spotify site. That includes `adblock.js`: its
logic was exercised against a simulated page, but its list of Spotify page
markers is unconfirmed until it has run on the real player. The first CI run and the first
install will be the real test. When something on the page side fails, Sabi
Resonance shows a toast starting with "Sabi Resonance:". A screenshot of that toast
is the quickest way to get it fixed.

**What changed from the Facebook version**

- Home page, link rules and the bridge extension now target `spotify.com`.
  Sign-in through Google, Apple or Facebook is allowed to stay in the app so
  that redirect-style sign-in can finish; any other site opens in your browser.
- The player needs DRM (Widevine), so the app now allows GeckoView's DRM
  permission request (`PERMISSION_MEDIA_KEY_SYSTEM_ACCESS`). Everything else a
  page asks for is still refused.
- No user-agent override: GeckoView's own Firefox user agent is sent
  (`core/src/urls.rs`). The Facebook version pretended to be Chrome.
- Desktop layout is **off** by default and no longer switches on by itself on
  tablets or in landscape. Community reports say Spotify's desktop site can
  reload in a loop in Android browsers. It's still a switch in Settings.
- Removed: everything specific to Facebook's pages (feed filters, reels seek
  bar, its ad-post blocking script) and the media download and clipboard code.
  uBlock Origin is still built in, and Spotify has its own ad blocking now
  (see "Ad blocking" below).

**Ad blocking**

Two layers, because Spotify's ads come in two kinds:

- **uBlock Origin** (built in) blocks ad and tracker requests and hides the
  banners that the public filter lists know. It has its own switch and lists in
  its dashboard (Settings → uBlock Origin).
- **`scripts/adblock.js`** (Sabi Resonance's own, switch: *Block ads* in
  Settings, on by default) handles audio ads. They arrive in the same stream as
  the music, so there is nothing to block on the network. The script notices
  when the player reports an ad (the system media title, the tab title, or the
  ad elements in the now-playing bar) and mutes the player's `<audio>` and
  `<video>` elements until the music is back. Your own mute setting is put back
  as it was. If the ad signal ever sticks for more than three minutes, the
  sound comes back anyway. It also hides ad containers by name.

It doesn't skip or shorten an ad, it only silences it. Everything that depends
on how Spotify's page looks is in the lists at the top of `adblock.js`; when
ads get through after a Spotify update, that is the place to adjust. The
detection is English-leaning (a few other languages are listed) and has only
been run against a simulated page, not the real site.

**Settings:** the gear button in the top right corner of Spotify's home page,
or long-press the app icon and pick **Settings**, which works on every page.

**Not done yet**

- Playing in the background and lock-screen controls. GeckoView needs a
  foreground service and media notification for this; Sabi Resonance doesn't have
  one, so Android may pause or stop the audio when the app is not in front.
- Notifications, and the per-site uBlock Origin popup (its full dashboard is
  under Settings).
- Back button: it goes back in the page history, or exits. Nothing closes
  Spotify's own dialogs or menus first.
- Sign-in flows that open a pop-up window (`window.open`) aren't handled.
  Email or username with password is the safest way to sign in.
- If nothing plays, DRM is the first thing to check (the debug build has
  `about:config`, where `media.eme.enabled` should be true).

## License

GPL-3.0, like Sabi and Nobook, which it started from. Bundles uBlock Origin
(GPL-3.0) and GeckoView (MPL-2.0). Spotify is a trademark of Spotify AB; Sabi
Resonance isn't affiliated with or endorsed by Spotify.
