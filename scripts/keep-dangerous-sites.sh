#!/usr/bin/env bash
# Keep a copy of the pinned list of dangerous sites as a file of the release
# "dangerous-sites" of this repository, named after its hash (ADR 0032). Old
# ones stay, so that old versions of the app can be built again.
#
# Usage: GH_TOKEN=... GH_REPO=<owner/name> scripts/keep-dangerous-sites.sh
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
tag=dangerous-sites
read -r hash _ < "$here/../tools/lists/dangerous-sites.pin"
[[ "$hash" =~ ^[0-9a-f]{64}$ ]] || { echo "The pin has no hash" >&2; exit 1; }

if ! gh release view "$tag" > /dev/null 2>&1; then
  gh release create "$tag" --latest=false --title "Lists of dangerous sites" --notes \
    "Not a version of the app. Unchanged copies of HaGeZi's Threat Intelligence Feeds (medium), which the app is built with, each named after its SHA-256. Source: https://github.com/hagezi/dns-blocklists and https://gitlab.com/hagezi/mirror. License: GPL 3.0."
fi
if gh release view "$tag" --json assets --jq '.assets[].name' | grep -qxF "$hash.txt"; then
  echo "keep: already there"
  exit
fi
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
"$here/fetch-dangerous-sites.sh" --text "$work/$hash.txt"
gh release upload "$tag" "$work/$hash.txt"
echo "keep: OK"
