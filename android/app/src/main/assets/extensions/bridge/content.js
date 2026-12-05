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
  // The page has no spot for one, so a small gear sits in the top right
  // corner of the home page. On other pages, long-press the app icon and
  // pick Settings. If the gear covers something, move it: `top` and `right`
  // below.
  const GEAR_SVG =
    '<svg width="22" height="22" viewBox="0 0 24 24" fill="#fff"><path fill-rule="evenodd" clip-rule="evenodd" d="M9.586 2.586A2 2 0 0 1 11 2h2a2 2 0 0 1 2 2v.089l.473.196.063-.063a2.002 2.002 0 0 1 2.828 0l1.414 1.414a2 2 0 0 1 0 2.827l-.063.064.196.473H20a2 2 0 0 1 2 2v2a2 2 0 0 1-2 2h-.089l-.196.473.063.063a2.002 2.002 0 0 1 0 2.828l-1.414 1.414a2 2 0 0 1-2.828 0l-.063-.063-.473.196V20a2 2 0 0 1-2 2h-2a2 2 0 0 1-2-2v-.089l-.473-.196-.063.063a2.002 2.002 0 0 1-2.828 0l-1.414-1.414a2 2 0 0 1 0-2.827l.063-.064L4.089 15H4a2 2 0 0 1-2-2v-2a2 2 0 0 1 2-2h.09l.195-.473-.063-.063a2 2 0 0 1 0-2.828l1.414-1.414a2 2 0 0 1 2.827 0l.064.063L9 4.089V4a2 2 0 0 1 .586-1.414ZM8 12a4 4 0 1 1 8 0 4 4 0 0 1-8 0Z"/></svg>';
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
      root.querySelector("button").addEventListener("click", () => quiet("settings", call("settings_open").then(show)));
      (document.body || document.documentElement).appendChild(gear);
    } else if (!on && gear) {
      gear.remove();
      gear = null;
    }
  };
  // The home page: "/", or "/intl-xx" in some languages.
  const isHome = () => /^\/(intl-[a-z-]+\/?)?$/i.test(location.pathname);
  // The player changes pages without reloading, so look again now and then.
  const watchGear = () => {
    const check = () => setGear(isHome());
    check();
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
