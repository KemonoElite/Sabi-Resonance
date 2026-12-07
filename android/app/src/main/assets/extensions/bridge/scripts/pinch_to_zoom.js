// Locks the viewport so pinching doesn't zoom the page. Runs only while
// "Pinch to zoom" is off (see core/src/scripts.rs).

(() => {
  const LOCKED = "width=device-width, initial-scale=1.0, maximum-scale=1.0, user-scalable=no";

  const lockViewport = () => {
    let viewport = document.querySelector('meta[name="viewport"]');
    if (!viewport) {
      viewport = document.createElement("meta");
      viewport.name = "viewport";
      (document.head || document.documentElement).appendChild(viewport);
    }
    if (viewport.content !== LOCKED) viewport.content = LOCKED;
  };

  lockViewport();
  new MutationObserver(lockViewport).observe(document.head || document.documentElement, { childList: true, subtree: true });
})();
