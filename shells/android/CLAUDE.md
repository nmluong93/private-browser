# shells/android (Kotlin, Jetpack Compose, GeckoView) — not started

Read the root `CLAUDE.md` first.

- Gradle with version catalogs; modules: `app` (UI), `adapters` (port
  implementations), `core-bindings` (UniFFI-generated Kotlin).
- Adapters: `EnginePort` on GeckoView, `ShieldsTarget` via a built-in Gecko
  extension with request blocking, `SecureStore` on Android Keystore,
  `PlatformPort` on WorkManager.
- No browser logic in Kotlin. Composables render the core's snapshot and send
  `Command`s.
- Tests: JUnit for adapters (port conformance suites through the bindings),
  Espresso for critical flows. Every feature and bugfix is tested.

- UX: follow the "UX and UI rules" in the root `CLAUDE.md` and
  `docs/ux-ui.md`. Material 3 components and dynamic color where it fits;
  theme colors and dimensions from the design tokens; all text in
  `strings.xml`; enable Espresso `AccessibilityChecks` in UI tests.
