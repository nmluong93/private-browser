---
description: Run the project code-reviewer agent on the current branch (or a given target) and summarize the findings
argument-hint: "[base-branch | PR number | path]"
---

Use the `code-reviewer` subagent to review: $ARGUMENTS

If no argument was given, review the current branch against `main`, including
uncommitted changes.

When the agent returns, show its verdict and findings unchanged. Then, if the
verdict is `CHANGES REQUESTED`, propose a short plan to fix each BLOCKING item,
but do not edit any files until the user agrees.
