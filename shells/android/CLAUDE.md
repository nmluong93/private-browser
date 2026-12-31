# shells/android (Kotlin, Jetpack Compose, GeckoView)

Read the root `CLAUDE.md` first.

- Gradle with version catalogs; modules: `app` (UI), `adapters` (port
  implementations), `core-bindings` (UniFFI-generated Kotlin).
- Adapters: `EnginePort` on GeckoView, `ShieldsTarget` via a built-in Gecko
  extension that asks the core per request, `SecureStore` on Android
  Keystore, `PlatformPort`. See ADR 0029.
- No browser logic in Kotlin. Composables render the core's snapshot and send
  `Command`s.
- Tests: `testDebugUnitTest` (pure logic), `node --test tests/*.test.js`
  (extension), and `app/src/androidTest` on an emulator in CI (port
  conformance and critical flows). Every feature and bugfix is tested.

- `TracesTest` searches the app's files for what a page left behind. A new
  way to store something belongs in its test page. A test that opens a real
  site must list the host in `android.yml`.

- UX: follow the "UX and UI rules" in the root `CLAUDE.md` and
  `docs/ux-ui.md`. Material 3 components and dynamic color where it fits;
  theme colors and dimensions from the design tokens; all text in
  `strings.xml`; enable Compose accessibility checks in UI tests.

## Build

Needs JDK 21, the Android SDK with the NDK named in
`gradle/libs.versions.toml`, and Rust. The build compiles the core, makes
its Kotlin bindings and downloads the pinned filter lists.

```sh
./gradlew :app:assembleDebug                     # phone (arm64)
./gradlew :app:assembleDebug -Ppb.abis=x86_64    # emulator
./gradlew testDebugUnitTest :app:lintDebug
../../scripts/android-device-tests.sh            # on a running emulator
```

- After changing a dependency, refresh its checksums and review the diff:
  `./gradlew --write-verification-metadata sha256 testDebugUnitTest
  :app:lintDebug :app:assembleDebug :app:assembleRelease
  :app:assembleDebugAndroidTest`. For AGP, also keep the `aapt2` entries for
  macOS and Windows.
- `buildCore` is cached: declare everything that can change its result as an
  input in `core-bindings/build.gradle.kts`. The core must not read its
  tests, benches or `.md` files when it is built for the app.
- `UrlChanged` is only for the page on screen; a load that a page starts is
  `LoadingUrl` or `NavigateFromPage`. The address bar depends on it.
- GeckoView and the core are called on the main thread only; compiling
  rules, matching requests and storage run on their own threads.
- Engine callbacks may arrive inside a core call: report them with
  `handleEngineEvent` and touch the core again only from a later message.
- Ask `GeckoEngine.refuses` before any new way to load a page (ADR 0032).
  `https://dangerous-site.test/` always shows the warning.
- Never rename `android.yml` or lower its version-code offset: phones refuse
  an older version code (ADR 0033).
- GeckoView drops a JSON object sent as an answer to the extension without
  an error, and the page then waits forever: answer with JSON text.
- Video downloads (ADR 0031): ask `FoundVideo.request` about every address and
  redirect; never let Gecko follow one.
- Release builds are shrunk because that also removes GeckoView's log of page
  addresses (`app/proguard-rules.pro`, `scripts/check-android-log.sh`).
