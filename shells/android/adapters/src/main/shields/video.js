"use strict";
// Tells the app which videos the page plays, also ones that the engine loads
// without a request the extension can see, and where on the screen they are,
// so that the app can draw a download button over each. In every frame, as
// most players sit in one. Nothing is added to the page, so it cannot tell.
// Only reports: the app decides whether to offer a download.
(() => {
  const MAX_PLAYERS = 10;
  const MAX_FRAMES = 20;
  const MAX_DEPTH = 5;
  const MAX_ELEMENTS = 5000;
  // Smaller ones are decoration, and a button would cover them (CSS pixels).
  const MIN_WIDTH = 120;
  const MIN_HEIGHT = 80;
  // About the middle of the button.
  const CORNER = 24;
  const QUIET_MS = 200;
  const CHANGED_MS = 1000;
  const top = window === window.top;
  const send = (message) => browser.runtime.sendMessage(message).catch(() => {});

  // Where addresses sent the player: the video there is what was found.
  const moved = new Map();
  const address = (video) => {
    let url = video.currentSrc;
    for (let i = 0; i < 10 && moved.has(url); i++) url = moved.get(url);
    return url.length <= 8192 && /^(https?|blob):/i.test(url) ? url : "";
  };

  const told = new Set();
  const report = (video) => {
    const url = video.currentSrc;
    if (told.has(url) || url.length > 8192 || !/^https?:/i.test(url)) return;
    if (told.size >= 50) told.clear();
    told.add(url);
    if (!moved.has(url)) send({ video: url });
  };

  // Elements of the page and of its components, which hide theirs.
  const find = () => {
    const videos = [];
    const frames = [];
    let left = MAX_ELEMENTS;
    const search = (root) => {
      videos.push(...root.querySelectorAll("video"));
      frames.push(...root.querySelectorAll("iframe"));
      const all = root.querySelectorAll("*");
      for (let i = 0; i < all.length && left > 0; i++, left--) {
        if (!all[i].localName.includes("-")) continue;
        const inside = browser.dom.openOrClosedShadowRoot(all[i]);
        if (inside) search(inside);
      }
    };
    search(document);
    return { videos, frames };
  };

  const showing = (element) =>
    element.checkVisibility({ opacityProperty: true, visibilityProperty: true });

  // Whether something fixed to the screen, such as a header or a cookie
  // question, lies over the corner where the button would be.
  const covered = (video, x, y) => {
    const root = video.getRootNode();
    let over = root.elementFromPoint(x, y);
    while (over && over !== root.host && !over.contains(video) && over !== video) {
      if (/fixed|sticky/.test(getComputedStyle(over).position)) return true;
      over = over.parentElement;
    }
    return false;
  };

  // The part of an element's box that is on the screen, if it is enough.
  const visible = (box, view) => {
    const left = Math.max(view.x + box.left, view.left);
    const up = Math.max(view.y + box.top, view.top);
    const right = Math.min(view.x + box.right, view.right);
    const down = Math.min(view.y + box.bottom, view.bottom);
    if (right - left < MIN_WIDTH || down - up < MIN_HEIGHT / 2) return null;
    return { left, top: up, right, bottom: down };
  };

  // There may be buttons over this frame, or one inside it: they follow it.
  let active = false;
  // The page came back from the history, and the app forgot its videos.
  let restored = false;

  // `view`: where this frame is in the top page, and which part is on the
  // screen, all in the top page's coordinates.
  const place = (view) => {
    const { videos, frames } = find();
    const players = [];
    for (const video of videos) {
      const box = video.getBoundingClientRect();
      if (box.width < MIN_WIDTH || box.height < MIN_HEIGHT) continue;
      const part = visible(box, view);
      const url = part && address(video);
      if (!url || !showing(video)) continue;
      if (covered(video, part.left - view.x + CORNER, part.top - view.y + CORNER)) continue;
      // One that waits for the user's tap was not loaded, and so not seen.
      const idle = video.readyState === 0 && video.networkState !== HTMLMediaElement.NETWORK_LOADING;
      if (idle || restored) report(video);
      players.push({
        url,
        ms: Number.isFinite(video.duration) ? Math.round(video.duration * 1000) : 0,
        x: (part.left - view.screen.left) / view.screen.width,
        y: (part.top - view.screen.top) / view.screen.height,
      });
      if (players.length === MAX_PLAYERS) break;
    }
    const inside = view.depth < MAX_DEPTH ? shown(frames, view) : [];
    // The top page also says that it has none any more.
    if (players.length > 0 || (top && active)) send({ players, round: view.round });
    // The top page hears of players in its frames when they answer.
    active = players.length > 0 || (!top && inside.length > 0);
    if (active) watch();
    for (const { frame, inner } of inside) {
      send({ place: inner, frame: browser.runtime.getFrameId(frame) });
    }
  };

  // The frames on the screen, and what each has to know to place its own.
  const shown = (frames, view) => {
    const list = [];
    for (const frame of frames) {
      const box = frame.getBoundingClientRect();
      if (box.width < MIN_WIDTH || box.height < MIN_HEIGHT) continue;
      const part = visible(box, view);
      // A hidden frame does not know that it is, and would get a button.
      // One that is scaled or turned is not where its own sizes say.
      const straight = Math.abs(box.width - frame.offsetWidth) < 2 && Math.abs(box.height - frame.offsetHeight) < 2;
      if (!part || !straight || !showing(frame)) continue;
      const style = getComputedStyle(frame);
      const inner = {
        ...view,
        ...part,
        depth: view.depth + 1,
        x: view.x + box.left + frame.clientLeft + parseFloat(style.paddingLeft),
        y: view.y + box.top + frame.clientTop + parseFloat(style.paddingTop),
      };
      if (list.push({ frame, inner }) === MAX_FRAMES) break;
    }
    return list;
  };

  let round = 0;
  const look = () => {
    if (!top) {
      if (active || find().videos.length > 0) send({ look: true });
      return;
    }
    const v = window.visualViewport;
    const screen = { left: v.offsetLeft, top: v.offsetTop, width: v.width, height: v.height };
    place({
      round: ++round,
      depth: 0,
      x: 0,
      y: 0,
      left: v.offsetLeft,
      top: v.offsetTop,
      right: v.offsetLeft + v.width,
      bottom: v.offsetTop + v.height,
      screen,
    });
  };

  // Once the page is at rest: nothing is measured while it moves.
  let waiting = null;
  let due = 0;
  let hidden = false;
  const soon = (ms = QUIET_MS) => {
    const at = Date.now() + ms;
    // Many reasons to look, one look: none of them puts it off.
    if (waiting !== null && due <= at) return;
    clearTimeout(waiting);
    due = at;
    waiting = setTimeout(() => {
      waiting = null;
      hidden = false;
      look();
    }, ms);
  };
  const moving = () => {
    if (active && !hidden) {
      hidden = true;
      send({ moving: true });
    }
    // Only this does: the page is not at rest.
    clearTimeout(waiting);
    waiting = null;
    soon();
  };

  // A gallery that turns or closes moves its videos without a sound. Rarely,
  // as pages change all the time, and only while there is a button.
  let watching = null;
  const watch = () => {
    if (watching) return;
    watching = new MutationObserver(() => active && soon(CHANGED_MS));
    watching.observe(document, {
      attributeFilter: ["class", "hidden"],
      childList: true,
      subtree: true,
    });
  };

  browser.runtime.onMessage.addListener((message) => {
    if (!message) return;
    if (typeof message.moved === "string") {
      if (moved.size >= 50) moved.clear();
      moved.set(message.moved, String(message.to));
    } else if (message.place) {
      place(message.place);
    } else if (message.inside) {
      active = true;
      watch();
    } else if (message.look && top) {
      soon();
    }
  });
  const played = (event) => {
    if (!(event.target instanceof HTMLVideoElement)) return;
    report(event.target);
    soon();
  };
  document.addEventListener("loadedmetadata", played, true);
  document.addEventListener("playing", played, true);
  document.addEventListener("emptied", () => soon(), true);
  // A stream may say only later how long it is, which tells whose it is.
  document.addEventListener("durationchange", () => soon(), true);
  document.addEventListener("scroll", moving, { capture: true, passive: true });
  window.addEventListener("resize", moving);
  window.addEventListener("load", () => soon());
  window.addEventListener("pageshow", (event) => {
    if (!event.persisted) return;
    restored = true;
    told.clear();
    soon();
  });
  // Another tab was shown meanwhile, or the phone was turned.
  document.addEventListener("visibilitychange", () => soon());
  if (top) {
    window.visualViewport.addEventListener("scroll", moving);
    window.visualViewport.addEventListener("resize", moving);
  }
  document.addEventListener("DOMContentLoaded", () => {
    soon();
    // What loads late pushes the videos below it down.
    new ResizeObserver(() => soon()).observe(document.documentElement);
  });
})();
