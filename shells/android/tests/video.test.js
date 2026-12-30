"use strict";
const test = require("node:test");
const assert = require("node:assert");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");

const script = fs.readFileSync(path.join(__dirname, "../adapters/src/main/shields/video.js"), "utf8");

function page() {
  class HTMLVideoElement {}
  const sent = [];
  const events = {};
  let hear;
  vm.runInNewContext(script, {
    HTMLVideoElement,
    document: { addEventListener: (name, run) => (events[name] = run) },
    browser: {
      runtime: {
        sendMessage: (message) => (sent.push(message.video), Promise.resolve()),
        onMessage: { addListener: (run) => (hear = run) },
      },
    },
  });
  const play = (currentSrc) =>
    events.playing({ target: Object.assign(new HTMLVideoElement(), { currentSrc }) });
  return { sent, play, hear: (message) => hear(message) };
}

test("a_played_video_is_reported_once", () => {
  const { sent, play } = page();
  play("https://a.example/v.mp4");
  play("https://a.example/v.mp4");
  play("blob:https://a.example/1");
  assert.deepStrictEqual(sent, ["https://a.example/v.mp4"]);
});

test("a_video_that_was_sent_elsewhere_is_not_reported_twice", () => {
  const { sent, play, hear } = page();
  hear({ moved: "https://a.example/play" });
  hear(null);
  play("https://a.example/play");
  assert.deepStrictEqual(sent, []);
});
