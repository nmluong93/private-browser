"use strict";
// Tells the app what the user tapped, before the page can react: pages turn
// a tap on the text, or on an ad's close button, into a visit to the ad's
// site. In every frame, as taps on a player land in one. The app decides
// what the page may open (`Tap` in pb-shields).

const CLOSE_WORDS =
  /^(?:[x×✕✖✗✘⨯╳⊗ⓧ]|\[ ?x ?\]|close(?: ?x| ads?)?|x close|dismiss|skip ads?|no,? thanks|đóng(?: lại| quảng cáo)?|tắt(?: quảng cáo)?|bỏ qua(?: quảng cáo)?)$/i;
const CLOSE_NAMES =
  /(?:^|[^a-z])(?:close|closer|closebtn|closebutton|btnclose|popupclose|adclose|dismiss|(?:nut|btn)[-_]?(?:dong|tat))(?:$|[^a-z])/i;
// A close button is small; a card whose class says "close" is not one.
const MAX_CLOSE_WIDTH = 200;
const MAX_CLOSE_HEIGHT = 80;

const closeWord = (text) => CLOSE_WORDS.test(text.replace(/\s+/g, " ").trim());
const closeName = (name) => CLOSE_NAMES.test(name.replace(/([a-z])([A-Z])/g, "$1-$2"));

// The close button `target` is in, or null.
function closeControl(target) {
  let e = target;
  for (let up = 0; e && e.getAttribute && up < 4; up++, e = e.parentElement) {
    if (e === document.body || e === document.documentElement) return null;
    const box = e.getBoundingClientRect();
    if (box.width > MAX_CLOSE_WIDTH || box.height > MAX_CLOSE_HEIGHT) return null;
    const attribute = (name) => (e.getAttribute(name) || "").slice(0, 500);
    const file = attribute("src").split(/[?#]/, 1)[0].split("/").pop();
    const text = e.textContent || "";
    if (
      (text.length < 40 && closeWord(text)) ||
      ["aria-label", "title", "alt", "value"].some((n) => closeWord(attribute(n))) ||
      ["id", "class", "aria-label"].some((n) => closeName(attribute(n))) ||
      closeName(file)
    ) {
      return e;
    }
  }
  return null;
}

// The link that a tap on this path follows, or null.
function linkOn(path) {
  return path.find((e) => /^(?:a|area)$/.test(e.localName) && typeof e.href === "string" && e.href) || null;
}

const webAddress = (link) => (link && /^https?:/i.test(link.href) ? link.href.slice(0, 8192) : null);

// `e` and its parents that lie over the page, outermost first.
function layers(e) {
  const chain = [];
  for (; e && e !== document.body && e !== document.documentElement; e = e.parentElement) {
    const style = getComputedStyle(e);
    if (style.position === "fixed" || (style.position === "absolute" && Number(style.zIndex) >= 100)) {
      chain.unshift(e);
    }
  }
  return chain;
}

// Large enough to be a window or a bar, not a button in a corner.
function covers(box) {
  const width = Math.min(box.right, innerWidth) - Math.max(box.left, 0);
  const height = Math.min(box.bottom, innerHeight) - Math.max(box.top, 0);
  if (width <= 0 || height <= 0) return false;
  return (width >= innerWidth * 0.5 && height >= 40) || width * height >= innerWidth * innerHeight * 0.2;
}

// Whether a tap on this path closes something. A link that looks like a
// close button only counts in a window over the page (in a frame, the frame
// may be one), and never when it leads to the site called X.
function closes(path, inFrame) {
  const button = closeControl(path[0]);
  if (!button) return false;
  const address = webAddress(linkOn(path));
  if (!address) return true;
  if (/^https?:\/\/(?:[^/]+\.)?(?:x|twitter)\.com(?:[/?#]|$)/i.test(address)) return false;
  return inFrame || layers(button).some((e) => covers(e.getBoundingClientRect()));
}

// Set once the app says that shields are on for the page.
const guard = { overlays: null, lastTap: -Infinity };

if (typeof module !== "undefined") {
  module.exports = { closeControl, closeName, closeWord, closes, covers, guard, layers, linkOn, webAddress };
} else {
  let told = false;
  const tell = (event) => {
    const path = event.composedPath();
    guard.lastTap = performance.now();
    browser.runtime
      .sendNativeMessage("shields", {
        type: "tap",
        link: webAddress(linkOn(path)) || "",
        closes: closes(path, window !== window.top),
      })
      .catch(() => {});
  };
  // On the window and before any script of the page: it cannot stop these.
  window.addEventListener("pointerdown", (event) => {
    if (!event.isTrusted) return;
    told = true;
    tell(event);
  }, { capture: true, passive: true });
  window.addEventListener("click", (event) => {
    if (!event.isTrusted) return;
    // A keyboard or a screen reader clicks without touching.
    if (!told) tell(event);
    told = false;
    // The app refuses the ad's address; the window should close all the same.
    const path = event.composedPath();
    const address = webAddress(linkOn(path));
    if (!guard.overlays || !address || !closes(path, false)) return;
    if (new URL(address).hostname === location.hostname) return;
    const root = guard.overlays.windowAround(closeControl(path[0]));
    if (root) setTimeout(() => guard.overlays.dismiss(root));
  }, true);
}
