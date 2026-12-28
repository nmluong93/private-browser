# 0012. Scriptlets from signed bundles

- Status: Accepted
- Date: 2026-12-28

## Context

Network and cosmetic rules cannot stop everything. Some sites detect
blocking and hide the page behind a wall; some trackers are inline scripts.
Filter lists answer this with *scriptlets*: a rule such as
`example.com##+js(set-constant, adsEnabled, false)` asks the browser to run
a small, named script with arguments in the page before its own scripts.
ADR 0008 left these out until script injection had its own review (roadmap
#28).

## Decision

- **Resources only from signed bundles.** The scripts are resources in
  `adblock-rust`'s JSON format, shipped as a new bundle category,
  `ListCategory::Resources` (byte 2). Apps from before this ADR skip the
  category, so old and new apps read the same bundles. The browser ships no
  resources and fetches none from anywhere else; no new request is made.
- **Rules pick, they do not write.** A `+js(...)` rule can only name a
  resource and pass it arguments. Only *function-style* resources are kept
  (content starting `function name(`): `adblock-rust` calls them with each
  argument as a JSON string literal. Template-style resources are dropped:
  they paste arguments into the script with escaping that misses `'` and
  backticks, so a rule could write its own code. A regression test tries
  such a breakout. The script content comes from the signed resource list.
- **No trusted scriptlets.** Resources named or aliased `trusted-*`
  (uBlock Origin's scriptlets that can set cookies or local storage),
  resources that ask for a permission, and resources that depend on a
  dropped one are removed when the list is read. Dependencies must name a
  resource by its canonical name, not an alias: `adblock-rust` detects
  dependency cycles by canonical name only, so an alias could make it
  recurse until the stack overflows. Function names are at most 128 bytes,
  since every call repeats them. Publishers do not need
  to mark them: `adblock-rust`'s own resource assembler sets no
  permission. Lists also get no permissions when parsed.
- **Bounded.** At most 1,024 resources, each at most 256 KiB of base64,
  in a resources list of at most 8 MiB. Names (and aliases and
  dependencies) are plain file names of at most 128 bytes. Redirect
  resources (images, empty files) are dropped until `$redirect` is
  supported. At most 20,000 scriptlet rules are kept, each line at most
  1 KiB. A function-style script for a page holds each resource it uses
  once plus one call per matching rule, so these bound its size to a few
  tens of MB even for a hostile list; a page whose script would be over
  1 MiB gets none, since half a script could break the page.
- **Decoding.** Checking a resource's form needs its content decoded, so
  `pb-shields` uses the `base64` crate directly. It is the version
  `adblock-rust` already pulls in, so it adds no code to the app.
- **One path for every engine.** `PageScripts` holds only the scriptlet
  lines of the selected lists (a few thousand rules, not the whole lists)
  and the resources. It is built with the bundle, on the background thread,
  for per-request and declarative engines alike, since WebKit content rules
  cannot express scriptlets. `Core::page_script(top_url, frame_url)`
  returns the script for a document: rules match the document's own URL,
  and shields being off follows the tab's top-level page, as for network
  blocking.
- **Shells inject at document start, in the page's world.** Gecko through
  the built-in extension's `document_start` content script, WebKit as a
  `WKUserScript` at document start, in every frame with that frame's URL.
  Private tabs get the same protection.

## Consequences

- A compromised list signing key could now run script in pages, not only
  block requests. Key handling (ADR 0007) already treats that key as
  critical; this raises the stakes, so the threat model lists it as T15.
- Resource licenses are the list publisher's concern: uBlock Origin's
  resources are GPL-3.0, so a publisher who ships them in a bundle must
  meet that license. The app's code contains none.
- `$redirect` (replacing a blocked script with a harmless one) needs the
  dropped redirect resources and a new `Decision` variant. That is a later
  change.
- Cost, measured: 2.5 µs to get a page's script with 2,000 scriptlet rules;
  2.9 ms added to compiling a bundle with EasyList-sized lists.
