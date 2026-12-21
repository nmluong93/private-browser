---
description: Fix a bug regression-test-first
argument-hint: "<bug description or issue number>"
---

Fix this bug: $ARGUMENTS

1. Reproduce it with a regression test named after the bug
   (e.g. `regression_<what_broke>`). Run it and confirm it FAILS.
2. Find the root cause; fix it in the crate that owns the behavior.
3. Confirm the regression test now passes (`cargo test -q -p <crate> <name>`),
   then run the `test-runner` agent once for the full check.
4. Run the `code-reviewer` agent and fix every BLOCKING finding.
5. Summarize the root cause, the fix, and the test that guards it.
