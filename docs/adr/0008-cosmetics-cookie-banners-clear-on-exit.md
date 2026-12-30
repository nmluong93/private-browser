# 0008. Cosmetic filtering, cookie-banner lists and clear on exit

- Status: Accepted
- Date: 2026-12-28

## Context

Network blocking leaves empty ad slots and cannot remove cookie-consent
pop-ups that are part of the page. Users also want the browser to forget
everything when they close it (roadmap #28, #29, #30).

## Decision

- **Cosmetic filtering in the core.** The per-request matcher now also
  parses cosmetic rules (`RuleTypes::All`). It answers in two steps, the way
  `adblock-rust` intends:
  1. When a page starts, `page_cosmetics(page_url)` returns its site rules
     as a stylesheet.
  2. As the page adds elements, `generic_cosmetics(names)` returns the
     generic rules that match their class and id names.

  Declarative engines already get these rules as `css-display-none` content
  rules, so the core returns nothing for them. Site exceptions turn cosmetics
  off too. Names from the page are untrusted: at most 4,096 of each are
  used, each up to 256 bytes. A selector containing `{` or `}` is dropped so
  it cannot break out of its rule.
- **Scriptlets and procedural filters are not applied yet.** They need
  `adblock-rust`'s resource bundle and script injection with a reviewed
  allowlist. That is a separate ADR (now ADR 0012; procedural filters:
  ADR 0030).
- **Cookie banners are a list category.** Each list in a bundle carries a
  category byte: 0 for ads and trackers, 1 for cookie banners. The core
  compiles cookie-banner lists only while `PrivacyPolicy::hide_cookie_banners`
  is on, which is the default, because hiding a banner accepts nothing.
  Unknown categories are skipped, so a newer publisher can add some. When
  the setting changes, `rules_need_rebuild()` tells the shell to compile the
  saved bundle again. For that rebuild only, the same version is accepted,
  so the anti-rollback rule of ADR 0007 still holds.
- **Clear on exit.** `PrivacyPolicy::clear_on_exit` makes `Core::on_exit`
  burn: website data, tabs, closed tabs and pending history are gone. If
  the engine refuses the clear, the browser is still emptied without
  waking or loading any tab. Shells call `on_exit` only on real
  termination (quit on macOS, `applicationWillTerminate` on iOS, a
  finishing activity on Android), never on going to the background, so
  switching apps does not sign the user out of every site. The returned plan
  tells the shell to delete the saved session and clear history, even if
  the engine failed (`website_data_cleared: false`). Phones can kill an app
  without warning, so `Core::on_launch` burns again at start when the
  setting is on, and restores nothing.
- **`clear_on_exit` is off by default.** This is an exception to "defaults
  are the most private option" (CLAUDE.md, security rule 3). Turned on, it
  removes history, bookmark suggestions from history, and session restore
  on every exit, which makes the browser forget everything for everyone by
  default. Private tabs already give that per tab. The default stays the
  more useful one, the setting is offered plainly, and turning it **off**
  counts as weakening in `is_weaker_than`. This default was chosen during
  development and has not yet been reviewed by the project owner; it is
  revisited before release.

## Consequences

- Per-request engines keep cosmetic rules in memory, about a few MB for
  EasyList. With 20,000 site rules and 3,000 generic non-class rules (which
  `adblock-rust` returns for every page), `page_cosmetics` takes about
  0.65 ms, once per navigation and off the UI thread; about 0.27 ms of it is
  `adblock-rust` itself. `generic_cosmetics` takes about 43 µs for 250
  names. Each selector gets its own CSS rule, so one the engine cannot
  parse hides nothing but itself.
- The bundle layout gained a category byte per list. No bundle has been
  published yet, so no migration is needed.
- `on_launch` may clear website data at start. The engine does that
  asynchronously, so it adds no first-frame work in the core.
