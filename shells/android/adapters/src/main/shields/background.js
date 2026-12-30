"use strict";
// Asks the app about each request. The app holds its answers until the
// filter rules are ready, so nothing loads unprotected after a cold start.
const APP = "shields";

browser.webRequest.onBeforeRequest.addListener(
  (details) => {
    const ask = question(details);
    if (!ask) return {};
    return browser.runtime.sendNativeMessage(APP, ask).then((text) => {
      const result = verdict(text);
      if (result.cancel && details.type === "sub_frame" && details.parentFrameId === 0) {
        // The page may have a window around it that is empty now.
        browser.tabs
          .sendMessage(details.tabId, { blockedFrame: details.url }, { frameId: 0 })
          .catch(() => {});
      }
      return result;
    }, () => ({}));
  },
  { urls: ["http://*/*", "https://*/*", "ws://*/*", "wss://*/*"] },
  ["blocking"]
);

// Videos the user could download. Only listens: no response waits for it.
const tell = (found) => browser.runtime.sendNativeMessage(APP, found).catch(() => {});
browser.webRequest.onHeadersReceived.addListener(
  (details) => {
    if (details.type === "media" && details.tabId >= 0 && details.statusCode >= 300 && details.statusCode < 400) {
      // Its page remembers this (video.js), so that it ends with the page.
      browser.tabs
        .sendMessage(details.tabId, { moved: details.url }, { frameId: details.frameId })
        .catch(() => {});
    }
    const found = media(details);
    if (found) tell(found);
  },
  { urls: ["http://*/*", "https://*/*"], types: ["media", "xmlhttprequest", "other"] },
  ["responseHeaders"]
);

// Pages load only after this, so none goes past the listener above. The
// app may not be listening yet: try until it answers. Not before private
// tabs are allowed: Gecko restarts the extension to allow them, and a page
// that loads during the restart would get no answer.
const ready = async (wait) => {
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
  // Ever more rarely: if it never works, it must not keep the phone busy.
  setTimeout(() => ready(wait * 2), wait);
};
ready(25);

// A page tells the app which extension tab it is, so blocked counts reach
// the right browser tab.
browser.runtime.onMessage.addListener((message, sender) => {
  if (message === "tab" && sender.tab) return Promise.resolve(sender.tab.id);
  if (sender.tab && message && typeof message.video === "string") {
    tell({
      type: "media",
      tab: sender.tab.id,
      page: sender.tab.url,
      document: sender.url,
      url: message.video,
      contentType: "",
      player: true,
    });
    return undefined;
  }
  // As the user's stylesheet, not the page's: a page cannot see it, remove
  // it, or show an ad again with a stronger style of its own.
  if (sender.tab && message && typeof message.css === "string") {
    return browser.tabs.insertCSS(sender.tab.id, {
      code: message.css,
      cssOrigin: "user",
      frameId: sender.frameId,
      runAt: "document_start",
    });
  }
  return undefined;
});
