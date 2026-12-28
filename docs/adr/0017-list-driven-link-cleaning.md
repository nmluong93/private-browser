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
  about 2 ms to build and 1.75 µs per address.
- **Addresses the core loads** (new tab, navigation, address bar) lose
  list parameters after the built-in cleaning, while
  `strip_tracking_params` is on and shields are on for the destination
  site. Turning shields off for a site turns the list rules off there,
  like the rest of the lists; the built-in list stays, since it is a
  privacy setting of its own.
- **Links and redirects** the engine starts: shells call
  `Core::clean_link(url, source_url)` from the main-frame navigation
  callback (WebKit `decidePolicyFor navigationAction`, GeckoView
  `onLoadRequest`). It applies the built-in list and the list rules. On
  `Some`, the shell cancels and loads the clean address in the same tab.
  It returns `None` unless a parameter was actually removed, so a
  differently spelled but equal address never causes a reload.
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
