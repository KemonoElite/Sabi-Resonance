// Ad blocking for the web player. background.js injects this into the
// page itself (the "MAIN" world) after every page load while "Block ads" is on
// in Sabi's settings (sabi-resonance/src/scripts.rs decides which scripts run).
//
// Who blocks what:
//   * uBlock Origin (built into the app) blocks ad and tracker requests and
//     hides the banners that the public filter lists know. That isn't here.
//   * shields.js (the bridge's background page) answers the ad's audio file
//     with a one-second silent clip, so most ads are over before they start.
//     That isn't here either; this script only tells it when an ad is on.
//   * This script is the safety net for the ads that get past both: it
//     silences the player while an ad plays, jumps a plain ad file to its
//     end, and gives the sound back as soon as the music is back. It also
//     hides ad containers by name.
//
// The player changes its page without notice. Everything that depends on how the
// page looks is in the lists right below; when ads start getting through,
// that is the place to look.

(() => {
  "use strict";
  if (window.__sabiAdblock) return;
  window.__sabiAdblock = true;

  // ---- What to look for ----------------------------------------------------

  // Ad containers to hide (CSS selectors). "ad-" at the start does not match
  // "add-to-playlist" and the like.
  const HIDE = [
    '[data-testid^="ad-"]',
    '[data-testid$="-ad"]',
    '[data-testid*="-ad-"]',
    'iframe[src*="doubleclick.net"]',
    'iframe[src*="googlesyndication.com"]',
  ];

  // While an ad plays, the player reports a "track" titled like this to the
  // system media controls (navigator.mediaSession) and puts it in the tab
  // title. Whole-title matches only, lower case, so a song that merely has
  // one of these words in its name is left alone.
  const AD_TITLES = new Set([
    "advertisement", "werbung", "publicité", "publicidad", "pubblicità", "publicidade",
    "anúncio", "reclame", "reklam", "reklama", "реклама", "広告", "广告", "廣告", "광고", "إعلان",
  ]);

  // Elements the now-playing bar shows only for an ad.
  const AD_MARKERS = '[data-testid^="context-item-info-ad"]';

  // How often to look, and the longest we stay silent without a break in the
  // ad signal. The cap is a safety net: if the signal ever sticks after the
  // ad is over, the music comes back instead of staying muted.
  const POLL_MS = 250;
  const MAX_MUTE_MS = 3 * 60 * 1000;

  // ---- Hiding ad containers -------------------------------------------------

  let style = null;
  const ensureStyle = () => {
    if (style && style.isConnected) return;
    style = document.createElement("style");
    style.id = "__sabi_adblock";
    style.textContent = HIDE.join(",\n") + " { display: none !important; }";
    (document.head || document.documentElement).appendChild(style);
  };

  // ---- Telling that an ad is playing ----------------------------------------

  const isAdTitle = (text) => AD_TITLES.has(String(text || "").trim().toLowerCase());

  const adPlaying = () => {
    try {
      const meta = navigator.mediaSession && navigator.mediaSession.metadata;
      if (meta && isAdTitle(meta.title)) return true;
    } catch (_) {}
    // Titles look like "Advertisement • <service name>": take the part before
    // the separator.
    if (isAdTitle(document.title.split(/\s[•·|–—-]\s/)[0])) return true;
    return !!document.querySelector(AD_MARKERS);
  };

  // ---- Silencing the player --------------------------------------------------

  // Each media element's own muted state, from before we touched it, so the
  // user's choice is what comes back.
  const before = new WeakMap();
  let muting = false;
  let since = 0;
  let gaveUp = false;

  const silence = (el) => {
    if (!before.has(el)) before.set(el, el.muted);
    if (!el.muted) el.muted = true;
  };

  const silenceAll = () => {
    for (const el of document.querySelectorAll("audio, video")) silence(el);
  };

  const restoreAll = () => {
    for (const el of document.querySelectorAll("audio, video")) {
      if (!before.has(el)) continue;
      el.muted = before.get(el);
      before.delete(el);
    }
  };

  // Jumps a playing ad to its end so it's over at once. Only for media with a
  // plain web address: the music is fed to the player through MediaSource and
  // has a blob: address, so it is never touched, and neither is anything that
  // is paused.
  const skip = (el) => {
    try {
      if (el.paused || el.ended) return;
      if (!/^https?:/i.test(el.currentSrc || el.src || "")) return;
      if (!(el.duration > 0) || !isFinite(el.duration)) return;
      el.currentTime = el.duration;
    } catch (_) {}
  };

  const skipAll = () => {
    for (const el of document.querySelectorAll("audio, video")) skip(el);
  };

  // Tells shields.js (via content.js) that an ad started or ended, so it can
  // silence the ad's files too. A string, because that's what crosses over to
  // the extension's side of the page safely.
  const announce = (on) => {
    try {
      document.dispatchEvent(new CustomEvent("__sabi_ad", { detail: on ? "1" : "0" }));
    } catch (_) {}
  };

  // Media events don't bubble, so listen while they're still travelling down.
  // The player may unmute or start a new element in the middle of an ad.
  const onMedia = (e) => {
    if (muting && e.target instanceof HTMLMediaElement) silence(e.target);
  };
  document.addEventListener("volumechange", onMedia, true);
  document.addEventListener("play", onMedia, true);
  document.addEventListener("loadeddata", onMedia, true);

  const tick = () => {
    ensureStyle();
    if (!adPlaying()) {
      gaveUp = false;
      if (muting) {
        muting = false;
        restoreAll();
        announce(false);
      }
      return;
    }
    if (gaveUp) return;
    const now = Date.now();
    if (!muting) {
      muting = true;
      since = now;
      announce(true);
    } else if (now - since > MAX_MUTE_MS) {
      gaveUp = true;
      muting = false;
      restoreAll();
      announce(false);
      return;
    }
    silenceAll();
    skipAll();
  };

  ensureStyle();
  tick();
  setInterval(tick, POLL_MS);
})();
