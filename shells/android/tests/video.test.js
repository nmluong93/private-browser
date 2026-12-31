"use strict";
const test = require("node:test");
const assert = require("node:assert");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");

const script = fs.readFileSync(path.join(__dirname, "../adapters/src/main/shields/video.js"), "utf8");

const rect = (left, top, width, height) => ({ left, top, width, height, right: left + width, bottom: top + height });

// One frame, 400 by 800 on the screen when it is the top page. Timers run
// when `rest` is called.
function page({ top = true, frames = [] } = {}) {
  class HTMLVideoElement {
    constructor(currentSrc, box, more) {
      Object.assign(this, { currentSrc, box, duration: NaN, readyState: 4, networkState: 1 }, more);
    }
    getBoundingClientRect() {
      return this.box;
    }
    checkVisibility() {
      return !this.hidden;
    }
    getRootNode() {
      return document;
    }
  }
  const videos = [];
  const covers = [];
  const sent = [];
  const events = {};
  const timers = new Map();
  let hear;
  const on = (name, run) => (events[name] = run);
  const window = {
    addEventListener: () => {},
    visualViewport: { offsetLeft: 0, offsetTop: 0, width: 400, height: 800, addEventListener: () => {} },
  };
  window.top = top ? window : {};
  const document = {
    addEventListener: on,
    querySelectorAll: (what) => (what === "video" ? videos : what === "iframe" ? frames : []),
    elementFromPoint: () => covers[0] || null,
  };
  vm.runInNewContext(script, {
    window,
    HTMLVideoElement,
    HTMLMediaElement: { NETWORK_LOADING: 2 },
    getComputedStyle: (element) => ({ paddingLeft: "3px", paddingTop: "4px", position: element.position || "static" }),
    Date: { now: () => 0 },
    MutationObserver: class {
      constructor(run) {
        this.observe = () => (events.changed = run);
      }
    },
    setTimeout: (run) => (timers.set(timers.size + 1, run), timers.size),
    clearTimeout: (id) => timers.set(id, null),
    document,
    browser: {
      runtime: {
        // As the extension sees it: a copy.
        sendMessage: (message) => (sent.push(JSON.parse(JSON.stringify(message))), Promise.resolve()),
        onMessage: { addListener: (run) => (hear = run) },
        getFrameId: (frame) => frame.id,
      },
    },
  });
  return {
    sent,
    add: (...args) => videos[videos.push(new HTMLVideoElement(...args)) - 1],
    play: (video) => events.playing({ target: video }),
    lengthen: (video) => events.durationchange && events.durationchange({ target: video }),
    scroll: () => events.scroll(),
    change: () => events.changed && events.changed(),
    cover: (position) => (covers[0] = { position, contains: () => false, parentElement: null }),
    hear: (message) => hear(message),
    rest: () => {
      const due = [...timers.values()];
      timers.clear();
      due.forEach((run) => run && run());
    },
    take: (kind) => sent.splice(0).filter((m) => kind in m),
  };
}

test("a_played_video_is_reported_once", () => {
  const { sent, add, play } = page();
  const video = add("https://a.example/v.mp4", rect(0, 0, 300, 200));
  play(video);
  play(video);
  play(add("blob:https://a.example/1", rect(0, 0, 300, 200)));
  assert.deepStrictEqual(sent, [{ video: "https://a.example/v.mp4" }]);
});

test("a_video_that_was_sent_elsewhere_is_known_by_where_it_went", () => {
  const { add, play, hear, rest, take } = page();
  hear({ moved: "https://a.example/play", to: "https://a.example/next" });
  hear({ moved: "https://a.example/next", to: "https://cdn.example/v.mp4" });
  // A circle ends too.
  hear({ moved: "https://a.example/x", to: "https://a.example/x" });
  hear(null);
  play(add("https://a.example/play", rect(0, 0, 300, 200)));
  play(add("https://a.example/x", rect(0, 0, 300, 200)));
  rest();
  const [{ players }] = take("players");
  assert.strictEqual(players[0].url, "https://cdn.example/v.mp4");
});

test("players_on_the_screen_are_placed_as_parts_of_it", () => {
  const { add, play, rest, take } = page();
  play(add("https://a.example/1.mp4", rect(100, 200, 200, 100), { duration: 12.3456 }));
  add("https://a.example/below.mp4", rect(0, 900, 300, 200));
  add("https://a.example/tiny.mp4", rect(0, 0, 50, 50));
  add("https://a.example/hidden.mp4", rect(0, 0, 300, 200), { hidden: true });
  // Half scrolled out: its corner is where the screen begins.
  add("blob:https://a.example/2", rect(0, -100, 300, 200), { duration: Infinity });
  rest();
  assert.deepStrictEqual(take("players"), [
    {
      round: 1,
      players: [
        { url: "https://a.example/1.mp4", ms: 12346, x: 0.25, y: 0.25 },
        { url: "blob:https://a.example/2", ms: 0, x: 0, y: 0 },
      ],
    },
  ]);
});

test("regression_the_length_of_a_stream_is_told_once_it_is_known", () => {
  const { add, play, lengthen, rest, take } = page();
  const video = add("blob:https://a.example/1", rect(0, 0, 300, 200), { duration: Infinity });
  play(video);
  rest();
  assert.strictEqual(take("players")[0].players[0].ms, 0);
  video.duration = 3;
  lengthen(video);
  rest();
  assert.strictEqual(take("players")[0].players[0].ms, 3000);
});

test("a_video_that_waits_for_a_tap_is_reported_too", () => {
  const { add, hear, rest, take } = page();
  add("https://a.example/v.mp4", rect(0, 0, 300, 200), { readyState: 0 });
  hear({ look: true });
  rest();
  assert.deepStrictEqual(take("video"), [{ video: "https://a.example/v.mp4" }]);
});

test("buttons_go_while_the_page_moves_and_come_back_at_rest", () => {
  const { add, play, scroll, rest, take } = page();
  const video = add("https://a.example/v.mp4", rect(0, 0, 300, 200));
  play(video);
  rest();
  take("players");
  scroll();
  scroll();
  assert.strictEqual(take("moving").length, 1);
  video.box = rect(0, -500, 300, 200);
  rest();
  assert.deepStrictEqual(take("players"), [{ round: 2, players: [] }]);
});

test("a_page_without_videos_says_nothing", () => {
  const { sent, scroll, rest } = page();
  scroll();
  rest();
  assert.deepStrictEqual(sent, []);
});

test("a_frame_learns_where_it_is_and_places_its_own_videos", () => {
  const iframe = (more) => ({
    id: 9,
    clientLeft: 7,
    clientTop: 8,
    offsetWidth: 320,
    offsetHeight: 400,
    checkVisibility: () => true,
    getBoundingClientRect: () => rect(40, 200, 320, 400),
    ...more,
  });
  const hidden = iframe({ id: 8, checkVisibility: () => false });
  const scaled = iframe({ id: 7, offsetWidth: 640 });
  const above = page({ frames: [hidden, scaled, iframe()] });
  above.hear({ look: true });
  above.rest();
  assert.strictEqual(above.sent.length, 1);
  const { place, frame } = above.sent.pop();
  assert.strictEqual(frame, 9);

  const inside = page({ top: false });
  inside.add("blob:https://b.example/1", rect(30, 28, 200, 150), { duration: 3 });
  inside.hear({ place });
  assert.deepStrictEqual(inside.take("players"), [
    { round: 1, players: [{ url: "blob:https://b.example/1", ms: 3000, x: 80 / 400, y: 240 / 800 }] },
  ]);
  // Only the top page knows the whole: a frame asks it to look.
  inside.scroll();
  inside.rest();
  assert.deepStrictEqual(inside.sent, [{ moving: true }, { look: true }]);

  // The page tells the app nothing until a frame has something.
  above.scroll();
  assert.deepStrictEqual(above.take("moving"), []);
  above.hear({ inside: true });
  above.scroll();
  above.rest();
  assert.deepStrictEqual(above.sent.slice(0, 2), [{ moving: true }, { round: 2, players: [] }]);
});

test("what_is_fixed_to_the_screen_gets_no_button_on_top", () => {
  const { add, play, cover, rest, take } = page();
  play(add("https://a.example/v.mp4", rect(0, 0, 300, 200)));
  cover("sticky");
  rest();
  assert.deepStrictEqual(take("players"), []);
});

test("the_controls_of_a_player_do_not_hide_its_button", () => {
  const { add, play, cover, rest, take } = page();
  play(add("https://a.example/v.mp4", rect(0, 0, 300, 200)));
  cover("absolute");
  rest();
  assert.strictEqual(take("players").length, 1);
});

test("a_video_that_goes_takes_its_button_along", () => {
  const { add, play, change, rest, take } = page();
  const video = add("https://a.example/v.mp4", rect(0, 0, 300, 200));
  play(video);
  rest();
  take("players");
  video.hidden = true;
  change();
  rest();
  assert.deepStrictEqual(take("players"), [{ round: 2, players: [] }]);
  // Nothing left to watch.
  change();
  rest();
  assert.deepStrictEqual(take("players"), []);
});
