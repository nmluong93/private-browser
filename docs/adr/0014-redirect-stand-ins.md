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
  rewrites redirect rules to what they mean for blocking:
  - `redirect=` rules and their `rewrite=abp-resource:` alias (used by
    EasyList) lose the option and stay block rules, `$important` ones
    included (they are repeated after the exceptions like any other);
  - `redirect-rule=` block rules are dropped (they never block alone),
    unless `important`;
  - redirect exceptions of any kind lose the option and stay exceptions,
    as `adblock-rust` also treats them as network exceptions;
  - `badfilter` is resolved before the rewrite, across all lists and by
    `adblock-rust`'s own rule ids (a fix
    list usually disables another list's rule): a `badfilter` for a
    redirect rule disables exactly that rule, resource included, and a
    plain `badfilter` whose target matches a rewritten redirect rule
    disables only the plain rules, as it does per request.
  The property test that checks the per-request matcher and WebKit rules
  block the same requests now generates all of these, split over two
  lists (20,000 cases run once locally; 256 in CI), and the browsing
  simulation has a redirect rule.

## Consequences

- Fewer broken pages on Android and Windows, with the same blocking.
- iOS and macOS now block trackers whose rules carried `redirect=`
  (a regression test and the simulation cover it), but still cannot serve
  stand-ins: WebKit content rules have no redirect action.
- `Decision` is no longer `Copy`, and it gains a variant: breaking for
  exhaustive matches (pre-1.0). `adblock-rust` builds the `data:` URL
  (a copy of the resource, base64) for every request that matches a
  redirect rule, before it knows whether the request is blocked: also for
  `redirect-rule=` matches that end up allowed, excepted requests, and
  `should_block` callers, which discard it. Requests that match no
  redirect rule allocate nothing new: `matcher_decide_8_requests` is
  unchanged (10.98 µs before, 11.05 µs after). A new benchmark,
  `matcher_decide_3_redirect_matches`, covers a redirected, an excepted
  and a `redirect-rule`-only request: 5.8 µs for the three (budget
  18 µs).
- A stand-in runs in the page like the script it replaces, so a bad
  resource list could run its own script there. That is the same trust
  as scriptlets: only the signed bundle can supply one, and its content
  cannot be changed by a rule. The same holds for `text/html` stand-ins
  (served to blocked frames): nothing but the bundle signature guards
  their content, so the list pipeline reviews them like scriptlets.
