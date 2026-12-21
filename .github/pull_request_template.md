## What and why

<!-- One or two sentences: what changes, and the problem it solves. Link the issue. -->

## Type

- [ ] Feature
- [ ] Bugfix
- [ ] Refactor (no behavior change)
- [ ] Docs / tooling

## Tests

<!-- Every feature and bugfix ships with tests (CLAUDE.md). -->

- [ ] Feature: unit tests for new logic (+ integration test if it crosses modules)
- [ ] Bugfix: regression test that fails without the fix: `test_name_here`
- [ ] New port method: fake + conformance case added
- [ ] No tests needed (refactor/docs only); reason:

## Architecture checklist

- [ ] Core stays platform-free; engine differences use `EngineCapabilities`
- [ ] No new crate dependency edge (or ADR added and `scripts/check_architecture.py` updated)
- [ ] `pb-api` public changes noted in `core/api/CHANGELOG.md`

## Security and privacy (see `docs/security-privacy.md`)

- [ ] No new outgoing request (or ADR added); no telemetry or tracking dependency
- [ ] No URLs, page content or identifiers in logs, errors or `Debug` output
- [ ] Privacy defaults unchanged or stricter; private tabs write nothing to disk
- [ ] External input validated; no panics on it; no secrets committed

## Performance and memory (see `docs/performance.md`)

- [ ] Nothing new at launch or on the UI thread; heavy work is background and cached
- [ ] No new unbounded cache/queue/list; no needless clones or allocations on hot paths
- [ ] Hot-path change: benchmark before/after: <!-- numbers -->
- [ ] New dependency: size impact noted, no async runtime without ADR

## UX and UI (see `docs/ux-ui.md`; skip if nothing user-facing changed)

- [ ] Native patterns (HIG / Material 3); design tokens, no hard-coded colors, sizes or strings
- [ ] Accessibility: labels, Dynamic Type/font scaling, contrast, touch targets, keyboard (macOS)
- [ ] Loading, empty, error and offline states handled; destructive actions undoable or confirmed
- [ ] Shield and private-mode state clear; no dark patterns
- [ ] Screenshots or recording (light and dark) attached

## Verification

- [ ] `cargo fmt`, `cargo clippy -D warnings`, `cargo test` pass locally
- [ ] Ran the `code-reviewer` agent (`/review-changes`) and addressed BLOCKING findings
