"use strict";
// Finds ads that cover the page: windows in its middle and bars at its
// bottom, also those left empty because their picture was blocked. This
// script only describes what lies over the page; the app decides whether it
// is an ad (`Overlay` in pb-shields).

const PROBES = [[0.5, 0.5], [0.5, 0.25], [0.5, 0.75], [0.5, 0.97], [0.1, 0.5], [0.9, 0.5]];
const MIN_PAUSE = 250;
const MAX_PAUSE = 5000;
// More than this is a part of the page, not a window over it.
const MAX_PARTS = 500;
const MAX_ADDRESSES = 32;
const AD_JUST_HIDDEN_MS = 3000;
const JUST_TAPPED_MS = 1500;

class Overlays {
  // `ask` sends a description to the app and resolves to true for an ad.
  constructor(ask) {
    this.ask = ask;
    this.asked = new WeakMap(); // element -> its description when last asked
    this.wanted = new WeakMap(); // element -> whether it came after a tap
    this.hidden = new Map(); // element -> its own inline `display`
    this.blockedFrames = new Set();
    this.timer = null;
    this.pause = MIN_PAUSE;
    this.lastAd = -Infinity;
  }

  start() {
    const soon = () => this.schedule(true);
    // Styles change all the time on some pages: look more rarely then.
    new MutationObserver((records) =>
      this.schedule(records.some((r) => r.type === "childList" && r.addedNodes.length > 0))
    ).observe(document.documentElement, {
      childList: true,
      subtree: true,
      attributes: true,
      attributeFilter: ["class", "id", "style", "open", "hidden"],
    });
    // Pictures that arrive, or do not, and windows that slide in.
    for (const type of ["load", "error", "animationend", "transitionend", "visibilitychange"]) {
      document.addEventListener(type, soon, true);
    }
    window.addEventListener("load", soon);
    soon();
  }

  frameBlocked(url) {
    if (this.blockedFrames.size >= 200) this.blockedFrames.clear();
    this.blockedFrames.add(url);
    this.schedule(true);
  }

  schedule(fresh) {
    if (fresh) this.pause = Math.max(MIN_PAUSE, this.cost ?? 0);
    if (document.hidden) return;
    // The first look is at once: an ad window should not flash up.
    const due = this.lastLook === undefined ? 0 : performance.now() + this.pause;
    if (this.timer !== null) {
      if (this.due <= due) return;
      clearTimeout(this.timer);
    }
    this.due = due;
    this.timer = setTimeout(() => this.look(), Math.max(0, due - performance.now()));
  }

  look() {
    this.timer = null;
    if (!document.body) return;
    const start = performance.now();
    this.lastLook = start;
    let news = false;
    for (const root of this.windows()) news = this.judge(root) || news;
    for (const root of [...this.hidden.keys()]) this.reconsider(root);
    // At most a tenth of the page's time, and less when nothing is new.
    this.cost = Math.min(MAX_PAUSE, (performance.now() - start) * 10);
    this.pause = Math.max(this.cost, news ? MIN_PAUSE : Math.min(MAX_PAUSE, this.pause * 2));
  }

  // What lies over the page now, outermost first.
  windows() {
    const found = new Set();
    for (const [x, y] of PROBES) {
      for (const e of document.elementsFromPoint(innerWidth * x, innerHeight * y).slice(0, 12)) {
        const chain = this.layers(e);
        if (chain.length === 0) continue;
        const hit = e.getBoundingClientRect();
        for (const layer of chain) {
          if (covers(layer.getBoundingClientRect()) || covers(hit)) found.add(layer);
        }
      }
    }
    return found;
  }

  // `e` and its parents that lie over the page, outermost first.
  layers(e) {
    const chain = [];
    for (; e && e !== document.body && e !== document.documentElement; e = e.parentElement) {
      const style = getComputedStyle(e);
      if (style.position === "fixed" || (style.position === "absolute" && Number(style.zIndex) >= 100)) {
        chain.unshift(e);
      }
    }
    return chain;
  }

  // The window a close button belongs to; never the page itself, which some
  // sites lay out as one fixed element.
  windowAround(button) {
    const small = (layer) => {
      const facts = layer !== button && this.describe(layer);
      return facts && !facts.usable && facts.letters < 200;
    };
    return this.layers(button).find(small) ?? null;
  }

  judge(root) {
    if (this.hidden.has(root)) return false;
    const now = performance.now();
    if (!this.wanted.has(root)) this.wanted.set(root, now - guard.lastTap < JUST_TAPPED_MS);
    const facts = this.describe(root);
    if (!facts) return false;
    facts.afterTap = this.wanted.get(root);
    facts.afterAd = now - this.lastAd < AD_JUST_HIDDEN_MS && isShade(root);
    const key = JSON.stringify(facts);
    if (this.asked.get(root) === key) return false;
    this.asked.set(root, key);
    this.ask(facts).then((ad) => {
      if (ad && root.isConnected) this.dismiss(root);
    }, () => {});
    return true;
  }

  // Null while a picture is still on its way, or for a part of the page.
  describe(root) {
    const parts = root.querySelectorAll("*");
    if (parts.length > MAX_PARTS) return null;
    const facts = { letters: 0, usable: false, missing: 0, pictures: [], links: [] };
    const picture = (e) => {
      if (facts.pictures.length < MAX_ADDRESSES) {
        facts.pictures.push(webAddress(e.closest("a[href]")) ?? "");
      }
    };
    for (const e of [root, ...parts]) {
      const name = e.localName;
      if (name === "a") {
        const address = webAddress(e);
        if (address && facts.links.length < MAX_ADDRESSES) facts.links.push(address);
      } else if (name === "iframe") {
        if (this.blockedFrames.has(e.src)) facts.missing++;
        else if (isSeen(e) && !isEmptyFrame(e)) facts.usable = true;
      } else if (name === "img") {
        if (!e.currentSrc && !e.src) continue;
        if (!e.complete && e.loading !== "lazy") return null;
        if (e.complete && e.naturalWidth <= 2) {
          // One that a blocked ad would have shown, not the site's own.
          if (hostOf(e.currentSrc || e.src) !== location.hostname) facts.missing++;
        } else if (isSeen(e) && !closeControl(e)) picture(e);
      } else if (/^(?:input|textarea|select|video|audio|canvas|object|embed)$/.test(name)) {
        if (e.type !== "hidden" && isSeen(e) && !closeControl(e)) facts.usable = true;
      } else if (name === "button" || e.getAttribute("role") === "button") {
        if (isSeen(e) && !closeControl(e)) facts.usable = true;
      } else if (isSeen(e) && getComputedStyle(e).backgroundImage.includes("url(") && !closeControl(e)) {
        picture(e);
      }
    }
    const words = (root.innerText || "").split("\n").filter((line) => !closeWord(line)).join("");
    facts.letters = (words.match(/\p{L}/gu) || []).length;
    return facts;
  }

  dismiss(root) {
    if (this.hidden.has(root)) return;
    const box = root.getBoundingClientRect();
    this.hidden.set(root, [root.style.getPropertyValue("display"), root.style.getPropertyPriority("display")]);
    this.asked.set(root, JSON.stringify(this.describeHidden(root)));
    root.style.setProperty("display", "none", "important");
    this.lastAd = performance.now();
    // A window in the middle often stops the page behind it from scrolling.
    if (box.top < innerHeight / 2) this.freePage();
    this.schedule(true); // for the shade behind it
  }

  freePage() {
    for (const e of [document.documentElement, document.body]) {
      const style = getComputedStyle(e);
      if (/hidden|clip/.test(style.overflowY)) e.style.setProperty("overflow", "auto", "important");
      if (style.position === "fixed") e.style.setProperty("position", "static", "important");
    }
  }

  // Sites use one window for many things: show it when it holds something
  // else now, and hide it again when the page only brings the ad back.
  reconsider(root) {
    if (!root.isConnected) {
      this.hidden.delete(root);
      return;
    }
    const facts = this.describeHidden(root);
    const key = JSON.stringify(facts);
    if (this.asked.get(root) !== key) {
      this.asked.set(root, key);
      this.ask(facts).then((ad) => {
        if (!ad) this.show(root);
      }, () => {});
    }
    if (this.hidden.has(root) && root.style.getPropertyValue("display") !== "none") {
      root.style.setProperty("display", "none", "important");
    }
  }

  // Without a layout only text and fields count.
  describeHidden(root) {
    let letters = 0;
    const texts = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
    for (let i = 0; i < MAX_PARTS && texts.nextNode(); i++) {
      if (/^(?:script|style|noscript)$/.test(texts.currentNode.parentElement?.localName)) continue;
      letters += (texts.currentNode.data.slice(0, 5000).match(/\p{L}/gu) || []).length;
    }
    return {
      letters,
      usable: root.querySelector("input:not([type=hidden]),textarea,select,video") !== null,
      missing: 1,
      pictures: [],
      links: [],
      afterTap: false,
      afterAd: false,
    };
  }

  show(root) {
    const before = this.hidden.get(root);
    if (!before) return;
    this.hidden.delete(root);
    this.asked.delete(root);
    if (before[0]) root.style.setProperty("display", before[0], before[1]);
    else root.style.removeProperty("display");
  }
}

const hostOf = (url) => {
  try {
    return new URL(url).hostname;
  } catch {
    return "";
  }
};

// Large enough to be a window or a bar, not a button in a corner.
function covers(box) {
  const width = Math.min(box.right, innerWidth) - Math.max(box.left, 0);
  const height = Math.min(box.bottom, innerHeight) - Math.max(box.top, 0);
  if (width <= 0 || height <= 0) return false;
  return (width >= innerWidth * 0.5 && height >= 40) || width * height >= innerWidth * innerHeight * 0.2;
}

function isShade(e) {
  const box = e.getBoundingClientRect();
  return box.width >= innerWidth * 0.9 && box.height >= innerHeight * 0.9;
}

function isSeen(e) {
  const box = e.getBoundingClientRect();
  return box.width >= 40 && box.height >= 20 && getComputedStyle(e).visibility !== "hidden";
}

function isEmptyFrame(frame) {
  try {
    return frame.contentDocument !== null && !frame.contentDocument.body?.firstElementChild;
  } catch {
    return false;
  }
}

if (typeof module !== "undefined") module.exports = { Overlays };
