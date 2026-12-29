"use strict";
// Asks the app about each request. The app holds its answers until the
// filter rules are ready, so nothing loads unprotected after a cold start.
const APP = "shields";

browser.webRequest.onBeforeRequest.addListener(
  (details) => {
    const ask = question(details);
    if (!ask) return {};
    return browser.runtime.sendNativeMessage(APP, ask).then(verdict, () => ({}));
  },
  { urls: ["http://*/*", "https://*/*", "ws://*/*", "wss://*/*"] },
  ["blocking"]
);

// Pages load only after this, so none goes past the listener above. The
// app may not be listening yet: try until it answers. Not before private
// tabs are allowed: Gecko restarts the extension to allow them, and a page
// that loads during the restart would get no answer.
const ready = async () => {
  try {
    if (
      (await browser.extension.isAllowedIncognitoAccess()) &&
      (await browser.runtime.sendNativeMessage(APP, { type: "ready" })) === true
    ) {
      return;
    }
  } catch {
    // The app is not listening yet.
  }
  setTimeout(ready, 50);
};
ready();

// A page tells the app which extension tab it is, so blocked counts reach
// the right browser tab.
browser.runtime.onMessage.addListener((message, sender) => {
  if (message === "tab" && sender.tab) return Promise.resolve(sender.tab.id);
  return undefined;
});
