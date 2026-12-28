# 0014. Redirect stand-ins from signed bundles

- Status: Accepted
- Date: 2026-12-28

## Context

Some pages wait for a tracker's script or pixel before they work: a
"buy" button that calls `ga()`, a video player that needs an ad SDK to
answer. Blocking the request breaks the page. Filter lists handle this
with `$redirect=` rules: block the request and answer it with a harmless
stand-in, such as an empty script, a 1x1 GIF or silent media
(`||google-analytics.com/analytics.js$script,redirect=google-analytics_analytics.js`).

Two problems before this ADR:
- the core had no way to answer with a stand-in;
- the WebKit compiler silently dropped every rule with a `redirect=`
  option (`adblock-rust`'s content-blocking converter skips them), so on
  iOS and macOS those trackers were not blocked at all.

## Decision

- **Stand-ins come only from the signed bundle.** They are resources in
  the same `ListCategory::Resources` lists as scriptlets (ADR 0012). The
  browser ships none and fetches none; no new request is made. The
  resource list is checked the same way (sizes, counts, plain names).
- **Only plain content types are kept** (`Redirects::parse`): script,
  style, text, JSON, XML, HTML, GIF, PNG, MP3, MP4. Not kept: script
  helpers, templates, unknown types, and anything that needs a permission
  or is named or aliased `trusted-*`. A rule can only name a resource; the
  content is fixed by the signed list.
- **A stand-in is served only for a blocked request.** `Decision` gains
  `Redirect(data_url)`. The matcher returns it only when the request is
  blocked anyway and a kept resource answers it; otherwise the request is
  plainly blocked. `redirect-rule=` (redirect only if something else
  blocks) is honoured the same way, an `@@` exception still allows, and
  sites with shields off allow everything. `Decision::blocks()` is true
  for both. `RequestMatcher::should_block` keeps working for shells that
  only cancel.
- **Per-request engines only.** The core builds the matcher with the
  bundle's stand-ins (`Matcher::with_redirects`) when the strategy is
  per-request. Engines get a `data:` URL (MIME type and base64 body) to
  serve as the response; one that cannot serve it cancels the request.
- **Declarative engines block.** Before conversion the WebKit compiler
  removes the `redirect=` option from block rules, so they stay block
  rules. It drops `redirect-rule=` lines (they never block on their own)
  and redirect exceptions (`@@...$redirect=`, which only cancel the
  stand-in). The browsing simulation now has a redirect rule, so the
  engines are checked to agree on it.

## Consequences

- Fewer broken pages on Android and Windows, with the same blocking.
- iOS and macOS now block trackers whose rules carried `redirect=`
  (a regression test and the simulation cover it), but still cannot serve
  stand-ins: WebKit content rules have no redirect action.
- `Decision` is no longer `Copy`, and it gains a variant: breaking for
  exhaustive matches (pre-1.0). A redirect allocates its `data:` URL in
  `adblock-rust` when it is served. Requests that are allowed or plainly
  blocked allocate nothing new; `matcher_decide_8_requests` is unchanged
  (10.98 µs before, 11.05 µs after).
- A stand-in runs in the page like the script it replaces, so a bad
  resource list could run its own script there. That is the same trust
  as scriptlets: only the signed bundle can supply one, and its content
  cannot be changed by a rule.
