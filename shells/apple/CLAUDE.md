# shells/apple (SwiftUI on WebKit) — macOS first, iOS later

Read the root `CLAUDE.md` first. Decisions and known gaps: ADR 0031.

- A Swift package: `Adapters` (port implementations), `PrivateBrowser` (the
  app) and `CoreBindings` (UniFFI-generated, in `Generated/`, never edited).
  iOS will need an Xcode project that shares them. Swift Package Manager only.
- Adapters: `EnginePort` on WKWebView, `ShieldsTarget` with compiled
  `WKContentRuleList`s, `SecureStore` on Keychain, `PlatformPort`.
- No browser logic in Swift. Views render the core's snapshot and send
  `Command`s. If you need a decision in Swift, it belongs in the core.
- Tests: XCTest on the real WebKit (port conformance and critical flows, with
  a local web site). Every feature and bugfix is tested.
- UX: follow the "UX and UI rules" in the root `CLAUDE.md` and
  `docs/ux-ui.md`. SF Symbols, system materials, sizes and colors from
  `UI/Theme.swift`, all text localizable with English as the key.

## Build

Needs a Mac with Xcode 26 and Rust.

```sh
scripts/build-mac-app.sh /tmp/mac        # the app and a zip
scripts/build-apple-core.sh              # only the core, before `swift test`
cd shells/apple && PB_FILTER_LISTS=/tmp/lists swift test
```

- `WKWebView.url` changes when a load starts. Report `urlChanged` only from
  `didCommit` or for a step within the page's origin; the address bar and
  permissions depend on it.
- WebKit and the core are called on the main thread only; compiling rules and
  storage run elsewhere. Engine callbacks may arrive inside a core call:
  report them with `handleEngineEvent` and touch the core again only later.
