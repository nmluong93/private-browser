# 0031. Video downloads

- Status: Accepted
- Date: 2026-12-30

## Context

Users want to save videos they watch. Some videos are one file. Most are
streams: a manifest (HLS or DASH) that names hundreds of short pieces, often
with the sound apart. The app could only save what a site itself offered as
a download.

## Decision

- **A new crate, `pb-media`**, decides what is a video, reads HLS and DASH
  manifests, orders the qualities and plans the pieces. It depends on none
  of our crates; only `pb-api` depends on it. It never loads anything.
- **The shell reports, the core decides.** The extension reports responses
  to `<video>` elements and responses that look like manifests
  (`Core::note_media`). The list is per tab, bounded, in memory, and ends
  with the page, the tab or a Burn.
- **Nothing is loaded before the user asks.** Opening "Download video" loads
  the manifests of the videos found, to show their qualities and why one
  cannot be saved. Choosing one loads its pieces.
- **A button on each video** saves that one, because a list cannot say which
  is which. The extension's content script measures where the players are,
  once the page is at rest, and the app draws its own buttons over the page.
  Nothing is added to the page, so it cannot tell that the browser is this
  one, nor press or move a button. While the page scrolls there are none.
  Each frame measures its own players and tells the frames in it where they
  are, so embedded players work too. A button shows only when the core knows
  something to save (`Core::videos_of`): the file that the player names, or,
  for a player that a script feeds, the streams that its frame loaded. For
  streams the length of the video decides (`Manifest::lasts`). Only a sure
  match is saved at once; otherwise the user sees the list.
- **Every request goes by the core's rules** (`VideoAccess::request`), and
  redirects are not followed but asked about again:
  - `http(s)` only, and only HTTPS for a video on a secure page;
  - cookies only to the page's own site, and only when that site's page or
    frame asked for the video. The engine treats a download as a
    visit, so other sites would otherwise get their first-party cookies;
  - only the origin of the page or frame as referrer;
  - private tabs load with private storage, and nothing goes to the cache.
- **DRM is never bypassed.** Any DRM system in a manifest means that the
  video is refused. Plain AES-128 in HLS is opened: its key is an ordinary
  file that the page itself loads. Android's own cipher does this.
- **Live streams are refused**, as are streams with several clocks (cut-in
  ads), except as a transport stream, which can be kept as it came.
- **Android repacks streams into one MP4 or WebM file** with its own
  `MediaExtractor` and `MediaMuxer`, without re-encoding. When it cannot, a
  stream with one track is saved as it came.
- **Saving in a private tab is the user's choice**, and the sheet says that
  the file stays and that other apps can see it. Its name is a plain
  "Video", never the page's title. The pieces of a stream wait in the app's cache folder and
  go when the download ends, is stopped, or the app starts again; a Burn
  stops downloads and removes what is unfinished.
- **A foreground service** keeps a download going in the background. New
  permissions: `FOREGROUND_SERVICE`, `FOREGROUND_SERVICE_DATA_SYNC` and
  `WAKE_LOCK`, none of which asks the user or gives access to data. The
  notification does not name the video, and the app does not ask to show
  notifications.

New dependency: **`roxmltree`** (MIT or Apache-2.0) for DASH manifests, which
are untrusted XML. It has no unsafe code and loads nothing; DTDs, and so
entity bombs, are off, and nodes are limited. Its only dependency, `memchr`,
is already in the tree.

## Alternatives considered

- **FFmpeg** reads far more formats, but adds a large amount of C code that
  parses hostile input, and several MB per platform.
- **A streaming XML parser** (`quick-xml`) leaves entity handling and
  nesting to us.
- **A button inside the page** would follow it without measuring, but the
  page could detect, restyle, cover or remove it.
- **Recording what the page's player decodes** would also cover sites
  without a manifest, but only at playing speed, and it comes close to
  recording protected video.

## Consequences

- Sites that feed their player with a protocol of their own, such as
  YouTube, have no manifest and are not covered. The sheet says so.
- A video from another site that needs that site's cookies is refused by
  its server.
- The manifest readers must follow what real sites send.
- The Mac app can use the same core; it needs its own loading and repacking.
