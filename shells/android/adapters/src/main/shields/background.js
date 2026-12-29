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
// app may not be listening yet: try until it answers.
const ready = () => {
  const again = () => setTimeout(ready, 50);
  browser.runtime
    .sendNativeMessage(APP, { type: "ready" })
    .then((heard) => { if (heard !== true) again(); }, again);
};
ready();

// A page tells the app which extension tab it is, so blocked counts reach
// the right browser tab.
browser.runtime.onMessage.addListener((message, sender) => {
  if (message === "tab" && sender.tab) return Promise.resolve(sender.tab.id);
  return undefined;
});
