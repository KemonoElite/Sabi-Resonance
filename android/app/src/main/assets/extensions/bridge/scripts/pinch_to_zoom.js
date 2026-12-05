// Zoom Disable Script: locks the viewport so pinching doesn't zoom the page.
// Only runs while "Pinch to zoom" is off (see sabi-resonance/src/scripts.rs).
(function() {
    const LOCKED = "width=device-width, initial-scale=1.0, maximum-scale=1.0, user-scalable=no";

    function applyViewportLock() {
        let viewport = document.querySelector('meta[name="viewport"]');
        if (!viewport) {
            viewport = document.createElement('meta');
            viewport.name = "viewport";
            document.head.appendChild(viewport);
        }
        if (viewport.content !== LOCKED) viewport.content = LOCKED;
    }

    applyViewportLock();

    const observer = new MutationObserver(() => {
        applyViewportLock();
    });

    observer.observe(document.head || document.documentElement, {
        childList: true,
        subtree: true
    });
})();
