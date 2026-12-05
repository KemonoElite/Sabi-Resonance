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

  // ---- Settings button ----
  // In the player's bottom bar, in place of its "Get App" tab (which only
  // sends you to the app store). The bar is found by what it holds, the
  // links to Search and Your Library, not by the player's class names, which
  // are scrambled and change. The Settings tab is a copy of the "Get App" tab
  // with a gear and a "Settings" label, so it looks like the bar's other tabs;
  // the original is hidden, not removed, so the player's own code is
  // undisturbed.
  //
  // Where there is no such bar (the desktop layout, or after a redesign), a
  // small gear sits in the top right corner of the home page instead. On any
  // page, long-pressing the app icon and picking Settings also works.
  const GEAR_PATH =
    "M9.586 2.586A2 2 0 0 1 11 2h2a2 2 0 0 1 2 2v.089l.473.196.063-.063a2.002 2.002 0 0 1 2.828 0l1.414 1.414a2 2 0 0 1 0 2.827l-.063.064.196.473H20a2 2 0 0 1 2 2v2a2 2 0 0 1-2 2h-.089l-.196.473.063.063a2.002 2.002 0 0 1 0 2.828l-1.414 1.414a2 2 0 0 1-2.828 0l-.063-.063-.473.196V20a2 2 0 0 1-2 2h-2a2 2 0 0 1-2-2v-.089l-.473-.196-.063.063a2.002 2.002 0 0 1-2.828 0l-1.414-1.414a2 2 0 0 1 0-2.827l.063-.064L4.089 15H4a2 2 0 0 1-2-2v-2a2 2 0 0 1 2-2h.09l.195-.473-.063-.063a2 2 0 0 1 0-2.828l1.414-1.414a2 2 0 0 1 2.827 0l.064.063L9 4.089V4a2 2 0 0 1 .586-1.414ZM8 12a4 4 0 1 1 8 0 4 4 0 0 1-8 0Z";
  const GEAR_SVG =
    '<svg width="22" height="22" viewBox="0 0 24 24" fill="#fff"><path fill-rule="evenodd" clip-rule="evenodd" d="' + GEAR_PATH + '"/></svg>';
  const openSettings = () => quiet("settings", call("settings_open").then(show));

  // The tab's label, in the app's language (the core has it); English until it answers.
  let tabLabel = "Settings";
  quiet("settings label", call("text", { key: "settings_tab" }).then((t) => {
    if (t) tabLabel = String(t);
    if (tab) relabel(tab);
  }));

  // -- The bottom bar --

  const SEARCH = 'a[href="/search"], a[href^="/search/"], a[href^="/search?"]';
  const LIBRARY = 'a[href^="/collection"]';
  // What "Get App" links to, if it is a link.
  const GET_APP = 'a[href*="download" i], a[href*="/get-app" i], a[href*="/app?" i], a[href*="apps.apple.com"], a[href*="play.google.com"]';
  const GET_APP_TEXT = /^get( the)? app$/i;

  /** The bar holding both Search and Your Library near the bottom of the screen, or null. */
  const findBar = () => {
    for (const search of document.querySelectorAll(SEARCH)) {
      for (const library of document.querySelectorAll(LIBRARY)) {
        let bar = search.parentElement;
        while (bar && !bar.contains(library)) bar = bar.parentElement;
        if (!bar || bar === document.body || bar === document.documentElement) continue;
        const r = bar.getBoundingClientRect();
        if (r.height > 0 && r.bottom > window.innerHeight * 0.6 && bar.children.length >= 3) return bar;
      }
    }
    return null;
  };

  /** The bar's "Get App" tab: the child of [bar] that isn't Home, Search or Your Library. */
  const findGetApp = (bar) => {
    const tabs = [...bar.children].filter((c) => !c.hasAttribute("data-sabi-tab"));
    const byLink = tabs.find((c) => c.matches(GET_APP) || c.querySelector(GET_APP));
    if (byLink) return byLink;
    const byText = tabs.find((c) => GET_APP_TEXT.test((c.textContent || "").trim()));
    if (byText) return byText;
    // Otherwise the tab that holds none of the player's own pages.
    const own = (c) => c.matches('a[href^="/"]') || !!c.querySelector('a[href^="/"]');
    const others = tabs.filter((c) => !own(c));
    return others.length === 1 ? others[0] : null;
  };

  // -- The Settings tab --

  let tab = null; // our tab, while it is in the bar
  let hiddenTab = null; // the "Get App" tab we hid

  /** The deepest element in [el] whose whole text is [text]. */
  const textHolder = (el, text) => {
    let found = null;
    for (const e of el.querySelectorAll("*")) {
      if (e.children.length === 0 && (e.textContent || "").trim() === text) found = e;
    }
    return found;
  };

  const relabel = (t) => {
    const holder = t.querySelector("[data-sabi-label]");
    if (holder) holder.textContent = tabLabel;
    t.setAttribute("aria-label", tabLabel);
  };

  const makeTab = (getApp) => {
    const t = getApp.cloneNode(true);
    const oldText = (getApp.textContent || "").trim();
    // A copy with nothing of the player's: no link, no ids or test names,
    // no labels that still say "Get App".
    for (const e of [t, ...t.querySelectorAll("*")]) {
      for (const name of ["href", "target", "rel", "id", "data-testid", "aria-label", "aria-current", "title"]) e.removeAttribute(name);
    }
    t.setAttribute("data-sabi-tab", "");
    t.setAttribute("role", "button");
    t.setAttribute("tabindex", "0");
    t.style.cursor = "pointer";

    // The gear, the size and colour of the icon it replaces.
    const tmp = document.createElement("span");
    tmp.innerHTML = '<svg viewBox="0 0 24 24" fill="currentColor"><path fill-rule="evenodd" clip-rule="evenodd" d="' + GEAR_PATH + '"/></svg>';
    const gearIcon = tmp.firstElementChild;
    const oldIcon = t.querySelector("svg, img");
    if (oldIcon) {
      for (const name of ["class", "width", "height", "style", "aria-hidden"]) {
        const v = oldIcon.getAttribute(name);
        if (v !== null) gearIcon.setAttribute(name, v);
      }
      if (!gearIcon.hasAttribute("width") && !gearIcon.hasAttribute("class")) gearIcon.setAttribute("width", "24");
      if (!gearIcon.hasAttribute("height") && !gearIcon.hasAttribute("class")) gearIcon.setAttribute("height", "24");
      oldIcon.replaceWith(gearIcon);
    } else {
      gearIcon.setAttribute("width", "24");
      gearIcon.setAttribute("height", "24");
      t.prepend(gearIcon);
    }

    // The label.
    let holder = oldText ? textHolder(t, oldText) : null;
    if (!holder) {
      holder = document.createElement("span");
      t.append(holder);
    }
    holder.setAttribute("data-sabi-label", "");
    relabel(t);

    // Capture, so the player never sees the tap as one on its own tab.
    const open = (e) => {
      e.preventDefault();
      e.stopPropagation();
      openSettings();
    };
    t.addEventListener("click", open, true);
    t.addEventListener("keydown", (e) => {
      if (e.key === "Enter" || e.key === " ") open(e);
    }, true);
    return t;
  };

  /** Puts the Settings tab in the bar; false if there is no bar to put it in. */
  const placeTab = () => {
    const bar = findBar();
    if (!bar) {
      if (tab) tab.remove();
      tab = null;
      return false;
    }
    const getApp = findGetApp(bar);
    if (!getApp) return !!(tab && bar.contains(tab));
    if (hiddenTab !== getApp) {
      if (hiddenTab) hiddenTab.style.removeProperty("display");
      hiddenTab = getApp;
    }
    getApp.style.setProperty("display", "none", "important");
    // A fresh copy when the player has redrawn its bar.
    if (!tab || tab.parentElement !== bar) {
      if (tab) tab.remove();
      tab = makeTab(getApp);
    }
    if (tab.previousElementSibling !== getApp) getApp.after(tab);
    return true;
  };

  // -- The gear, where there is no bar --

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
        'box-shadow:0 2px 6px rgba(0,0,0,.3);cursor:pointer" aria-label="Settings">' + GEAR_SVG + "</button>";
      root.querySelector("button").addEventListener("click", openSettings);
      (document.body || document.documentElement).appendChild(gear);
    } else if (!on && gear) {
      gear.remove();
      gear = null;
    }
  };
  // The home page: "/", or "/intl-xx" in some languages.
  const isHome = () => /^\/(intl-[a-z-]+\/?)?$/i.test(location.pathname);

  // The player redraws its bar and changes pages without reloading, so look
  // again whenever the page changes (at most every 250 ms), and every two
  // seconds in case a change slipped by.
  const watchGear = () => {
    let reported = false;
    const check = () => {
      let inBar = false;
      try {
        inBar = placeTab();
      } catch (e) {
        // Once: this runs often, and one toast says enough.
        if (!reported) report("settings tab", e);
        reported = true;
      }
      setGear(!inBar && isHome());
    };
    let pending = false;
    const soon = () => {
      if (pending) return;
      pending = true;
      setTimeout(() => {
        pending = false;
        check();
      }, 250);
    };
    check();
    new MutationObserver(soon).observe(document.documentElement, { childList: true, subtree: true });
    setInterval(check, 2000);
  };

  // ---- Start: once the page has loaded ----
  // Last, so everything above (watchGear included) is defined by the time
  // this can run, even if the page has already finished loading.
  const whenLoaded = () => {
    quiet("page scripts", injectScripts());
    watchGear();
  };
  if (document.readyState === "complete") whenLoaded();
  else window.addEventListener("load", whenLoaded, { once: true });
})();
