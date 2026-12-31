"use strict";
// Pure helpers: turn a webRequest event into a question for the core, and
// the core's answer into a webRequest result. No decisions are made here.

const KINDS = {
  main_frame: "document",
  sub_frame: "subdocument",
  script: "script",
  stylesheet: "stylesheet",
  image: "image",
  imageset: "image",
  font: "font",
  media: "media",
  object: "other",
  xmlhttprequest: "xhr",
  websocket: "websocket",
  beacon: "ping",
  ping: "ping",
};

// The top-level page a request belongs to: the user's per-site choice is
// about the page they see, not about a frame inside it.
function topPage(details) {
  const ancestors = details.frameAncestors || [];
  if (ancestors.length > 0) return ancestors[ancestors.length - 1].url;
  return details.documentUrl || details.originUrl || "";
}

function question(details) {
  if (details.type === "main_frame") {
    // Only plain GET loads may be cleaned: a redirect would drop a form.
    if (details.method !== "GET") return null;
    return {
      type: "navigate",
      tab: details.tabId,
      url: details.url,
      source: details.originUrl || "",
    };
  }
  // The browser's own requests have no tab and no page.
  if (details.tabId < 0 && !topPage(details)) return null;
  return {
    type: "request",
    tab: details.tabId,
    url: details.url,
    page: topPage(details),
    kind: KINDS[details.type] || "other",
    private: details.incognito === true,
  };
}

// A picture or a frame right in the page, not in a frame of it.
function isPartOfPage(details) {
  if (details.tabId < 0) return false;
  if (details.type === "sub_frame") return details.parentFrameId === 0;
  return details.frameId === 0 && (details.type === "image" || details.type === "imageset");
}

// What a page loaded, if it may be a video or a stream's manifest. A cheap
// first look at every response; the core has the last word.
function media(details) {
  if (details.tabId < 0 || details.statusCode < 200 || details.statusCode > 299) return null;
  const header = (details.responseHeaders || []).find((h) => h.name.toLowerCase() === "content-type");
  const contentType = (header && header.value) || "";
  const player = details.type === "media";
  const manifest =
    /mpegurl|dash\+xml/i.test(contentType) || /\.(m3u8|mpd)$/i.test(details.url.split(/[?#]/, 1)[0]);
  if (!player && !manifest) return null;
  return {
    type: "media",
    tab: details.tabId,
    page: topPage(details),
    document: details.documentUrl || details.originUrl || "",
    url: details.url,
    contentType,
    player,
    frame: details.frameId,
  };
}

// The app answers in JSON text, or with null when blocking is off.
function parse(answer) {
  if (typeof answer !== "string") return null;
  try {
    return JSON.parse(answer);
  } catch {
    return null;
  }
}

function verdict(text) {
  const answer = parse(text);
  if (!answer || typeof answer !== "object") return {};
  if (typeof answer.redirect === "string") {
    return { redirectUrl: answer.redirect };
  }
  return answer.block === true ? { cancel: true } : {};
}

if (typeof module !== "undefined") module.exports = { isPartOfPage, media, parse, question, verdict, topPage };
