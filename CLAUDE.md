# Private Browser

A lightweight, privacy-first, ad-free browser for **iOS, macOS and Android**.
One shared Rust "privacy core" holds all browser logic; each platform is a thin
native "shell" (SwiftUI on WebKit for Apple, Kotlin/Compose on GeckoView for
Android). See `docs/adr/0001-architecture.md` for the full rationale.

## Repository layout

```
core/                 Rust workspace (all shared logic lives here)
  api/                public Rust facade over the domain crates, semver-versioned
  ffi/                UniFFI bindings for Swift and Kotlin (thin layer over pb-api)
  state/              tabs, sessions, navigation, settings (command -> state reducer)
  shields/            ad/tracker filtering, list updates, one compiler per rule format
  privacy/            cookie, HTTPS-only, GPC and link-cleaning policy
  media/              video downloads: finding videos, HLS/DASH manifests
  data/               encrypted history, bookmarks and suggestions (SQLite)
  ports/              port traits, capabilities, fakes, conformance tests
shells/
  apple/              SwiftUI app on WebKit: macOS (first version), iOS later
  android/            Kotlin app on GeckoView (first version)
tools/                list builder, performance harness (not started)
docs/adr/             architecture decision records
scripts/              CI and developer scripts
.claude/              Claude Code agents, commands and settings
```

Crates are named `pb-<dir>` (e.g. `core/privacy` is `pb-privacy`).

## Architecture rules (non-negotiable)

These come from the agreed plan. The reviewer agent enforces them.

1. **One-way dependencies.** Shells depend on the core. The core never depends
   on WebKit, Gecko, Swift, Kotlin or any OS API. Shells never talk to each other.
2. **Logic lives in the core.** Tabs, sessions, navigation, settings, blocking
   decisions and storage are Rust. Shells only render state and forward actions.
3. **Unidirectional data flow.** UI sends a `Command`; the core updates state and
   returns a new snapshot; UI redraws from the snapshot. No state duplicated in UI.
4. **Ports are the only door to the platform.** Every core -> OS/engine call goes
   through a trait in `pb-ports` (`EnginePort`, `ShieldsTarget`, `SecureStore`,
   `PlatformPort`). Each port has a written contract in its doc comment.
5. **Capabilities, not platform checks.** Never branch on "is this iOS". Branch on
   `EngineCapabilities` reported by the engine.
6. **Versioned boundary.** `pb-api` follows semver. Breaking changes need a major
   bump and a migration note in `core/api/CHANGELOG.md`.

### Crate dependency graph (allowed edges only)

```
pb-ffi -> pb-api
pb-api -> pb-state, pb-shields, pb-privacy, pb-data, pb-media, pb-ports
pb-state -> pb-ports
pb-shields -> pb-ports
pb-data -> pb-ports
pb-privacy -> (none of ours)
pb-media -> (none of ours)
pb-ports -> (none of ours)
```

A new edge between our crates needs an ADR and an update to
`scripts/check_architecture.py`, which CI runs. Domain crates must not depend on
`pb-api`. No cycles.

## Security and privacy rules (non-negotiable)

This is a privacy product: a privacy regression is a release blocker, like a
crash. **Security and privacy outrank every other rule in this file**
(performance, UX, token budget): when they conflict, security and privacy
win, and the `code-reviewer` agent checks them first on every change. Full checklist with examples: `docs/security-privacy.md` (read it
before touching networking, storage, filter lists, FFI or anything in
`pb-privacy`).

1. **No data leaves the device except what the user asked for.** The browser
   itself may only make: page loads the user started, signed filter-list
   updates, and (opt-in) update checks. Any new outgoing request needs an ADR.
   No telemetry, analytics, crash reporting, or third-party SDKs by default.
2. **Never log or persist sensitive data.** No URLs, hostnames, page content,
   search terms, cookies, form data or tab titles in logs, errors, panics,
   metrics or crash reports. Error types carry codes, not user data.
3. **Private by default.** Defaults in `PrivacyPolicy` are always the most
   private option. Weakening a default, or adding a setting that weakens
   privacy, needs an ADR and the user's opt-in.
4. **Private tabs leave no trace.** Nothing from a private tab is written to
   disk (history, cache, cookies, session restore, thumbnails, logs).
5. **Treat all web and network input as hostile.** URLs, filter lists, page
   messages and engine callbacks are untrusted: parse with strict types,
   bound sizes, never `unwrap` on them. Navigation only allows `http(s)`
   (`pb_privacy::prepare_navigation`); never pass a raw user string to the engine.
6. **Verify before trusting.** Filter-list bundles and updates are rejected
   unless their Ed25519 signature verifies; a bad update rolls back.
7. **Secrets stay in the platform secure store.** Keys only via `SecureStore`;
   never hard-code, log or commit keys, tokens or signing material. Data at
   rest (history, bookmarks) is encrypted.
8. **Memory safety.** `unsafe` is forbidden in the core. FFI goes only through
   UniFFI-generated code in `pb-ffi`; its hand-written modules still
   `#![forbid(unsafe_code)]` (ADR 0005).
9. **Minimal, vetted dependencies.** Every new crate, Swift package or Gradle
   dependency is justified in the PR; anything doing networking, crypto, or
   parsing untrusted input needs an ADR. Pin versions; commit lockfiles. No
   ads, tracking or analytics libraries, ever.
10. **Least privilege on platforms.** Request only the OS permissions a feature
    needs, when it needs them; no background network or location use the user
    did not enable.
11. **Use vetted crypto only.** No hand-rolled cryptography; use well-reviewed
    crates (e.g. `ring`, `ed25519-dalek`) chosen in an ADR.
12. **Security fixes are tested like bugs**: a regression test that reproduces
    the leak or bypass first, then the fix.

## Performance and memory rules (non-negotiable)

Speed and a small footprint are core product goals, not polish. Treat a
budget regression like a bug. Budgets and the full checklist:
`docs/performance.md` (read it before touching hot paths, startup, tabs,
storage, filter lists or FFI).

1. **Measure, don't guess.** Hot paths (request matching, URL preparation,
   rule compilation, state snapshots) get a benchmark in the crate's
   `benches/`; a PR that changes one reports before/after numbers. A
   regression over 10% needs a justification in the PR.
2. **Nothing heavy at launch.** Startup only restores what the first frame
   needs: tabs as placeholders, only the visible tab loaded. Rule compilation,
   list updates, storage migrations and cleanup run in the background, off
   the main/UI thread, and their results are cached.
3. **Never block the UI thread.** Core calls made from the UI must be
   O(small) and non-blocking; anything that may take more than ~1 ms (I/O,
   parsing, compiling) runs on a background task and reports back via state.
4. **Allocate deliberately.** Avoid needless `clone`, `to_string`, `format!`
   and `Vec` growth on hot paths; borrow (`&str`, slices, `Cow`) where possible;
   pre-size collections; no per-request allocation in matchers. Prefer
   compact representations (ids, interned strings, bitsets) over repeated
   `String`s.
5. **Bounded memory.** Every cache, queue, history list and buffer has a size
   or count limit and an eviction policy. Background tabs are discardable
   under memory pressure (keep a snapshot, drop the engine view). Nothing
   grows without bound with browsing time.
6. **Cheap snapshots.** State shared with the UI is structurally cheap to copy
   (`Arc`, small structs); don't deep-clone large data per frame or per event.
   Send diffs or ids across FFI, not whole collections, when data is large.
7. **Right complexity.** No O(n^2) over tabs, rules or history; use indexed
   lookups (hash maps, tries, sorted vectors) for anything per-request or
   per-keystroke.
8. **Lean dependencies and binary.** No async runtime, heavy framework or
   large crate unless an ADR justifies it; check binary size impact of every
   new dependency. Release builds use LTO and size optimization (see
   `core/Cargo.toml`).
9. **Battery and network thrift.** No timers or polling; nothing wakes the
   device more than once a day. Background work is batched and respects
   low-power and metered-network modes.
10. **Shells stay thin.** No per-frame work, no heavy view hierarchies, lazy
    lists for tabs/history, images downsampled to display size, observers
    removed when views go away (no leaks).

## UX and UI rules (non-negotiable)

The browser should feel fast, calm and trustworthy. Full checklist:
`docs/ux-ui.md` (read it before any UI work in `shells/` or any core change
that changes what the user sees).

1. **Native first.** Follow Apple's Human Interface Guidelines on iOS/macOS
   and Material 3 on Android. Use system controls, gestures, fonts and
   navigation patterns; don't reinvent them or copy one platform onto another.
2. **Instant feedback.** Every tap or key press shows a visible response
   within 100 ms; anything longer shows progress. Never freeze the UI
   (see the performance rules).
3. **Accessible by default.** Every control has an accessibility label and
   role; support VoiceOver/TalkBack, Dynamic Type/font scaling, Reduce Motion,
   dark mode and full keyboard use on macOS. Text contrast at least 4.5:1;
   touch targets at least 44 pt (iOS) / 48 dp (Android).
4. **Content first.** The page owns the screen. Browser chrome is minimal,
   collapses while scrolling, and primary controls sit within thumb reach on
   phones. No pop-ups, banners or upsells over content.
5. **Honest privacy UX.** Shield and private-mode state are always visible and
   understandable at a glance; private tabs look clearly different. No dark
   patterns: privacy-reducing choices are never the highlighted default, and
   consent is never nagged or pre-ticked.
6. **Forgiving.** Destructive actions are undoable (closed tabs restorable,
   except private tabs) or confirmed only when truly irreversible ("Burn" all
   data). Errors say what happened and what to do next, in plain words.
7. **Every state is designed.** Each screen handles loading, empty, error,
   offline and long-content states; no blank or dead-end screens.
8. **Consistent and themable.** Colors, spacing, type and icons come from the
   shared design tokens, never hard-coded values; light and dark themes are
   both first-class.
9. **Localizable from day one.** All user-facing text lives in resource files,
   layouts tolerate 40% longer text and right-to-left languages, and dates and
   numbers use locale formatting.
10. **UI logic lives in the core; UI is tested.** Decisions such as what a
    shield badge shows or which tab gets focus belong in the core and are unit
    tested. Shells add UI tests for critical flows, with accessibility checks.

## Modularity conventions

- One responsibility per crate, one concept per module. If a file passes ~400
  lines, split it.
- Public API of each crate is re-exported from `lib.rs`; everything else is
  `pub(crate)` or private. Keep the public surface small.
- New behavior that differs per engine is added as a **strategy selected by
  capabilities** (see `pb-shields::strategy`), not with `cfg`/platform flags.
- New rule formats in Shields are a new compiler module, never edits scattered
  across the crate.
- Errors: each crate defines its own `Error` enum with `thiserror`. No `unwrap()`
  / `expect()` / `panic!` in library code outside tests (clippy enforces this).
- No `unsafe` in the core (`unsafe_code = "forbid"` at workspace level). The
  only exception is `pb-ffi`, where UniFFI generates the FFI glue; it denies
  `unsafe` and every hand-written module forbids it (ADR 0005). Shells
  depend only on `pb-ffi`; no other crate depends on it.

## Testing policy: every feature and bugfix ships with tests

- **Feature:** unit tests for the new logic, plus an integration test in the
  crate's `tests/` dir if it crosses a module boundary.
- **Bugfix:** first add a regression test that fails without the fix, then fix.
  Name it after the bug, e.g. `regression_strips_fbclid_with_fragment`.
- **Ports:** any new port method gets a fake in `pb_ports::fakes` and a case in
  that port's conformance suite (`pb_ports::conformance`). Every shell runs the
  conformance suite against its real adapter in CI.
- Tests are deterministic: no network, no wall clock, no sleeps. Inject time
  and I/O through ports/fakes.
- Test names describe behavior: `closing_the_only_tab_leaves_no_active_tab`.
- CI fails a PR that changes source under `core/*/src` without touching tests
  (`scripts/check-tests-touched.sh`). Pure refactors/docs may use the
  `no-tests-needed` label, and the PR description must say why.

## Commands

All Rust commands run from `core/`:

```sh
cargo fmt --all                                          # format
cargo clippy --workspace --all-targets --all-features -- -D warnings  # lint
cargo test --workspace --all-features                    # all tests
cargo test -p pb-privacy                                 # one crate
cargo nextest run --workspace --all-features             # all tests in parallel (what CI runs)
cargo bench -p pb-shields                                # hot-path benchmarks
python3 ../scripts/check_architecture.py               # crate dependency graph
cargo deny check                                         # advisories, licenses, sources
```

Test kinds: unit tests next to the code; integration tests in `tests/`;
property tests (`proptest`) for anything that takes untrusted input; and
simulation tests (`core/api/tests/browsing_simulation.rs`) that browse a
simulated web on every engine kind. Engine behavior is simulated by fakes in
`pb_ports::fakes` (e.g. `SimulatedWebKitTarget`), never by ad-hoc mocks.

Before saying work is done, fmt, clippy, tests and the architecture check must
all pass (the `test-runner` agent runs all four and reports briefly).

## Token budget (save tokens, keep quality)

Quality gates (tests, clippy, architecture check, review) are never skipped.
Savings come from doing each step with the smallest context and model that
can do it well:

- **Right model for the step.** Main session: Sonnet for routine features and
  fixes; switch to Opus (`/model`) only for architecture, security, FFI or
  tricky concurrency work. `test-runner` uses Haiku; `code-reviewer` uses
  Sonnet. Ask for an Opus review only for ADR-level or privacy-sensitive changes.
- **Plan before big work.** For anything touching more than one crate, use plan
  mode first and agree the plan; it is far cheaper than redoing code.
- **Read narrowly.** Search with Grep/Glob, then read only the relevant
  file or line range. Don't read whole directories or `target/`. Don't re-read
  a file you just edited.
- **Test narrowly while iterating, fully once.** Use `cargo test -q -p <crate>`
  (or a single test name) while working; run the full suite once at the end
  via the `test-runner` agent so long logs stay out of the main context. Don't
  re-run a passing suite when nothing changed.
- **Trim output.** Use `-q`, `| tail -n 30`, or `grep` for failures. Never
  paste full build logs.
- **One task per session.** `/clear` between unrelated tasks; `/compact` when a
  long task gets heavy. Put durable decisions in an ADR or this file, not in chat.
- **Review once, then incrementally.** Run `code-reviewer` once before the PR.
  After fixes, review only the new commits. CI review runs only after the build
  passes, skips drafts and docs-only PRs, and can be skipped with the
  `skip-claude-review` label for trivial changes.
- **Keep these files short.** Every `CLAUDE.md` loads into context; add rules
  only when they prevent a real mistake, and keep subdirectory detail in that
  directory's `CLAUDE.md`.

## Workflow for Claude

1. Read the relevant crate and its tests before editing. Respect the rules above.
2. For a bugfix, write the failing test first.
3. Keep changes scoped to one concern; don't refactor unrelated code in the same PR.
4. Iterate with crate-scoped tests, then run the `test-runner` agent once for
   the full fmt, clippy, tests and architecture check.
5. Run the `code-reviewer` agent (or `/review-changes`) on your diff and address
   every blocking finding before opening a PR.
6. Architecture changes (new crate, new port, new dependency edge, new external
   crate with network or crypto use) need an ADR in `docs/adr/`.

## Git and PR conventions

- Branches: `feat/…`, `fix/…`, `chore/…`, `docs/…`, `refactor/…`, `test/…`.
- Commits: [Conventional Commits](https://www.conventionalcommits.org/) with a
  scope, e.g. `feat(privacy): strip gclid from links`.
- PRs are small and use `.github/pull_request_template.md`. CI (fmt, clippy,
  tests, test-touch check) and the Claude review must be green before merge.
- Never commit secrets, signing keys, or filter-list signing private keys.
