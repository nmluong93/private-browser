# 0003. Content blocking with adblock-rust

- Status: Accepted
- Date: 2026-12-21

## Context

Shields must parse EasyList-style filter lists (untrusted input, megabytes
of text) and either answer per request (GeckoView extension, WebView2) or
compile to WebKit content-rule JSON (iOS, macOS). Writing a filter parser
and matcher ourselves would take months and miss years of edge cases the
list syntax has accumulated.

## Decision

- Use Brave's [`adblock`](https://crates.io/crates/adblock) crate
  (adblock-rust), pinned to `=0.13.11`, MPL-2.0, in `pb-shields` only.
  It is used in production by Brave on every platform, including its
  conversion to WebKit content-blocker JSON.
- Features: `embedded-domain-resolver`, `full-regex-handling`,
  `content-blocking`. `single-thread` is off so `Matcher` is
  `Send + Sync` for the FFI layer. Cosmetic CSS validation and the
  scriptlet resource assembler are off until cosmetic filtering (#28).
- Untrusted input is bounded before it reaches the crate: at most
  16 lists of 8 MiB each; URLs are matched on their first 32 KiB, so
  padding a URL cannot evade a rule. Lists will
  only come from signed bundles (feature #27); until then they are
  supplied by the shell.
- `pb-shields` exposes its own types (`FilterList`, `RequestInfo`,
  `Decision`, `Compiled`); no `adblock` type crosses the crate boundary,
  so the engine can be replaced without touching shells.
- Compiling is done by the shell off the UI thread with
  `pb_shields::compile`; `Core::install_rules` only swaps the result in.
- Engines that ask per request get the full filter syntax. WebKit gets
  what content-rule JSON can express: `adblock-rust` drops the rest. WebKit
  has no `$important`, so the compiler repeats important block rules after
  all exceptions, which gives the same result. A property test checks that
  both paths block the same requests for the supported syntax.
- `SharedMatcher` is the handle a network thread keeps: rule updates are
  swapped in behind a read-write lock, so every handle sees new rules and
  requests on many threads never wait on each other.
- Test support: `pb-ports`' `fakes` feature (test builds only, never
  shipped) depends on `regex` and `serde_json` for `SimulatedWebKitTarget`,
  which applies WebKit's rule semantics and rejects regex features WebKit
  lacks.
- The matcher parses network rules only, which keeps its memory small.
  WebKit output is deterministic so shells can skip WebKit's own
  expensive compile step when nothing changed.

## Consequences

- Full filter syntax support on per-request engines and Brave's proven
  WebKit conversion on Apple platforms.
- New transitive dependencies (`regex`, `serde_json`, `flatbuffers`,
  `idna`, `addr` with the public suffix list); security advisories in
  them affect us and are tracked by `cargo-audit` once added to CI.
- `adblock-rust`'s `Request::new` copies the URL, so the match path makes
  a few small allocations that our code cannot remove without a
  lower-level API upstream. Measured cost: about 1.8 µs per request, all allocations included
  (`cargo bench -p pb-shields`), well under the 0.1 ms budget.
- Upgrades are deliberate: the version is pinned and each upgrade reruns
  the property tests that check matcher and WebKit output agree.
