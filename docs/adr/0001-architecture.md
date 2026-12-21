# 0001. Shared Rust core with native shells (ports and adapters)

- Status: Accepted
- Date: 2026-12-21

## Context

The browser must be lightweight, private by default, fast and ad free on iOS,
macOS and Android. Apple requires WebKit on iOS outside the EU. We do not
write a rendering engine.

## Decision

- **Engines:** WKWebView on iOS and macOS; GeckoView on Android.
- **Core:** one Rust workspace (`core/`) holds tabs, sessions, navigation,
  settings, privacy policy, content blocking and storage. Bindings to Swift and
  Kotlin are generated with UniFFI from `pb-api`.
- **Shells:** SwiftUI app with iOS and macOS targets (`shells/apple`); Kotlin
  and Jetpack Compose app (`shells/android`). Shells render state and forward
  user actions only.
- **Ports:** the core reaches the platform only through `EnginePort`,
  `ShieldsTarget`, `SecureStore` and `PlatformPort` (`pb-ports`). Every port
  has a conformance suite that each shell's adapter must pass in CI.
- **Capabilities:** engines report `EngineCapabilities`; the core selects
  strategies (e.g. per-request vs declarative blocking) from them and never
  checks the platform.
- **Data flow:** UI -> `Command` -> core state -> `Effect`s on the engine ->
  new state snapshot -> UI.
- **Blocking:** Brave's `adblock-rust` parses EasyList-compatible lists; one
  compiler module per engine rule format. Lists are Ed25519-signed bundles.
- **Storage:** SQLite via `rusqlite`, encrypted at rest, keys in the
  platform secure store.

Rejected for v1: Chromium fork on Android (build cost), Android System WebView
(weak privacy control), CEF on macOS (size, no sharing with iOS), Servo and
Ladybird (not ready). Cross-platform UI toolkits were rejected because
browser UX lives in native gestures and the web view must be native anyway.

## Consequences

- New platforms (Windows with WebView2, Linux with WebKitGTK) are a new shell
  implementing the four ports; the core is unchanged.
- The core is testable on any machine with plain `cargo test`.
- Two UI codebases (Swift, Kotlin) must be kept consistent; keeping logic in
  the core minimizes what they duplicate.
- WebKit platforms are limited to declarative blocking rules.
