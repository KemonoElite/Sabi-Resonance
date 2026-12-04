// Runs at the start of every player page, in the extension's own world
// (the page's own scripts can't see this code). It:
//   * puts the bridge the page scripts call (ThemeBridge) into the page,
//   * shows the settings screen that the Rust core renders,
//   * carries out back-button steps the core decides,
//   * asks for the page scripts to run once the page has loaded.
// Everything is decided by the Rust core. Requests go to the app over one
// native port (runtime.connectNative) as { id, cmd, args } and come back as
// { id, reply: { value, error, effects } }; the app also sends back-button
// steps down the same port.
"use strict";

(() => {
  const host = location.hostname;
  if (!/(^|\.)spotify\.com$/i.test(host)) return;
  if (window.top !== window) return;

  const APP = "sabi";
  const page = window.wrappedJSObject; // the page's side of the window

  // ---- The port to the app ----
  let port = null;
  let nextId = 1;
  const pending = new Map();
  let onBack = () => {}; // set below
  const onPortMessage = (msg) => {
    if (!msg) return;
    if (msg.event === "back") {
      quiet("back", Promise.resolve().then(() => onBack(msg.action)));
      return;
    }
    const waiter = msg.id && pending.get(msg.id);
    if (!waiter) return;
    pending.delete(msg.id);
    const reply = msg.reply;
    if (reply && reply.error) waiter.reject(new Error(reply.error));
    else waiter.resolve(reply ? reply.value : null);
  };
  const ensurePort = () => {
    if (port) return port;
    const p = browser.runtime.connectNative(APP);
    p.onMessage.addListener(onPortMessage);
    p.onDisconnect.addListener(() => {
      if (port === p) port = null;
      for (const waiter of pending.values()) waiter.reject(new Error("app disconnected"));
      pending.clear();
    });
    port = p;
    return p;
  };

  /** Sends a command to the core; resolves to its value. */
  const call = (cmd, args) =>
    new Promise((resolve, reject) => {
      const id = nextId++;
      pending.set(id, { resolve, reject });
      try {
        ensurePort().postMessage({ id, cmd, args: args || {} });
      } catch (e) {
        pending.delete(id);
        reject(e);
      }
    });
  /** Reports a problem to the app (shown as a toast while Sabi Resonance is new). */
  const report = (where, e) => {
    try {
      ensurePort().postMessage({ cmd: "log", args: { where, message: String((e && e.message) || e) } });
    } catch (_) {}
  };
  const quiet = (where, p) => p.catch((e) => report(where, e));

  // ---- Settings screen: the core renders it, this mounts it ----
  let screen = null;
  const hide = () => {
    if (screen) screen.el.remove();
    screen = null;
  };
  const show = (html) => {
    if (!html) return hide();
    if (!screen) {
      const el = document.createElement("div");
      el.id = "__sabi_settings";
      el.style.cssText = "all:initial;";
      const root = el.attachShadow({ mode: "closed" });
      root.addEventListener("click", (e) => {
        const target = e.target.closest("[data-event]");
        if (!target || (target.dataset.self && e.target !== target)) return;
        const event = { type: target.dataset.event };
        if (target.dataset.key) event.key = target.dataset.key;
        quiet("settings", call("settings_event", { event }).then(show));
      });
      (document.body || document.documentElement).appendChild(el);
      screen = { el, root };
    }
    screen.root.innerHTML = html;
  };

  // ---- The bridges the page scripts call ----
  const toText = (v) => (v === undefined || v === null ? "" : String(v));
  const exportBridge = (name, methods) => {
    const obj = new page.Object();
    for (const [key, fn] of Object.entries(methods)) exportFunction(fn, obj, { defineAs: key });
    Object.defineProperty(page, name, { value: obj, writable: false, configurable: false });
  };
  exportBridge("ThemeBridge", {
    onThemeColorChanged: (color) => {
      const c = toText(color);
      if (c && c !== "null") quiet("theme", call("theme_color", { color: c }));
    },
  });

  // ---- Back button: the app forwards the core's first step here ----
  onBack = async (action) => {
    if (!action) return;
    if (action.do === "render") return show(action.html);
    if (action.do === "close_settings") return hide();
    if (action.do === "ask_page") {
      // A page script may define backHandlerNB() to handle the press itself
      // (close a dialog, say). None does yet, so the answer is
      // "false" and the app goes back in the history, or exits.
      let result = "false";
      try {
        if (typeof page.backHandlerNB === "function") result = String(page.backHandlerNB());
      } catch (_) {}
      await call("back_page_result", { result });
    }
  };
  // Connect now, so the app can send back-button steps from the start.
  try {
    ensurePort();
  } catch (_) {}

  // ---- Network blocking (shields.js, in the background page) ----
  // It blocks ad requests while "Block ads" is on. Tell it the setting as
  // early as possible, and when scripts/adblock.js sees an ad start or end
  // (it announces that with an event on the document).
  quiet("shields", call("page_scripts").then((files) => browser.runtime.sendMessage({ shields: files.includes("adblock.js") })));
  document.addEventListener("__sabi_ad", (e) => {
    browser.runtime.sendMessage({ adBreak: e.detail === "1" }).catch(() => {});
  });

  // ---- Page scripts ----
  const injectScripts = async () => {
    const files = await call("page_scripts");
    const result = await browser.runtime.sendMessage({ inject: files });
    if (!result || !result.ok) throw new Error((result && result.error) || "no answer from background");
    // scripts.js sets __sabiScripts in the page; if it's missing, the scripts
    // were sent but didn't run there.
    let running = false;
    try {
      running = page.__sabiScripts === true;
    } catch (_) {}
    if (!running) report("page scripts", `sent ${files.length} but they aren't running in the page`);
  };

  // ---- Settings tab, and the player's own promotions ----
  // The player has no spot for Sabi's settings, so Sabi takes over the last tab
  // of its bottom bar (the one that offers "Get App"): it becomes "Settings".
  // Pages without that bar (the desktop layout, say) get a small gear in the top
  // right corner of the home page instead. On other pages, long-press the app
  // icon and pick Settings. The upsell card on the home page is hidden here too.
  //
  // The player changes its page without notice and gives its elements generated
  // class names, so none of this uses class names: it finds things by what they
  // are (links, buttons, where they sit). If it stops matching, the lists and
  // rules right here are the place to look. When unsure it does nothing: a
  // leftover promotion is better than a missing part of the player.

  // The tabs the bottom bar keeps: home, search, library. Matched by the path of
  // their link, which is the same in every language.
  const KEPT_TABS = /^\/(intl-[a-z-]+\/?)?$|^\/(intl-[a-z-]+\/)?(search|collection|library)(\/|$)/i;
  // Links to the paid plan's pages: the upsell card on the home page has some.
  const PROMO_LINKS = 'a[href*="/premium"]';
  // A link to any of these is real content, so it is never part of the card.
  const CONTENT_LINKS = [
    "playlist", "album", "artist", "track", "show", "episode", "user", "genre",
  ].map((kind) => `a[href*="/${kind}/"]`).join(",");

  const GEAR_PATH =
    "M9.586 2.586A2 2 0 0 1 11 2h2a2 2 0 0 1 2 2v.089l.473.196.063-.063a2.002 2.002 0 0 1 2.828 0l1.414 1.414a2 2 0 0 1 0 2.827l-.063.064.196.473H20a2 2 0 0 1 2 2v2a2 2 0 0 1-2 2h-.089l-.196.473.063.063a2.002 2.002 0 0 1 0 2.828l-1.414 1.414a2 2 0 0 1-2.828 0l-.063-.063-.473.196V20a2 2 0 0 1-2 2h-2a2 2 0 0 1-2-2v-.089l-.473-.196-.063.063a2.002 2.002 0 0 1-2.828 0l-1.414-1.414a2 2 0 0 1 0-2.827l.063-.064L4.089 15H4a2 2 0 0 1-2-2v-2a2 2 0 0 1 2-2h.09l.195-.473-.063-.063a2 2 0 0 1 0-2.828l1.414-1.414a2 2 0 0 1 2.827 0l.064.063L9 4.089V4a2 2 0 0 1 .586-1.414ZM8 12a4 4 0 1 1 8 0 4 4 0 0 1-8 0Z";
  const gearSvg = (size, fill) =>
    `<svg width="${size}" height="${size}" viewBox="0 0 24 24" fill="${fill}" aria-hidden="true"><path fill-rule="evenodd" clip-rule="evenodd" d="${GEAR_PATH}"/></svg>`;

  const TAB = "data-sabi-tab"; // marks the tab Sabi added
  const GONE = "data-sabi-hidden"; // marks what Sabi hid
  const conceal = (el) => {
    if (el.getAttribute(GONE) === null) el.setAttribute(GONE, "");
    if (el.style.display !== "none") el.style.setProperty("display", "none", "important");
  };

  // The label comes from the core (it knows the language); this is until it does.
  let navLabel = "Settings";
  quiet("label", call("text", { key: "nav_settings" }).then((t) => { if (t && t !== "nav_settings") navLabel = t; }));

  // -- The bottom bar --
  const isKept = (el) =>
    el.matches("a[href]") ? KEPT_TABS.test(el.pathname) : [...el.querySelectorAll("a[href]")].some((a) => KEPT_TABS.test(a.pathname));

  // The bar is the element whose children are the tabs: a few of them, at the
  // bottom of the screen, at least two of them the kept ones.
  let bar = null;
  const findBar = () => {
    if (bar && bar.isConnected) return bar;
    bar = null;
    const seen = new Set();
    for (const a of document.querySelectorAll("a[href]")) {
      if (!KEPT_TABS.test(a.pathname)) continue;
      // Tabs may sit in wrappers of their own: climb to the bar itself.
      let item = a;
      for (let i = 0; i < 6 && item.parentElement && item.parentElement.childElementCount < 3; i++) item = item.parentElement;
      const candidate = item.parentElement;
      if (!candidate || seen.has(candidate)) continue;
      seen.add(candidate);
      if (candidate.childElementCount > 6) continue;
      if ([...candidate.children].filter(isKept).length < 2) continue;
      const r = candidate.getBoundingClientRect();
      if (r.height === 0 || r.height > 160 || r.top < window.innerHeight / 2) continue;
      bar = candidate;
      return bar;
    }
    return null;
  };

  // A copy of the tab it replaces, so it looks and spaces exactly like the others,
  // with Sabi's gear and label and a tap that opens Sabi's settings.
  const makeTab = (from) => {
    const tab = from.cloneNode(true);
    tab.removeAttribute(GONE);
    tab.style.removeProperty("display");
    tab.setAttribute(TAB, "");
    for (const el of [tab, ...tab.querySelectorAll("*")]) {
      for (const name of ["href", "target", "rel", "download", "id", "data-testid", "aria-current", "aria-selected"]) el.removeAttribute(name);
    }
    tab.setAttribute("role", "button");
    tab.setAttribute("tabindex", "0");
    tab.setAttribute("aria-label", navLabel);

    const oldIcon = from.querySelector("svg, img");
    const size = Math.round((oldIcon && oldIcon.getBoundingClientRect().width) || 24);
    const icon = document.createElement("template");
    icon.innerHTML = gearSvg(size, "currentColor");
    const mine = tab.querySelector("svg, img");
    if (mine) mine.replaceWith(icon.content.firstChild);
    else tab.prepend(icon.content.firstChild);

    // The first piece of text becomes the label; any others are emptied.
    let labelNode = null;
    const walker = document.createTreeWalker(tab, NodeFilter.SHOW_TEXT);
    for (let n = walker.nextNode(); n; n = walker.nextNode()) {
      if (!n.nodeValue.trim()) continue;
      if (!labelNode) labelNode = n;
      else n.nodeValue = "";
    }
    if (labelNode) labelNode.nodeValue = navLabel;
    else {
      const span = document.createElement("span");
      span.textContent = navLabel;
      tab.append(span);
    }

    const open = (e) => {
      e.preventDefault();
      e.stopPropagation();
      quiet("settings", call("settings_open").then(show));
    };
    tab.addEventListener("click", open, true);
    tab.addEventListener("keydown", (e) => {
      if (e.key === "Enter" || e.key === " ") open(e);
    });
    return tab;
  };

  // True when the bar has the settings tab (now or already).
  const tidyNav = () => {
    const b = findBar();
    if (!b) return false;
    const items = [...b.children];
    let tab = items.find((c) => c.hasAttribute(TAB));
    // What the player puts after its own tabs: the "Get App" tab.
    const extra = items.filter((c) => c !== tab).pop();
    if (!extra || isKept(extra)) return !!tab;
    if (!tab) {
      tab = makeTab(extra);
      extra.after(tab);
    }
    conceal(extra);
    return true;
  };

  // -- The upsell card --
  // An icon-only button: the card's close (X) button.
  const hasCloseButton = (el) =>
    [...el.querySelectorAll("button, [role='button']")].some((b) => !b.textContent.trim() && b.querySelector("svg"));
  const PAGE_PARTS = "main, nav, body, [role='main']";

  // The card is the smallest block around a plan link that also holds the close
  // button. Gives up if it first reaches real content or something too big.
  const promoCard = (link) => {
    let el = link.parentElement;
    for (let i = 0; el && i < 8; i++, el = el.parentElement) {
      if (el.matches(PAGE_PARTS) || el.querySelector(CONTENT_LINKS)) return null;
      if (!hasCloseButton(el)) continue;
      const r = el.getBoundingClientRect();
      if (r.height === 0 || r.height > window.innerHeight * 0.7 || el.textContent.length > 800) return null;
      // Take its bare wrappers along, so no empty padded box is left behind.
      let top = el;
      for (let j = 0; j < 3; j++) {
        const p = top.parentElement;
        if (!p || p.childElementCount !== 1 || p.matches(PAGE_PARTS)) break;
        top = p;
      }
      return top;
    }
    return null;
  };

  const hidePromo = () => {
    for (const link of document.querySelectorAll(PROMO_LINKS)) {
      if (link.closest(`[${GONE}], [${TAB}]`)) continue;
      const card = promoCard(link);
      if (card) conceal(card);
    }
  };

  // -- The fallback gear --
  let gear = null;
  const setGear = (on) => {
    if (on && !gear) {
      gear = document.createElement("div");
      gear.id = "__sabi_gear";
      gear.style.cssText = "all:initial;position:fixed;right:12px;top:10px;z-index:2147483646;";
      const root = gear.attachShadow({ mode: "closed" });
      root.innerHTML =
        '<button style="width:40px;height:40px;border:0;border-radius:50%;padding:0;display:flex;' +
        "align-items:center;justify-content:center;background:rgba(40,40,40,.8);" +
        'box-shadow:0 2px 6px rgba(0,0,0,.3);cursor:pointer" aria-label="Settings">' + gearSvg(22, "#fff") + "</button>";
      root.querySelector("button").addEventListener("click", () => quiet("settings", call("settings_open").then(show)));
      (document.body || document.documentElement).appendChild(gear);
    } else if (!on && gear) {
      gear.remove();
      gear = null;
    }
  };
  // The home page: "/", or "/intl-xx" in some languages.
  const isHome = () => /^\/(intl-[a-z-]+\/?)?$/i.test(location.pathname);

  // -- Keeping it up --
  let missingSince = 0;
  const tidy = () => {
    const hasTab = tidyNav();
    hidePromo();
    if (hasTab || !isHome()) {
      missingSince = 0;
      setGear(false);
      return;
    }
    // No settings tab on the home page: the bar may still be loading. If it
    // isn't there after a few seconds, show the gear instead.
    if (!missingSince) missingSince = Date.now();
    if (Date.now() - missingSince > 3000) setGear(true);
  };
  // The player changes pages without reloading and draws its parts late, so
  // look again whenever the page's structure changes (and now and then).
  const watchPage = () => {
    let queued = false;
    let reported = false;
    const later = () => {
      if (queued) return;
      queued = true;
      setTimeout(() => {
        queued = false;
        try {
          tidy();
        } catch (e) {
          if (!reported) report("tidy", e);
          reported = true;
        }
      }, 150);
    };
    new MutationObserver(later).observe(document.documentElement, { childList: true, subtree: true });
    setInterval(later, 2000);
    later();
  };

  // ---- Start: once the page has loaded ----
  // Last, so everything above (watchPage included) is defined by the time
  // this can run, even if the page has already finished loading.
  const whenLoaded = () => {
    quiet("page scripts", injectScripts());
    watchPage();
  };
  if (document.readyState === "complete") whenLoaded();
  else window.addEventListener("load", whenLoaded, { once: true });
})();
