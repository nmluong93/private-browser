# 0030. Stronger ad blocking: more lists, pop-ups and procedural hiding

- Status: Accepted
- Date: 2026-12-30

## Context

The first Android app blocks with EasyList, EasyPrivacy and the EasyList
cookie list. Ads still get through in four ways:
- sites and phone ad networks those lists do not cover, Vietnamese sites
  among them;
- pop-ups: `adblock-rust` skips every `$popup` rule, and EasyList alone has
  about 2,700;
- rules that need more than a CSS selector ("the card that says
  Sponsored") were dropped;
- a page could show a hidden ad again with a stronger inline style, because
  the hiding stylesheet was part of the page.

## Decision

- **More lists in the app:** uBlock Origin's own lists (ads, privacy,
  badware, quick fixes, unbreak, cookies), AdGuard Mobile Ads and ABPVN
  (Vietnamese sites). All are pinned by revision and hash like the others.
  - `tools/lists/prepare.py` resolves uBlock's `!#if` and `!#include` lines
    at build time and drops what the app cannot use, so the phone does no
    extra work. It rewrites `denyallow=` as `to=`, which `adblock-rust`
    reads.
  - All of these are GPL 3.0. They ship as separate, unmodified-in-meaning
    data files with their license headers, named in Settings. **This should
    be reviewed before a public release.**
  - Peter Lowe's list would add the most ad servers, but its license is
    non-commercial, so it is not used.
- **Pop-ups are a request type.** `ResourceType::Popup` asks whether a page
  may open an address in a new tab. `$popup`, `$document` and `$all` rules
  go into a small engine of their own, rewritten to a type `adblock-rust`
  knows, so they never affect requests inside pages. A plain
  `||ads.example^` rule does not count: a link to an ad company's own site
  must open. The app says that it blocked a tab and offers to open it.
- **Procedural rules run in the content script.** The core parses and
  selects them and returns them as steps; `procedural.js` carries out a
  fixed set of steps and actions. `:style()` rules on a plain selector are
  CSS, so the core adds them to the stylesheet.
  - Runs are batched and use at most about a tenth of the page's time.
  - An element that no longer matches is shown again, since feeds reuse
    theirs. The page's root and body are never hidden or removed.
- **Stylesheets are inserted as the user's**, which wins over anything a
  page declares.
- **New dependencies:** `adblock-rust`'s `css-validation` feature, which
  reads these rules, adds `cssparser` and `selectors` (Mozilla's Servo,
  MPL-2.0) and their helpers. They parse filter lists only, never pages.

## Consequences

- Scriptlets (ADR 0012) are still not in the app, so ads built into a video
  stream, YouTube's above all, and some anti-adblock walls remain. uBlock's
  library is GPL code that runs in pages, which needs its own decision.
- Hiding still covers the top page only, not frames.
- Lists still change only with a new app version (ADR 0007).
- WebKit and Gecko's declarative rules still leave pop-ups out; a shell
  there can ask only a per-request matcher.
