"use strict";
const test = require("node:test");
const assert = require("node:assert");
const {
  closeControl, closeName, closeWord, linkOn, webAddress,
} = require("../adapters/src/main/shields/taps.js");

global.document = { body: {}, documentElement: {} };

/** Just enough of an element for these helpers. */
function element(attributes = {}, { text = "", size = [30, 30], parent = null } = {}) {
  return {
    localName: "span",
    parentElement: parent,
    textContent: text,
    getAttribute: (name) => attributes[name] ?? null,
    getBoundingClientRect: () => ({ width: size[0], height: size[1] }),
  };
}

test("words_and_marks_that_close_are_known", () => {
  for (const word of ["x", " × ", "Close", "CLOSE AD", "Đóng", "đóng  quảng cáo", "Bỏ qua", "Skip ad"]) {
    assert.ok(closeWord(word), word);
  }
  for (const word of ["", "xem", "Closed today", "Đóng góp", "Close the deal"]) {
    assert.ok(!closeWord(word), word);
  }
});

test("class_names_that_close_are_known", () => {
  for (const name of ["close", "btn-close", "popup_close", "adClose", "closeBtn", "close-ads.png", "btn-dong"]) {
    assert.ok(closeName(name), name);
  }
  for (const name of ["disclosed", "enclose", "closest", "hop-dong", "tat-ca"]) {
    assert.ok(!closeName(name), name);
  }
});

test("a_close_button_is_found_from_what_is_inside_it", () => {
  const button = element({ class: "ad-close" });
  assert.strictEqual(closeControl(element({}, { parent: button })), button);
  assert.strictEqual(closeControl(element({}, { text: "×" }))?.textContent, "×");
  assert.ok(closeControl(element({ src: "/img/close.png?v=2" })));
  assert.ok(closeControl(element({ "aria-label": "Close" })));
});

test("something_large_is_no_close_button", () => {
  const card = element({ class: "close" }, { size: [360, 300] });
  assert.strictEqual(closeControl(card), null);
  assert.strictEqual(closeControl(element({}, { parent: card })), null);
});

test("only_web_links_are_reported", () => {
  const link = { localName: "a", href: "https://a.example/" };
  assert.strictEqual(linkOn([element(), link]), link);
  assert.strictEqual(linkOn([element(), { localName: "a", href: "" }]), null);
  assert.strictEqual(webAddress(link), "https://a.example/");
  assert.strictEqual(webAddress({ href: "javascript:void(0)" }), null);
  assert.strictEqual(webAddress(null), null);
});
