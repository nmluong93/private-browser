"use strict";
// Run with: node --test shells/android/tests
const test = require("node:test");
const assert = require("node:assert");
const { media, question, verdict } = require("../adapters/src/main/shields/policy.js");

test("a_script_is_asked_about_with_the_top_page", () => {
  const ask = question({
    type: "script",
    tabId: 3,
    method: "GET",
    url: "https://ads.example/a.js",
    documentUrl: "https://frame.example/",
    frameAncestors: [{ url: "https://mid.example/" }, { url: "https://top.example/" }],
  });
  assert.deepStrictEqual(ask, {
    type: "request",
    tab: 3,
    url: "https://ads.example/a.js",
    page: "https://top.example/",
    kind: "script",
    private: false,
  });
});

test("form_submissions_are_never_rewritten", () => {
  assert.strictEqual(question({ type: "main_frame", method: "POST", tabId: 1, url: "https://a.example/" }), null);
});

test("links_are_offered_for_cleaning", () => {
  const ask = question({ type: "main_frame", method: "GET", tabId: 1, url: "https://a.example/?gclid=1" });
  assert.strictEqual(ask.type, "navigate");
});

test("unknown_request_types_are_still_checked", () => {
  assert.strictEqual(
    question({ type: "speculative", method: "GET", tabId: 1, url: "https://a.example/", documentUrl: "https://b.example/" }).kind,
    "other"
  );
});

test("answers_map_to_web_request_results", () => {
  assert.deepStrictEqual(verdict('{"block":true}'), { cancel: true });
  assert.deepStrictEqual(verdict('{"redirect":"data:,"}'), { redirectUrl: "data:," });
  for (const allow of [null, undefined, "{}", "null", "block", "", '{"block":"yes"}', { block: true }]) {
    assert.deepStrictEqual(verdict(allow), {});
  }
});

test("a_request_says_whether_its_tab_is_private", () => {
  const details = { type: "sub_frame", tabId: 1, url: "https://a.example/", documentUrl: "https://b.example/" };
  assert.equal(question({ ...details, incognito: true }).private, true);
  assert.equal(question(details).private, false);
});

const response = (more) => ({
  type: "xmlhttprequest",
  tabId: 3,
  frameId: 4,
  statusCode: 200,
  url: "https://cdn.example/a",
  documentUrl: "https://player.example/embed",
  frameAncestors: [{ url: "https://top.example/" }],
  responseHeaders: [],
  ...more,
});

test("videos_and_manifests_are_reported_with_the_page_and_the_frame", () => {
  assert.deepStrictEqual(
    media(response({ type: "media", responseHeaders: [{ name: "content-type", value: "video/mp4" }] })),
    {
      type: "media",
      tab: 3,
      page: "https://top.example/",
      document: "https://player.example/embed",
      url: "https://cdn.example/a",
      contentType: "video/mp4",
      player: true,
      frame: 4,
    }
  );
  const named = media(response({ url: "https://cdn.example/a.M3U8?token=1" }));
  assert.strictEqual(named.player, false);
  const typed = response({ responseHeaders: [{ name: "Content-Type", value: "application/dash+xml" }] });
  assert.strictEqual(media(typed).contentType, "application/dash+xml");
});

test("other_responses_are_not_reported", () => {
  assert.strictEqual(media(response({})), null);
  assert.strictEqual(media(response({ url: "https://cdn.example/?next=a.m3u8" })), null);
  assert.strictEqual(media(response({ type: "media", statusCode: 404 })), null);
  assert.strictEqual(media(response({ type: "media", tabId: -1 })), null);
});
