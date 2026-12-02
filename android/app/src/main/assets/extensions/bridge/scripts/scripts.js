// Page script for Spotify's web player. background.js injects it into the
// page itself (the "MAIN" world) after every page load, before any other
// script in this folder. It stays small on purpose: it only touches
// Spotify's page where it has to.

(() => {
  // content.js looks for this to tell that the scripts really run in the page.
  window.__sabiScripts = true;

  // Colour the system bars like the page: report <meta name="theme-color">
  // now and whenever it changes. Without one, the app keeps its default.
  const meta = document.querySelector('meta[name="theme-color"]');
  if (!meta) return;
  const notify = () => window.ThemeBridge?.onThemeColorChanged?.(meta.content || "null");
  notify();
  new MutationObserver(notify).observe(meta, { attributes: true, attributeFilter: ["content"] });
})();
