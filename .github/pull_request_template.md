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
- [ ] No URLs, page content or identifiers logged; no new network calls outside a port

## Verification

- [ ] `cargo fmt`, `cargo clippy -D warnings`, `cargo test` pass locally
- [ ] Ran the `code-reviewer` agent (`/review-changes`) and addressed BLOCKING findings
