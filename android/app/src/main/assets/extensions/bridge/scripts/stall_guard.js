// Stall guard for the web player. background.js injects this into the page
// itself (the "MAIN" world) after every page load; it always runs.
//
// The app keeps the page awake while the player is paused (see
// PlaybackDelegate in Playback.kt), which is what stops "pause for a while,
// press play, nothing happens". This script is the safety net behind that:
// it watches for a player that says it is playing, has audio buffered, and
// yet doesn't move. That is a wedged decoder or audio output, not the network:
// a player waiting for data has a low readyState and is left alone.
//
// When it finds one, it nudges it, mildest first:
//   1. seek to where it already is (the engine rebuilds its audio output);
//   2. pause, then play again.
// Then it stops trying until the player moves again. Each step is logged as
// "sabi stall guard:" in a debug build's log.

(() => {
  "use strict";
  if (window.__sabiStallGuard) return;
  window.__sabiStallGuard = true;

  const CHECK_MS = 1000;
  // How long a player may sit still, with data and not paused, before a nudge.
  const STUCK_MS = 6000;
  // Between "pause" and "play" in the second nudge.
  const REPLAY_DELAY_MS = 300;

  // ---- Finding the player's media elements ---------------------------------

  // The player may keep its media element out of the document, where
  // querySelectorAll can't see it, so also note every element that is asked
  // to play. Weak references: an element the page drops is forgotten.
  const seen = new Set();
  const remember = (el) => {
    try {
      seen.add(new WeakRef(el));
    } catch (_) {}
  };
  const proto = HTMLMediaElement.prototype;
  const originalPlay = proto.play;
  proto.play = function (...args) {
    remember(this);
    return originalPlay.apply(this, args);
  };
  // Elements already playing when this script arrived.
  document.addEventListener("playing", (e) => {
    if (e.target instanceof HTMLMediaElement) remember(e.target);
  }, true);

  const elements = () => {
    const all = new Set(document.querySelectorAll("audio, video"));
    for (const ref of seen) {
      const el = ref.deref();
      if (el) all.add(el);
      else seen.delete(ref);
    }
    return all;
  };

  // ---- Watching --------------------------------------------------------------

  const state = new WeakMap(); // element -> { time, since, step }

  const shouldBeMoving = (el) =>
    !el.paused &&
    !el.ended &&
    !el.seeking &&
    el.playbackRate > 0 &&
    el.readyState >= HTMLMediaElement.HAVE_FUTURE_DATA;

  const nudge = (el, s) => {
    try {
      if (s.step === 0) {
        console.debug("sabi stall guard: seeking in place at", el.currentTime);
        el.currentTime = el.currentTime;
      } else if (s.step === 1) {
        console.debug("sabi stall guard: pause and play at", el.currentTime);
        el.pause();
        setTimeout(() => {
          const p = el.play();
          if (p && p.catch) p.catch(() => {});
        }, REPLAY_DELAY_MS);
      } else {
        return; // tried both; wait for the player to move again
      }
    } catch (_) {}
    s.step++;
  };

  const check = () => {
    const now = Date.now();
    for (const el of elements()) {
      const time = el.currentTime;
      let s = state.get(el);
      if (!s) {
        state.set(el, { time, since: now, step: 0 });
        continue;
      }
      const moved = time !== s.time;
      s.time = time;
      if (moved || !shouldBeMoving(el)) {
        s.since = now;
        if (moved) s.step = 0;
        continue;
      }
      if (now - s.since < STUCK_MS) continue;
      s.since = now;
      nudge(el, s);
    }
  };

  setInterval(check, CHECK_MS);
})();
