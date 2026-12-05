// Runs the page scripts (scripts/*.js) in the page itself ("MAIN" world),
// where the page's own code runs, when the content script asks. Which ones
// run is decided by the Rust core from the settings.
"use strict";

const SAFE_NAME = /^[a-z_]+\.js$/;

async function tabIdFor(sender) {
  if (sender.tab && sender.tab.id !== undefined) return sender.tab.id;
  const [active] = await browser.tabs.query({ active: true, currentWindow: true });
  return active && active.id;
}

browser.runtime.onMessage.addListener((msg, sender) => {
  if (!msg || !Array.isArray(msg.inject)) return undefined;
  const files = msg.inject.filter((f) => SAFE_NAME.test(f)).map((f) => `scripts/${f}`);
  return tabIdFor(sender)
    .then((tabId) =>
      browser.scripting.executeScript({
        target: { tabId, frameIds: [sender.frameId || 0] },
        files,
        world: "MAIN",
      })
    )
    .then(
      () => ({ ok: true, count: files.length }),
      (e) => ({ ok: false, error: String((e && e.message) || e) })
    );
});
