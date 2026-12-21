#!/usr/bin/env bash
# Fail when a change edits a core crate's source without touching that
# crate's tests.
#
# Usage: scripts/check-tests-touched.sh <base-ref>
# For each crate with changed files under core/<crate>/src, the change must
# add or modify (not just delete) a file under core/<crate>/tests/, add a
# `#[test]` in that crate's sources, or edit lines inside an existing
# `mod tests` block of a changed file. CI skips this check when the PR has
# the `no-tests-needed` label (pure refactor or docs; explain why in the PR).
set -euo pipefail

base="${1:-origin/main}"
changed=$(git diff --name-only "$base"...HEAD)
added_or_modified=$(git diff --name-only --diff-filter=AM "$base"...HEAD)

crates=$(grep -oE '^core/[^/]+/src/' <<<"$changed" | cut -d/ -f2 | sort -u || true)
if [[ -z "$crates" ]]; then
  echo "tests-touched: no core source changes"
  exit 0
fi

crate_has_tests() {
  local crate="$1" src diff f test_start hunks

  if grep -qE "^core/$crate/tests/.*\.rs$" <<<"$added_or_modified"; then
    return 0
  fi

  src=$(grep -E "^core/$crate/src/.*\.rs$" <<<"$changed" || true)
  [[ -n "$src" ]] || return 1

  # Capture first, then match: `git diff | grep -q` can fail under pipefail.
  # shellcheck disable=SC2086
  diff=$(git diff -U0 "$base"...HEAD -- $src)
  if grep -qE '^\+\s*#\[test\]' <<<"$diff"; then
    return 0
  fi

  # Edits inside an existing `mod tests` block (new-side line numbers).
  for f in $src; do
    [[ -f "$f" ]] || continue
    test_start=$(grep -nE '^\s*mod tests\b' "$f" | head -n1 | cut -d: -f1 || true)
    [[ -n "$test_start" ]] || continue
    hunks=$(git diff -U0 "$base"...HEAD -- "$f" | grep -oE '^@@ -[0-9,]+ \+[0-9]+' || true)
    while read -r line; do
      [[ -n "$line" ]] || continue
      if (( ${line##*+} > test_start )); then
        return 0
      fi
    done <<<"$hunks"
  done
  return 1
}

missing=()
for crate in $crates; do
  if crate_has_tests "$crate"; then
    echo "tests-touched: OK ($crate)"
  else
    missing+=("$crate")
  fi
done

if (( ${#missing[@]} > 0 )); then
  echo "tests-touched: FAIL. Source changed without tests in: ${missing[*]}" >&2
  echo "Every feature and bugfix needs a test in the same crate (see CLAUDE.md)." >&2
  echo "For a pure refactor or docs change, add the 'no-tests-needed' label and say why in the PR." >&2
  exit 1
fi
