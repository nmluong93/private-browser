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

// A page tells the app which extension tab it is, so blocked counts reach
// the right browser tab.
browser.runtime.onMessage.addListener((message, sender) => {
  if (message === "tab" && sender.tab) return Promise.resolve(sender.tab.id);
  return undefined;
});
