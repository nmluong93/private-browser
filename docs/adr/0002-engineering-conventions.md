# 0002. Engineering conventions: modularity, tests, review

- Status: Accepted
- Date: 2026-12-21

## Context

The project will grow across a Rust core and two native shells, worked on by
people and by Claude Code. Without enforced rules, logic drifts into shells,
crates grow cross-dependencies, and untested fixes regress.

## Decision

- `CLAUDE.md` at the repo root is the single source of conventions, read by
  Claude Code automatically and by humans as the contributor guide.
  Directory-level `CLAUDE.md` files add rules for their subtree.
- The core is split into small crates with an explicit allowed dependency
  graph, enforced in CI by `scripts/check_architecture.py`.
- Every feature and bugfix ships with tests. Bugfixes start with a failing
  regression test. CI fails a PR that changes core source without tests
  (`scripts/check-tests-touched.sh`) unless labelled `no-tests-needed`.
- Security and privacy rules are listed in `CLAUDE.md` with a full checklist
  in `docs/security-privacy.md`; any confirmed privacy or security issue
  blocks merge.
- Performance and memory rules are listed in `CLAUDE.md` with budgets and a
  checklist in `docs/performance.md`; budget regressions are treated as bugs.
  Release builds use LTO and size optimization.
- UX and UI rules are listed in `CLAUDE.md` with a checklist in
  `docs/ux-ui.md`: native-first, accessible by default, honest privacy UX,
  no dark patterns.
- Lints: `unsafe_code` forbidden; clippy warnings are errors; no
  `unwrap`/`expect`/`panic!` in library code.
- Review: a Claude `code-reviewer` agent (`.claude/agents/code-reviewer.md`)
  is run locally before a PR (`/review-changes`) and automatically on every PR
  (the `claude-review` job in `.github/workflows/ci.yml`, after the build passes). Human approval is still required to
  merge.
- Token budget: routine work on Sonnet, test runs on a Haiku `test-runner`
  agent that returns only failures, Opus only for architecture or security
  work. Quality gates are never skipped to save tokens (see `CLAUDE.md`).
- Commits follow Conventional Commits with a crate or shell scope.

## Consequences

- Architecture rules are checked by machines, not memory.
- Adding a crate or dependency edge is deliberately a little slower: it needs
  an ADR and a script update.
- The automated review needs an `ANTHROPIC_API_KEY` repository secret.
