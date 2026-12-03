// Network blocking for the web player ("shields"): what Brave does with its
// filter lists, built in here so it doesn't depend on uBlock Origin loading or
// on a filter list keeping up with the player. Runs in the background page
// while "Block ads" is on in Sabi's settings (content.js tells it).
//
// Audio ads are the hard part. They aren't a call to a known ad server, they
// are ordinary media files. Cancelling one would leave the player waiting for
// an ad that never loads, so its media request is answered with a one-second
// silent clip instead: the player believes the ad has played and carries on
// with the music. Brave's and uBlock Origin's Spotify rules do the same thing
// (a `redirect=noop-1s` filter); this is that, done by hand.
//
// The player changes without notice. Everything that depends on how it serves
// ads is in the lists right below; when ads get through, that is the place to
// look. (Run a debug build and watch the log for "sabi shields:" lines to see
// what gets caught.)

(() => {
  "use strict";

  // ---- What to look for ----------------------------------------------------

  // Ad networks and trackers. Any request to them is cancelled.
  const AD_NETWORKS = [
    "doubleclick.net",
    "googlesyndication.com",
    "2mdn.net",
    "adxcel.com",
    "amillionads.com",
    "fastly-insights.com",
  ];

  // Spotify's own ad-only hosts. Media from them is replaced by silence (see
  // above); anything else (beacons, scripts, images) is cancelled.
  const AD_HOSTS = [
    "adeventtracker.spotify.com",
    "aet.spotify.com",
    "ads-akp.spotify.com",
    "audio-ads.spotify.com",
    "pixel.spotify.com",
    "mp3ad.scdn.co",
  ];

  // Where the player's media comes from. Music reaches the player through
  // MediaSource (not a plain media request), so only ads and podcasts are
  // plain `media` requests to these hosts.
  const CDNS = ["scdn.co", "spotifycdn.com", "akamaized.net"];

  // Paths on those CDNs that carry ad audio (from the Spotify rules of
  // uBlock Origin and Brave). Always replaced by silence.
  const AD_AUDIO = [
    { host: /^adstudio-assets\./, path: /^\/audio\// },
    { host: /(^|\.)(scdn\.co|spotifycdn\.com)$/, path: /^\/(mp3|mp3-ad)\// },
    { host: /(^|\.)akamaized\.net$/, path: /^\/audio\// },
  ];

  // While the page says an ad is playing, *every* media request to the CDNs
  // is answered with silence, so an ad served from a path not listed above is
  // still caught. The cap is a safety net, like the one in scripts/adblock.js.
  const MAX_BREAK_MS = 3 * 60 * 1000;

  // ---- State ---------------------------------------------------------------

  const SILENCE = browser.runtime.getURL("silence/silence-1s.wav");
  let enabled = true; // "Block ads" in Sabi's settings
  let breakSince = 0; // when the page said an ad started; 0 = no ad playing

  // content.js sends { shields: bool } (the setting) and { adBreak: bool }
  // (scripts/adblock.js saw an ad start or end).
  browser.runtime.onMessage.addListener((msg) => {
    if (!msg) return undefined;
    if (typeof msg.shields === "boolean") enabled = msg.shields;
    if (typeof msg.adBreak === "boolean") breakSince = msg.adBreak ? Date.now() : 0;
    return undefined;
  });

  // ---- Deciding ------------------------------------------------------------

  const hostIs = (host, base) => host === base || host.endsWith("." + base);
  const inBreak = () => breakSince !== 0 && Date.now() - breakSince < MAX_BREAK_MS;

  // True if the request comes from a player page, not, say, a sign-in page.
  const fromPlayer = (d) => {
    try {
      return hostIs(new URL(d.documentUrl || d.originUrl || "").hostname.toLowerCase(), "spotify.com");
    } catch (_) {
      return false;
    }
  };

  const note = (what, d) => console.debug("sabi shields:", what, d.type, d.url);

  /** The webRequest answer for one request: cancel, redirect to silence, or nothing. */
  const decide = (d) => {
    let url;
    try {
      url = new URL(d.url);
    } catch (_) {
      return undefined;
    }
    const host = url.hostname.toLowerCase();

    if (AD_NETWORKS.some((n) => hostIs(host, n))) {
      note("cancel", d);
      return { cancel: true };
    }
    if (AD_HOSTS.includes(host)) {
      note(d.type === "media" ? "silence" : "cancel", d);
      return d.type === "media" ? { redirectUrl: SILENCE } : { cancel: true };
    }

    if (d.type !== "media" || !fromPlayer(d)) return undefined;
    if (!CDNS.some((c) => hostIs(host, c))) return undefined;
    if (AD_AUDIO.some((r) => r.host.test(host) && r.path.test(url.pathname))) {
      note("silence (ad path)", d);
      return { redirectUrl: SILENCE };
    }
    if (inBreak()) {
      note("silence (ad break)", d);
      return { redirectUrl: SILENCE };
    }
    return undefined;
  };

  const patterns = [...new Set([...AD_NETWORKS, ...CDNS, "spotify.com"])].map((h) => `*://*.${h}/*`);
  browser.webRequest.onBeforeRequest.addListener((d) => (enabled ? decide(d) : undefined), { urls: patterns }, ["blocking"]);
})();
