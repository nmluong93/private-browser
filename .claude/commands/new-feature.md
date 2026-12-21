---
description: Implement a feature test-first, following the repo architecture rules
argument-hint: "<short feature description>"
---

Implement this feature: $ARGUMENTS

If it touches more than one crate, present a short plan first and wait for
the user's OK.

Follow `CLAUDE.md` strictly:

1. Decide which crate owns the behavior (state, shields, privacy, ports, api).
   If it needs a new crate, new port, or new dependency edge, stop and draft an
   ADR in `docs/adr/` first.
2. Write failing tests that describe the behavior.
3. Implement the smallest change that makes them pass. Engine differences go
   through `EngineCapabilities`, never platform checks.
4. While iterating run `cargo test -q -p <crate>`; when done, run the
   `test-runner` agent once (fmt, clippy, all tests, architecture check).
5. Run the `code-reviewer` agent and fix every BLOCKING finding.
6. Summarize what changed and which tests cover it.
