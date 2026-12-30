"use strict";
// Run with: node --test shells/android/tests
const test = require("node:test");
const assert = require("node:assert");
const {
  ProceduralRules, attributeTest, textTest, valueTest,
} = require("../adapters/src/main/shields/procedural.js");

/** Just enough of an element for the steps used here. */
function element(text, parent = null, attributes = {}) {
  const style = new Map();
  return {
    textContent: text,
    parentElement: parent,
    attributes: Object.entries(attributes).map(([name, value]) => ({ name, value })),
    removed: false,
    remove() { this.removed = true; },
    style: {
      cssText: "",
      getPropertyValue: (name) => style.get(name)?.[0] ?? "",
      getPropertyPriority: (name) => style.get(name)?.[1] ?? "",
      setProperty: (name, value, priority) => style.set(name, [value, priority]),
    },
  };
}

const display = (e) => e.style.getPropertyValue("display");
const css = (arg) => ({ type: "css-selector", arg });
const has = (arg) => ({ type: "has-text", arg });

function page(found) {
  global.document = {
    documentElement: element("root"),
    body: element("body"),
    querySelectorAll: (selector) => {
      if (!(selector in found)) throw new SyntaxError("bad selector");
      return found[selector];
    },
  };
  return global.document;
}

test("text_is_matched_plainly_or_as_a_pattern", () => {
  assert.ok(textTest("Sponsored")("x Sponsored y"));
  assert.ok(!textTest("Sponsored")("sponsored"));
  assert.ok(textTest("/^spon/i")("Sponsored"));
  assert.ok(textTest('"Ad: "')("Ad: shoes"));
  assert.ok(textTest("a/b")("a/b"), "a slash alone makes no pattern");
});

test("values_must_match_whole", () => {
  assert.ok(valueTest('"Ad"')('"Ad"'), "as `content` reports it");
  assert.ok(!valueTest("none")("none auto"));
  assert.ok(valueTest("/^ad/i")("Advert"));
});

test("attributes_match_by_name_and_value", () => {
  const e = element("", null, { "data-kind": "promo", onclick: "event()" });
  assert.ok(attributeTest('"data-kind"="promo"')(e));
  assert.ok(attributeTest("/^on/=/event/")(e));
  assert.ok(!attributeTest('"data-kind"="news"')(e));
  assert.ok(attributeTest("onclick")(e));
});

test("only_cards_with_the_text_are_hidden", () => {
  const ad = element("Sponsored shoes");
  const news = element("News");
  page({ ".card": [ad, news] });
  new ProceduralRules([{ selector: [css(".card"), has("Sponsored")] }]).run();
  assert.strictEqual(display(ad), "none");
  assert.strictEqual(display(news), "");
});

test("a_reused_card_is_shown_again_as_it_was", () => {
  const card = element("Sponsored");
  card.style.setProperty("display", "flex", "");
  page({ ".card": [card] });
  const rules = new ProceduralRules([{ selector: [css(".card"), has("Sponsored")] }]);
  rules.run();
  rules.run();
  assert.strictEqual(display(card), "none");
  card.textContent = "News";
  rules.run();
  assert.strictEqual(display(card), "flex");
});

test("upward_steps_hide_the_box_around_the_label", () => {
  const box = element("", element("outer"));
  page({ ".label": [element("Ad", box)] });
  new ProceduralRules([{ selector: [css(".label"), { type: "upward", arg: "1" }] }]).run();
  assert.strictEqual(display(box), "none");
});

test("actions_change_the_element_instead_of_hiding_it", () => {
  const wall = element("wall");
  page({ ".wall": [wall] });
  new ProceduralRules([{ selector: [css(".wall")], action: { type: "remove" } }]).run();
  assert.ok(wall.removed);
});

test("regression_removing_a_missing_class_does_not_touch_the_page", () => {
  const body = element("page");
  const names = new Set(["ads-not-loaded", "home"]);
  let changes = 0;
  body.classList = {
    contains: (name) => names.has(name),
    remove: (name) => { changes++; names.delete(name); },
  };
  page({ body: [body] });
  const rules = new ProceduralRules([
    { selector: [css("body")], action: { type: "remove-class", arg: "ads-not-loaded" } },
  ]);
  rules.run();
  rules.run();
  assert.deepStrictEqual([...names], ["home"]);
  assert.strictEqual(changes, 1, "each change would run the rules again");
});

test("regression_a_rule_never_hides_the_whole_page", () => {
  const doc = page({});
  doc.querySelectorAll = () => [doc.body, doc.documentElement];
  new ProceduralRules([
    { selector: [css("*")] },
    { selector: [css("*")], action: { type: "remove" } },
  ]).run();
  assert.strictEqual(display(doc.body), "");
  assert.ok(!doc.body.removed && !doc.documentElement.removed);
});

test("a_rule_the_engine_cannot_read_stops_no_other", () => {
  const ad = element("Ad");
  page({ ".ad": [ad] });
  new ProceduralRules([
    { selector: [css(".broken:watch-attr(x)")] },
    { selector: [css(".ad"), { type: "from-the-future", arg: "" }] },
    { selector: [css(".ad"), has("/(/")] },
    { selector: [css(".ad"), has("Ad")] },
  ]).run();
  assert.strictEqual(display(ad), "none");
});
