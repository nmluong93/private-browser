"use strict";
// Hides ad containers. The stylesheets and rules come from the app; this
// script reports the class and id names it sees, and runs the rules that CSS
// cannot express (procedural.js).
(() => {
  const APP = "shields";
  const MAX_NAMES = 4096;
  const DELAY_MS = 200;
  const send = (message) => browser.runtime.sendNativeMessage(APP, message);

  const addCss = (css) => {
    if (!css) return;
    browser.runtime.sendMessage({ css }).catch(() => addToPage(css));
  };

  // Weaker, but better than no hiding.
  const addToPage = (css) => {
    const style = document.createElement("style");
    style.textContent = css;
    (document.head || document.documentElement).appendChild(style);
  };

  browser.runtime
    .sendMessage("tab")
    .then((tab) => send({ type: "bind", tab }))
    .catch(() => {});

  const seen = new Set();
  let classes = [];
  let ids = [];
  let timer = null;

  const note = (list, name, prefix) => {
    if (!name || name.length > 256 || list.length >= MAX_NAMES) return;
    const key = prefix + name;
    if (seen.size > 50000 || seen.has(key)) return;
    seen.add(key);
    list.push(name);
  };

  const collect = (element) => {
    note(ids, element.id, "#");
    for (const name of element.classList) note(classes, name, ".");
  };

  const collectTree = (root) => {
    if (root.nodeType !== Node.ELEMENT_NODE) return;
    collect(root);
    for (const e of root.querySelectorAll("[id],[class]")) collect(e);
  };

  const flush = () => {
    timer = null;
    if (classes.length === 0 && ids.length === 0) return;
    const message = { type: "names", classes, ids };
    classes = [];
    ids = [];
    send(message).then(addCss, () => {});
  };

  const schedule = () => {
    if (timer === null) timer = setTimeout(flush, DELAY_MS);
  };

  // What changed on the page is looked at in one go, after a pause.
  const watch = (generic, rules) => {
    if (generic) {
      collectTree(document.documentElement);
      schedule();
    }
    rules?.run();
    new MutationObserver((records) => {
      rules?.schedule();
      if (!generic) return;
      for (const record of records) {
        if (record.type === "characterData") continue;
        if (record.type === "attributes") collect(record.target);
        else for (const node of record.addedNodes) collectTree(node);
      }
      if (classes.length > 0 || ids.length > 0) schedule();
    }).observe(document.documentElement, {
      childList: true,
      subtree: true,
      attributes: true,
      attributeFilter: ["class", "id"],
      // A feed may only change the words of a card.
      characterData: rules !== null,
    });
  };

  send({ type: "page" }).then((text) => {
    const page = parse(text);
    if (!page) return;
    addCss(page.css);
    if (page.overlays) {
      const overlays = new Overlays((facts) =>
        send({ type: "overlay", ...facts }).then((answer) => answer === true)
      );
      guard.overlays = overlays;
      browser.runtime.onMessage.addListener((message) => {
        if (message && typeof message.blockedFrame === "string") overlays.frameBlocked(message.blockedFrame);
      });
      overlays.start();
    }
    const rules = page.steps?.length > 0 ? new ProceduralRules(page.steps) : null;
    if (!page.generic && !rules) return;
    const start = () => watch(page.generic, rules);
    if (document.readyState === "loading") {
      document.addEventListener("DOMContentLoaded", start, { once: true });
    } else {
      start();
    }
  }, () => {});
})();
