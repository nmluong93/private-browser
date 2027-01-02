#!/usr/bin/env bash
# Download the list of phishing and malware sites that ships in the app and
# turn it into the app's format (tools/lists/dangerous.py, ADR 0032).
#
# Usage: scripts/fetch-dangerous-sites.sh <output.bin>
#        scripts/fetch-dangerous-sites.sh --text <output.txt>   as published
# The revision and hash are pinned in tools/lists/dangerous-sites.pin; the
# weekly update moves the pin (tools/updates/check.py). Our own copy comes
# first (scripts/keep-dangerous-sites.sh): the list's project can go offline,
# and its mirror forgets old revisions. The hash decides, wherever it is from.
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
out="${1:?usage: fetch-dangerous-sites.sh <output.bin>}"
read -r hash url < "$here/../tools/lists/dangerous-sites.pin"
# The weekly update writes the pin after running new code, and a job that may
# write reads it: nothing in it may pass as an option of curl.
if [[ ! "$hash" =~ ^[0-9a-f]{64}$ || ! "$url" =~ ^https://[A-Za-z0-9._/-]+$ ]]; then
  echo "The pin is not a hash and an address" >&2
  exit 1
fi
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

# macOS brings shasum, and a sha256sum that cannot check a hash by itself.
sha256() {
  if command -v shasum >/dev/null; then shasum -a 256 "$1"; else sha256sum "$1"; fi | cut -d' ' -f1
}

own="https://github.com/nmluong93/private-browser/releases/download/dangerous-sites/$hash.txt"
found=
for from in "$own" "$url"; do
  if ! curl -sSfL --retry 4 --max-filesize 50000000 --proto-redir =https \
      -o "$work/sites.txt" --url "$from"; then
    echo "No list at $from" >&2
  elif got="$(sha256 "$work/sites.txt")"; [[ "$got" != "$hash" ]]; then
    echo "Not the pinned list: $from has $got" >&2
  else
    found=1
    break
  fi
done
[[ -n "$found" ]] || exit 1
if [[ "$out" == --text ]]; then
  cp "$work/sites.txt" "${2:?usage: fetch-dangerous-sites.sh --text <output.txt>}"
  exit
fi
python3 -I "$here/../tools/lists/dangerous.py" "$work/sites.txt" "$out"
