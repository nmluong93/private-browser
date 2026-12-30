# 0034. Ads that cover the page, and taps turned against the user

- Status: Accepted
- Date: 2026-12-31

## Context

Filter lists know ads by address (ADR 0030). Many pages, streaming and comic
sites above all, show an ad window of their own when they open. When its
picture is blocked an empty window stays. Its close button is part of the
ad's link, or a script opens the ad's site on any tap. Such sites change ad
servers faster than lists do.

## Decision

- **Look at what happens, not at addresses.** The core decides in
  `pb-shields::hijack`; the extension only describes.
- **Windows over the page.** `overlays.js` looks at what lies over the
  middle and the bottom of the page and describes it: letters, fields,
  buttons, pictures and their links, and what was blocked. The core hides it
  when it holds nothing to read or use and
  - something in it was blocked or did not load, or
  - it is an invisible link to another site, or
  - all its pictures lead to another site and no tap came just before it.

  Bars at the top are left alone: they are menus. The page may scroll again,
  the shade behind the window goes too, and a window that later holds
  something else is shown again.
- **Taps.** `taps.js` reports each tap before the page's scripts see it: the
  link it was on, and whether it was on a close button.
  - *New tabs:* a page may open its own site, or the site of the link that
    was tapped. Anything else is refused.
  - *Close buttons* never open a tab or lead to another site. When one is
    inside the ad's link, the link is not followed and the window is hidden.
  - *Going elsewhere in the same tab* stays allowed, as sign-in and checkout
    need it, unless the tap closed something or the page already tried a new
    tab with it.
- **Nothing is final.** The app says what it stopped and offers "Open
  anyway". Turning shields off for a site turns all of this off, and so does
  a list's `$generichide` for the windows.

## Consequences

- A "Share" button that opens another site from a script needs one more tap.
- A site's own promotion that is only a picture linking to another site is
  hidden like an ad.
- Ad windows inside frames, in closed shadow trees, or with much text stay;
  their close buttons and taps are still guarded.
- The descriptions and taps stay in memory on the device. A tab keeps only
  its last tap, until the next page.
- Declarative engines (WebKit) need their own way to report taps.
