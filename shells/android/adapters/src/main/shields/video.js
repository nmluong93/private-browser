"use strict";
// Tells the app which videos the page plays, also ones that the engine loads
// without a request the extension can see. In every frame, as most players
// sit in one. Only reports: the app decides whether to offer a download.
(() => {
  let last = "";
  const report = (event) => {
    const video = event.target;
    if (!(video instanceof HTMLVideoElement)) return;
    const url = video.currentSrc;
    if (url === last || url.length > 8192 || !/^https?:/i.test(url)) return;
    last = url;
    browser.runtime.sendMessage({ video: url }).catch(() => {});
  };
  document.addEventListener("loadedmetadata", report, true);
  document.addEventListener("playing", report, true);
})();
