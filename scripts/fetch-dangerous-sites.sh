#!/usr/bin/env bash
# Download the list of phishing and malware sites that ships in the app and
# turn it into the app's format (tools/lists/dangerous.py, ADR 0032).
#
# Usage: scripts/fetch-dangerous-sites.sh <output.bin>
# The revision and hash are pinned in tools/lists/dangerous-sites.pin; the
# weekly update moves the pin (tools/updates/check.py).
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
out="${1:?usage: fetch-dangerous-sites.sh <output.bin>}"
read -r hash url < "$here/../tools/lists/dangerous-sites.pin"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

curl -sSfL --retry 4 --max-filesize 50000000 -o "$work/sites.txt" "$url"
# macOS brings shasum, and a sha256sum that cannot check a hash by itself.
if command -v shasum >/dev/null; then
  got="$(shasum -a 256 "$work/sites.txt" | cut -d' ' -f1)"
else
  got="$(sha256sum "$work/sites.txt" | cut -d' ' -f1)"
fi
if [[ "$got" != "$hash" ]]; then
  echo "The list does not match its pinned hash: $got" >&2
  exit 1
fi
python3 -I "$here/../tools/lists/dangerous.py" "$work/sites.txt" "$out"
