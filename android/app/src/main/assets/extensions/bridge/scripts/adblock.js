// Ad blocking for the web player. background.js injects this into the
// page itself (the "MAIN" world) after every page load while "Block ads" is on
// in Sabi's settings (core/src/scripts.rs decides which scripts run).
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
//     hides ad containers by name, and the Premium upsell cards on the home
//     page ("Listen without limits. Try 3 months of Premium...").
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

  // Premium upsell cards ("Listen without limits. Try 3 months of Premium
  // for $0", with "Try 3 months for $0" and "View all plans"). Their class
  // names are scrambled and change, so a card is found by what it does: a
  // link or button that leads to buying Premium...
  const UPSELL_LINKS = [
    'a[href*="/premium"]',
    'a[href*="/purchase/"]',
    'a[href*="/checkout"]',
    '[data-testid*="upsell" i]',
    '[data-testid*="premium" i]',
  ].join(", ");
  // ...or a link or button that says "Premium" (the brand name isn't translated)...
  const UPSELL_WORD = /\bpremium\b/i;
  // ...inside a block that holds no music and none of the app's own controls.
  // Whatever holds one of these is never hidden.
  const MUSIC =
    'a[href*="/playlist/"], a[href*="/album/"], a[href*="/artist/"], a[href*="/track/"], ' +
    'a[href*="/show/"], a[href*="/episode/"], a[href*="/collection/"], a[href*="/genre/"], ' +
    'a[href*="/section/"], a[href*="/user/"], audio, video';
  const KEEP =
    'nav, footer, main, input, [role="navigation"], [role="search"], [role="banner"], ' +
    '[data-testid*="now-playing" i], [data-testid*="player-controls" i], #__sabi_gear, #__sabi_settings';
  // A card is at least this tall (CSS pixels), so a small "Premium" button in
  // a menu or the top bar is left alone.
  const UPSELL_MIN_HEIGHT = 100;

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
    style.textContent = [...HIDE, "[data-sabi-upsell]"].join(",\n") + " { display: none !important; }";
    (document.head || document.documentElement).appendChild(style);
  };

  // ---- Hiding Premium upsell cards ------------------------------------------

  const CONTROLS = 'a, button, [role="button"], [role="link"]';

  const isUpsellControl = (el) => {
    try {
      if (el.matches(UPSELL_LINKS)) return true;
      if (!el.matches(CONTROLS)) return false;
      return UPSELL_WORD.test(el.textContent || "") || UPSELL_WORD.test(el.getAttribute("aria-label") || "");
    } catch (_) {
      return false;
    }
  };

  const heightOf = (el) => el.getBoundingClientRect().height;
  const isPage = (el) => !el || el === document.body || el === document.documentElement;
  const holdsSomethingToKeep = (el) => el.matches(KEEP) || !!el.querySelector(KEEP) || !!el.querySelector(MUSIC);

  // A close button: a button that isn't itself a way to buy Premium (and
  // isn't in a card already hidden).
  const hasCloseButton = (el) =>
    [...el.querySelectorAll('button, [role="button"]')].some(
      (b) => !isUpsellControl(b) && !b.closest("a") && !b.closest("[data-sabi-upsell]"),
    );

  /** The upsell card around [control], or null if it doesn't sit in one. */
  const upsellCardAround = (control) => {
    // The largest block around it that holds no music and no app controls.
    let top = null;
    for (let el = control.parentElement; !isPage(el) && !holdsSomethingToKeep(el); el = el.parentElement) top = el;
    if (!top) return null;
    // Ways to buy that show, and aren't in a card already hidden.
    const calls = [...top.querySelectorAll("*")].filter(
      (c) => isUpsellControl(c) && !c.closest("[data-sabi-upsell]") && heightOf(c) > 0,
    );

    // Inside that, the smallest card-sized block around this one that has
    // its own close button: the card itself, without the greeting or
    // another card that happens to share the block.
    const smallest = (fits) => {
      for (let el = control.parentElement; ; el = el.parentElement) {
        if (heightOf(el) >= UPSELL_MIN_HEIGHT && fits(el)) return el;
        if (el === top) return null;
      }
    };
    // Without a close button it takes two ways to buy (say "Try..." and
    // "View all plans") in the same block before it counts as a card.
    const twoWays = (el) => calls.filter((c) => el.contains(c)).length >= 2;
    let card = smallest(hasCloseButton) || smallest(twoWays);
    if (!card) return null;

    // Plus any wrappers around it that hold nothing else, so no gap is left.
    while (card !== top && card.parentElement && card.parentElement.childElementCount === 1) card = card.parentElement;
    return heightOf(card) <= window.innerHeight * 0.8 ? card : null;
  };

  /** Hides the card around each of [controls] that sits in one; true if one wasn't laid out yet. */
  const hideAround = (controls) => {
    let notYet = false;
    for (const control of controls) {
      if (control.closest("[data-sabi-upsell]")) continue;
      if (heightOf(control) === 0) {
        notYet = true;
        continue;
      }
      const card = upsellCardAround(control);
      if (card) card.setAttribute("data-sabi-upsell", "");
    }
    return notYet;
  };

  const hideUpsells = () => {
    const found = new Set(document.querySelectorAll(UPSELL_LINKS));
    for (const el of document.querySelectorAll(CONTROLS)) if (isUpsellControl(el)) found.add(el);
    hideAround(found);
  };

  // The ways to buy inside what was just added to the page.
  const upsellControlsIn = (node) => {
    const found = new Set();
    if (isUpsellControl(node)) found.add(node);
    for (const el of node.querySelectorAll(UPSELL_LINKS)) found.add(el);
    for (const el of node.querySelectorAll(CONTROLS)) if (isUpsellControl(el)) found.add(el);
    return found;
  };

  // The home page is rebuilt each time you go back to it, card included.
  // Mutation observers run before the page is next drawn, so a card is
  // hidden here before it can show even for a frame: only what was just
  // added is looked at, so this stays cheap however busy the page is.
  // A card that isn't laid out yet is looked at again just before the next
  // frame, and a full sweep a moment later catches anything missed.
  let upsellPending = false;
  const sweepSoon = () => {
    if (upsellPending) return;
    upsellPending = true;
    setTimeout(() => {
      upsellPending = false;
      try {
        hideUpsells();
      } catch (_) {}
    }, 100);
  };
  const scheduleUpsells = () => {
    try {
      hideUpsells();
    } catch (_) {}
  };
  new MutationObserver((mutations) => {
    try {
      const controls = new Set();
      for (const m of mutations) {
        for (const n of m.addedNodes) {
          if (n.nodeType === 1) for (const c of upsellControlsIn(n)) controls.add(c);
        }
      }
      if (controls.size && hideAround(controls)) {
        requestAnimationFrame(() => {
          try {
            hideAround(controls);
          } catch (_) {}
        });
      }
    } catch (_) {}
    sweepSoon();
  }).observe(document.documentElement, { childList: true, subtree: true });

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
  scheduleUpsells();
  tick();
  setInterval(tick, POLL_MS);
})();
