# 0017. Link cleaning from filter lists (`$removeparam`)

- Status: Accepted
- Date: 2026-12-28

## Context

The core strips a built-in list of tracking parameters (`utm_*`, `fbclid`,
`gclid` and others) from every address it loads (`pb_privacy::clean_url`).
Filter lists such as AdGuard URL Tracking and uBlock filters know many
more, often scoped to one site, as `$removeparam=` rules. Until now these
rules did nothing:
- the WebKit converter drops them, because content rules cannot rewrite a
  URL;
- the per-request matcher ignored `rewritten_url`.

Links the user follows inside a page never passed through the core at
all, so even the built-in list did not apply to them.

## Decision

- **A small engine of its own.** `pb_shields::ParamRules` parses only the
  bundle's `$removeparam` lines (and their `badfilter` lines), at most
  10,000, into an `adblock-rust` engine. It is built next to the
  scriptlets in `compile_bundle`, for every blocking strategy. It costs
  about 2 ms to build and 3 µs per address (rules and both exception
  engines).
- **Addresses the core loads** (new tab, navigation, address bar) lose
  list parameters after the built-in cleaning, while
  `strip_tracking_params` is on and shields are on for the destination
  site. Turning shields off for a site turns the list rules off there,
  like the rest of the lists; the built-in list stays, since it is a
  privacy setting of its own.
- **Exceptions.** `adblock-rust` refuses `@@...$removeparam=x` and
  never consults exceptions when removing parameters, so exceptions get
  engines of their own:
  - `@@...$removeparam=x` keeps `x` where it applies;
  - a bare `@@...$removeparam` leaves the whole address alone there.

  These are the sites (often sign-in or payment) that list authors
  exempt to avoid breakage. Rules, their `badfilter` lines and
  exceptions each have their own 10,000-line bound, so one kind cannot
  push out another. Only the query changes, never a `?` inside the
  fragment (hash-routed apps).
- **Links and redirects** the engine starts: shells call
  `Core::clean_link(tab, url, source_url)` from the main-frame
  navigation callback (WebKit `decidePolicyFor navigationAction`,
  GeckoView `onLoadRequest`). This covers GET loads only, never form
  submissions (the body would be lost), back/forward or reload. It
  applies the built-in list and the list rules. On `Some`, the shell
  cancels and dispatches `Navigate` with the clean address in the same
  tab. It returns `None` unless a parameter was actually removed, so a
  differently spelled but equal address never causes a reload. A site
  that answers the clean address by redirecting back to one with the
  parameters (even a fresh value each time) is let through: until that
  load finishes or fails, or the tab navigates elsewhere, the core
  remembers the clean address it sent the tab to (one per tab, at most
  16 tabs, in memory, dropped on close and Burn) and does not clean
  towards it again. A page that sends itself to a tracked form of its own
  address (`clean == source_url`) is let through as well. Shells must not
  report the navigation they cancelled as `LoadFinished` or `LoadFailed`,
  which would end the wait early. So cleaning never loops, and a later
  tap on the same link is cleaned again. Links over `MAX_URL_BYTES` are left alone.
- Only `http(s)` addresses up to `MAX_URL_BYTES` are cleaned. A longer
  one is left whole rather than cut. Rules only remove parameters; they
  cannot add, change or redirect, and only a signed bundle can supply
  them.

## Alternatives considered

- **Use the per-request matcher's `rewritten_url`.** That works only on
  per-request engines, and it is computed for every subresource request.
- **Add the list parameters to the built-in list.** Site-scoped rules
  and list updates would be lost.

## Consequences

- The same link cleaning on iOS, macOS and Android, and it follows list
  updates.
- A `$removeparam` rule that breaks a site is fixed the way any list rule
  is: shields off for the site, or a list update.
- Subresource requests (XHR, frames) keep their parameters for now; only
  main-frame addresses are cleaned.
