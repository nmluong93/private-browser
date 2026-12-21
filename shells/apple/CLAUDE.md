# shells/apple (SwiftUI, iOS + macOS) — not started

Read the root `CLAUDE.md` first.

- One Xcode project with iOS and macOS targets sharing a Swift package for UI
  and adapters. Swift Package Manager only.
- Adapters implement the core's ports: `EnginePort` on WKWebView,
  `ShieldsTarget` with compiled `WKContentRuleList`s + user scripts,
  `SecureStore` on Keychain, `PlatformPort` on Foundation/BackgroundTasks.
- No browser logic in Swift. Views render the core's snapshot and send
  `Command`s. If you need a decision in Swift, it belongs in the core.
- Tests: XCTest for adapters (run the core's port conformance suites through
  the bindings), XCUITest for critical flows. Every feature and bugfix is tested.

- UX: follow the "UX and UI rules" in the root `CLAUDE.md` and
  `docs/ux-ui.md`. Use SF Symbols, system materials and Dynamic Type; asset
  catalog colors from the design tokens; `String(localized:)` for all text;
  run `XCUIApplication().performAccessibilityAudit()` in UI tests.
