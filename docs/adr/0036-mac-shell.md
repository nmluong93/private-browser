# 0036. The Mac shell

- Status: Accepted
- Date: 2026-12-30

## Context

The second real shell is macOS: Swift and SwiftUI on WKWebView (ADR 0001).
WebKit gives an app less control than GeckoView does, so some decisions of
the Android shell (ADR 0029) cannot be repeated.

## Decision

- **Blocking uses `WKContentRuleList`.** WebKit compiles the core's rules
  and blocks in its own process. It does not report what it blocked, so the
  shield shows on or off and no count.
  - The compiled rules stay on disk. A later launch uses them at once and
    checks the lists in the background. On the first launch pages wait until
    the rules are ready. If they cannot be prepared, pages load and the
    shield says that blocking is off.
  - The core hands over two lists, element hiding and network rules. WebKit
    allows 150,000 rules in one list; the shipped lists together have more,
    and nothing would have been blocked.
  - Turning shields off for a site changes the rules, so WebKit compiles
    them again before the page reloads. The compiled file names those sites,
    as WebKit's own cookie files do. Old files are deleted.
- **The app makes no request of its own.** WebKit's fraud warning is off,
  because it sends parts of addresses to Google or Apple. Link previews are
  off, because they load a page the user did not open. The menu item that
  searches in Safari is hidden.
- **HTTPS-only is enforced in the adapter**, as on Android. A second rule
  list upgrades what a secure page loads.
- **The address bar shows a page's own address.** `WKWebView.url` already
  changes when a load starts, so the shell takes an address only when WebKit
  commits a page, or when it stays within the page's origin while no load is
  waiting. Permissions use the same address.
- **Third-party cookies are always blocked** by WebKit. There is no public
  way to allow them, so the setting is not shown.
- **Global Privacy Control** goes out as a header on loads the core starts
  and as `navigator.globalPrivacyControl` in every page. WebKit offers no way
  to add the header to other requests.
- **Not in this version**, and not shown as settings: blocked pop-up tabs
  and hiding rules that need a content script (ADR 0030); the core's
  fingerprinting protection (ADR 0009), which needs a script in the page's
  world; location, which WKWebView refuses on macOS; notifications; muting a
  tab, for which WebKit has no public API; and a count of matches in find in
  page.
- **New windows open as separate tabs**, without `window.opener`, as on
  Android. Some sign-in pop-ups will not work.
- **The app runs in the macOS sandbox** with only network, Downloads, chosen
  files, camera, microphone and printing. macOS still asks the user before
  the camera and microphone work.
- **No Xcode project yet.** A Swift package and `scripts/build-mac-app.sh`
  make the app, so a build needs no project file that only Xcode can edit.
  An iOS target will need a project.
- **English text is the key** for translation (`String(localized:)`).
- **Signing.** Without a Developer ID the app is signed ad hoc. macOS then
  asks before the first start, and asks for the Keychain again after each
  update, because it cannot tell that both versions come from us. A public
  release needs a Developer ID and notarization.
- **Dangerous sites are refused before WebKit asks for them** (ADR 0032):
  main pages, frames and downloads, redirects included.
- **Other apps open only after a question**, since a page can click its own
  links. A page that got a no may not ask again.
- **Only the page's own origin may ask for the camera and microphone.** The
  question names the page, so a frame from another origin is refused.
- **Site passwords live in memory here, not in WebKit**, which would keep them
  through a Burn.

There are no new dependencies.

## Alternatives considered

- **Gecko on macOS.** It has no supported way to be embedded there.
- **`WKURLSchemeHandler` or a local proxy**, to ask the core per request.
  WebKit does not allow the first for `https`, and the second would have to
  break encryption.

## Consequences

- The app is small, and macOS updates bring WebKit's security fixes.
- Protection differs from Android in the ways listed above. The start page
  and settings must not promise more than this shell does.
