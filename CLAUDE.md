# Private Browser

A lightweight, privacy-first, ad-free browser for **iOS, macOS and Android**.
One shared Rust "privacy core" holds all browser logic; each platform is a thin
native "shell" (SwiftUI on WebKit for Apple, Kotlin/Compose on GeckoView for
Android). See `docs/adr/0001-architecture.md` for the full rationale.

## Repository layout

```
core/                 Rust workspace (all shared logic lives here)
  api/                public facade exposed to shells (UniFFI later), semver-versioned
  state/              tabs, sessions, navigation, settings (command -> state reducer)
  shields/            ad/tracker filtering, list updates, one compiler per rule format
  privacy/            cookie, HTTPS-only, GPC and link-cleaning policy
  ports/              port traits, capabilities, fakes, conformance tests
shells/
  apple/              SwiftUI app, iOS + macOS targets (not started)
  android/            Kotlin app on GeckoView (not started)
tools/                list builder, performance harness (not started)
docs/adr/             architecture decision records
scripts/              CI and developer scripts
.claude/              Claude Code agents, commands and settings
```

Crates are named `pb-<dir>` (e.g. `core/privacy` is `pb-privacy`). Planned but
not yet created: `core/data` (encrypted SQLite store via `rusqlite`).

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
pb-api -> pb-state, pb-shields, pb-privacy, pb-ports
pb-state -> pb-ports
pb-shields -> pb-ports
pb-privacy -> (none of ours)
pb-ports -> (none of ours)
```

A new edge between our crates needs an ADR and an update to
`scripts/check_architecture.py`, which CI runs. Domain crates must not depend on
`pb-api`. No cycles.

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
- No `unsafe` in the core (`unsafe_code = "forbid"` at workspace level). FFI
  glue will live only in `pb-api` once UniFFI is added, behind an ADR.
- Privacy by construction: the core makes no network calls on its own except
  through a port, and never logs URLs, page content or identifiers.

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
- Test names describe behavior: `closing_last_tab_opens_a_blank_tab`.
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
python3 ../scripts/check_architecture.py               # crate dependency graph
```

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
