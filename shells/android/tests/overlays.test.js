"use strict";
const test = require("node:test");
const assert = require("node:assert");
Object.assign(global, require("../adapters/src/main/shields/taps.js"));
const { Overlays } = require("../adapters/src/main/shields/overlays.js");

const AD = "https://bet.test/";
global.innerWidth = 400;
global.innerHeight = 800;
global.location = { hostname: "film.example" };
global.NodeFilter = { SHOW_TEXT: 4 };
global.getComputedStyle = (e) => ({
  position: e.fixed ? "fixed" : "static", zIndex: "auto", visibility: "visible",
  backgroundImage: "none", overflowY: "visible",
});
global.document = {
  body: {},
  documentElement: {},
  hidden: true, // no timers
  createTreeWalker: (root) => {
    const words = [root.innerText];
    return {
      currentNode: null,
      nextNode() {
        if (words.length === 0) return null;
        this.currentNode = { data: words.pop(), parentElement: root };
        return this.currentNode;
      },
    };
  },
};

/** Just enough of an element to describe. */
function element(localName, { attributes = {}, parts = [], text = "", link = null, ...rest } = {}) {
  const style = new Map();
  return {
    localName, parts,
    innerText: text,
    textContent: text,
    parentElement: null,
    isConnected: true,
    getAttribute: (name) => attributes[name] ?? null,
    getBoundingClientRect: () => ({ left: 0, top: 0, right: 400, bottom: 800, width: 400, height: 800 }),
    querySelectorAll(selector) {
      if (selector === "*") return this.parts;
      return this.parts.filter((e) => /^(?:input|button|iframe)$/.test(e.localName));
    },
    closest: () => (link ? { href: link } : null),
    style: {
      getPropertyValue: (name) => style.get(name) ?? "",
      getPropertyPriority: () => "",
      setProperty: (name, value) => style.set(name, value),
      removeProperty: (name) => style.delete(name),
    },
    ...rest,
  };
}

const picture = (src, naturalWidth, link, attributes) => element("img", {
  src, currentSrc: src, naturalWidth, complete: true, link, attributes,
});
const overlays = (answer = () => true) => new Overlays(async (facts) => answer(facts));
const describe = (o, ...parts) => o.describe(element("div", { parts }));

test("pictures_are_described_with_where_they_lead", () => {
  const facts = describe(overlays(), picture("https://film.example/a.jpg", 300, AD));
  assert.deepStrictEqual(facts.pictures, [AD]);
  assert.strictEqual(facts.missing, 0);
});

test("a_blocked_picture_or_frame_is_missing", () => {
  const o = overlays();
  o.wasBlocked("https://ads.test/a.jpg");
  o.wasBlocked("https://ads.test/frame");
  assert.strictEqual(describe(o, picture("https://ads.test/a.jpg", 0)).missing, 1);
  const frame = element("iframe", { src: "https://ads.test/frame" });
  assert.deepStrictEqual([describe(o, frame).missing, describe(o, frame).usable], [1, false]);
});

test("regression_placeholders_and_a_sites_own_broken_pictures_are_not_missing", () => {
  const o = overlays();
  for (const img of [
    picture("data:image/gif;base64,R0", 1, AD),
    picture("https://cdn.example/logo.png", 0),
    picture("https://cdn.example/spacer.gif", 1),
    picture("https://ads.test/pixel", 0, AD, { width: "1" }),
  ]) assert.strictEqual(describe(o, img).missing, 0, img.src);
  assert.strictEqual(describe(o, picture("https://ads.test/a.jpg", 0, AD)).missing, 1);
});

test("a_picture_on_its_way_is_not_judged_yet", () => {
  const img = { ...picture("https://a.test/a.jpg", 0), complete: false };
  assert.strictEqual(describe(overlays(), img), null);
});

test("an_ad_is_hidden_once_the_app_says_so", async () => {
  const root = element("div", { fixed: true });
  const o = overlays();
  o.judge(root);
  await null; await null;
  assert.strictEqual(root.style.getPropertyValue("display"), "none");
});

test("regression_a_window_used_again_for_a_question_is_shown", async () => {
  const root = element("div", { fixed: true });
  const asked = [];
  const o = overlays((facts) => { asked.push(facts); return !facts.usable; });
  o.dismiss(root);
  o.reconsider(root);
  assert.strictEqual(asked.length, 0, "nothing changed");
  root.parts = [element("button", { text: "Yes" })];
  root.innerText = "Leave?";
  o.reconsider(root);
  await null; await null;
  assert.strictEqual(root.style.getPropertyValue("display"), "");
});

test("the_page_itself_is_never_the_window_of_a_close_button", () => {
  const app = element("div", { fixed: true, text: "words ".repeat(100) });
  const ad = element("div", { fixed: true });
  const button = element("span");
  button.parentElement = ad;
  ad.parentElement = app;
  assert.strictEqual(overlays().windowAround(button), ad);
  button.parentElement = app;
  assert.strictEqual(overlays().windowAround(button), null);
});
