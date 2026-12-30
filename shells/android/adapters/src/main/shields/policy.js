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

if (typeof module !== "undefined") module.exports = { parse, question, verdict, topPage };
