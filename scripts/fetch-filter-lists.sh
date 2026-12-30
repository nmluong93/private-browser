#!/usr/bin/env bash
# Download the filter lists that ship inside the apps.
#
# Usage: scripts/fetch-filter-lists.sh <output-dir>
# The revision and every hash are pinned: a changed file fails the build.
# To update, change REVISION, run, and replace the hashes it reports after
# reading the list changes. Signed updates between releases are ADR 0007.
set -euo pipefail

# macOS brings shasum instead.
SHA256=sha256sum
command -v sha256sum >/dev/null || SHA256="shasum -a 256"

REVISION=788c81d81bea058528640a15bc86f7ac345f9a41
BASE="https://raw.githubusercontent.com/uBlockOrigin/uAssets/$REVISION/thirdparties/easylist"
LISTS=(
  "easylist.txt aabe3c2967d2848cc13b00068a0005b9f4b4790b81b89194f9d9c737d51dd48a"
  "easyprivacy.txt 6f4a2e26de01653da172d2da1a58f299c60c7bf9fbe1ba31acefbbe676062358"
  "easylist-cookies.txt 814e6aad960d164195d60679a325cbdfe69277b8a412b6abfa422b60d1e8735f"
)

out="${1:?usage: fetch-filter-lists.sh <output-dir>}"
mkdir -p "$out"
work="$(mktemp -d)"
for entry in "${LISTS[@]}"; do
  read -r name hash <<<"$entry"
  if [[ -f "$out/$name" ]] && $SHA256 -c --status <<<"$hash  $out/$name"; then
    continue
  fi
  # Checked outside the output folder: only a verified list ever lands there.
  curl -sSfL --retry 4 -o "$work/$name" "$BASE/$name"
  if ! $SHA256 -c --status <<<"$hash  $work/$name"; then
    echo "$name does not match its pinned hash: $($SHA256 "$work/$name" | cut -d' ' -f1)" >&2
    exit 1
  fi
  mv "$work/$name" "$out/$name"
done
echo "filter lists: OK (${#LISTS[@]})"
