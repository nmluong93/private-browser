#!/usr/bin/env bash
# Fail when a change edits core source without touching any test.
#
# Usage: scripts/check-tests-touched.sh <base-ref>
# A change "touches tests" if it edits a file under a crate's tests/ dir, or
# adds/changes a line inside a `#[cfg(test)]` module or containing `#[test]`
# in a source file. CI skips this check when the PR has the
# `no-tests-needed` label (pure refactor or docs; explain why in the PR).
set -euo pipefail

base="${1:-origin/main}"
changed=$(git diff --name-only "$base"...HEAD)

src_changed=$(grep -E '^core/[^/]+/src/.*\.rs$' <<<"$changed" || true)
if [[ -z "$src_changed" ]]; then
  echo "tests-touched: no core source changes"
  exit 0
fi

if grep -qE '^core/[^/]+/tests/.*\.rs$' <<<"$changed"; then
  echo "tests-touched: OK (integration tests changed)"
  exit 0
fi

# A new or changed `#[test]` attribute in a source file.
# shellcheck disable=SC2086
if git diff -U0 "$base"...HEAD -- $src_changed | grep -qE '^\+\s*#\[test\]'; then
  echo "tests-touched: OK (unit tests added)"
  exit 0
fi

# Changes inside an existing `mod tests` block.
for f in $src_changed; do
  [[ -f "$f" ]] || continue
  test_start=$(grep -nE '^\s*mod tests\b' "$f" | head -1 | cut -d: -f1 || true)
  [[ -n "$test_start" ]] || continue
  if git diff -U0 "$base"...HEAD -- "$f" \
    | grep -oE '^@@ -[0-9,]+ \+[0-9]+' | grep -oE '[0-9]+$' \
    | awk -v s="$test_start" '$1 > s { found=1 } END { exit !found }'; then
    echo "tests-touched: OK (tests changed in $f)"
    exit 0
  fi
done

echo "tests-touched: FAIL. Core source changed but no tests did:" >&2
echo "$src_changed" | sed 's/^/  /' >&2
echo "Every feature and bugfix needs a test (see CLAUDE.md)." >&2
echo "For a pure refactor or docs change, add the 'no-tests-needed' label and say why in the PR." >&2
exit 1
