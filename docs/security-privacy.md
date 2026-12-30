# Security and privacy checklist

The rules in `CLAUDE.md` are the summary. This is the checklist the
`code-reviewer` agent applies **first, on every PR**, and human reviewers
apply to every change. Security and privacy is the highest review priority.

## Data flows

- [ ] The change adds no outgoing request, or the request is one of: a page
      load the user started, a signed filter-list update, an opt-in update
      check. Anything else has an ADR and is listed in the published
      "requests the browser makes" document
      ([`network-requests.md`](network-requests.md)).
- [ ] Requests made by the browser itself carry no user or device identifier,
      no cookies, and a generic User-Agent.
- [ ] No new third-party SDK, analytics, ads, attribution or crash-reporting
      library.

## Logging and errors

- [ ] No URL, hostname, query, page title, page content, search term, cookie,
      form value, file path inside user data, or identifier is logged, put in
      an error message, a panic message, or a `Debug` impl that may be logged.
- [ ] Error enums carry kinds/codes. `PortError::Platform(String)` holds a
      short fixed reason, never user data.

## Defaults and settings

- [ ] Every `PrivacyPolicy` default stays the most private option (enforced by
      `defaults_are_the_most_private_choice`).
- [ ] A new setting that reduces privacy is off by default, explained in the
      UI, and covered by an ADR.

## Private tabs and data at rest

- [ ] Private tabs use non-persistent engine data stores (`open_tab(.., true)`).
- [ ] Nothing from a private tab reaches disk: history, bookmarks suggestions,
      session restore, cache, thumbnails, logs, crash data.
- [ ] Persistent user data (history, bookmarks) is encrypted at rest with keys
      from `SecureStore` (ADR 0006). "Burn" deletes website data, tabs and
      history; "Erase all data" (`DataStore::erase`) also deletes the key,
      then the files.

## Untrusted input

- [ ] URLs go through `pb_privacy::prepare_navigation` (http/https only,
      HTTPS upgrade, tracking-parameter stripping) before reaching state or
      the engine.
- [ ] Parsers of filter lists, URLs and engine messages bound input size and
      recursion and return errors instead of panicking.
- [ ] No `unwrap`/`expect`/indexing that can panic on external input.
- [ ] Engine callbacks (navigation events, script messages) are validated;
      injected scripts never expose core functions to page JavaScript without
      origin checks.

## Integrity and secrets

- [ ] Filter-list bundles are rejected unless the Ed25519 signature verifies
      against a public key compiled into the app; failed updates roll back to
      the last good bundle.
- [ ] No secrets, private keys, tokens, `.env`, keystores or provisioning
      profiles committed (see `.gitignore`).
- [ ] Crypto comes from vetted crates chosen in an ADR; no custom primitives.

## Dependencies and platform

- [ ] New dependencies are justified in the PR, pinned, and the lockfile is
      committed. Networking/crypto/parser dependencies have an ADR.
- [ ] OS permissions are requested only when the feature is used.
- [ ] No `unsafe` in the core; FFI only through UniFFI-generated code in `pb-ffi`.

## Origin and identity

- [ ] Permission, shields-exception, cookie, storage and script-message
      decisions use the origin of the committed document (or frame) that made
      the request, as reported by the engine, never the tab's pending, typed
      or last-requested URL.
- [ ] A page cannot change the state a decision is keyed on between asking
      and the decision (for example by starting a navigation first).
- [ ] Remembered decisions ("always allow") are scoped to exact origin
      (scheme, host, port) and never apply in private tabs after they close.

## Address bar and UI spoofing

- [ ] The address bar, tab title, security indicator and permission prompts
      show the committed origin only.
- [ ] Navigations started by the page are not shown until they commit; a
      failed, stalled, cancelled or interrupted load reverts to the real
      origin, including after interstitials such as "no secure version".
- [ ] Non-default ports, punycode/IDN hosts and lookalike characters are
      shown faithfully; the registrable domain is visually clear.
- [ ] Full-screen, dialogs, overlays and very long or crafted titles cannot
      cover or imitate browser chrome.

## Platform leaks

- [ ] Backup and device-to-device transfer exclude every app storage area
      (files, databases, shared prefs, engine profile), not just a top folder.
- [ ] Text fields in private tabs (address, search, find in page) use the
      platform's standard no-learning / no-personalization flags.
- [ ] Private tabs are excluded from screenshots, recent-apps previews,
      clipboard history and share-sheet suggestions where the OS allows.
- [ ] Links to other apps (tel:, mailto:, sms:, intent:, app links) ask
      before leaving the browser, always in private tabs.
- [ ] No exported components, deep links or file providers beyond what a
      feature needs; engine settings keep file access and JS bridges off.

## Build and supply chain

- [ ] CI actions are pinned to a full commit SHA, above all those that get
      secrets.
- [ ] Dependency and tool downloads (Gradle distribution, libraries, Rust
      crates) are pinned with checksums or lockfiles.
- [ ] `main` is protected: changes go in only through PRs with passing checks.
- [ ] Release signing keys and passwords never live in the repo or project
      files; test keys are clearly separate.

## Tests

- [ ] Each privacy or security fix has a regression test that reproduces the
      leak or bypass and fails without the fix.
- [ ] New privacy behavior is tested at the unit level and end to end through
      `pb-api` with fake ports.
