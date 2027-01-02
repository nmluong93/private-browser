#!/usr/bin/env bash
# Start the built app the way a user does, open a page, take pictures, and
# check that it stays up, quits cleanly and logs no address.
#
# Usage: scripts/check-mac-app.sh <app> <picture-dir>
set -euo pipefail

app="${1:?app}"
shots="${2:?picture dir}"
mkdir -p "$shots"
since="$(date '+%Y-%m-%d %H:%M:%S')"
running() { pgrep -x PrivateBrowser >/dev/null; }

open -n "$app"
sleep 8
running || { echo "the app did not start" >&2; exit 1; }
screencapture -x "$shots/start.png"

open -a "$app" "https://example.com/?pb-secret-word"
sleep 12
screencapture -x "$shots/page.png"
running || { echo "the app stopped when it opened a page" >&2; exit 1; }

osascript -e 'tell application "Private Browser" to quit' || pkill -x PrivateBrowser
for _ in $(seq 20); do running || break; sleep 0.5; done
if running; then echo "the app did not quit" >&2; exit 1; fi

if log show --start "$since" --info --debug --predicate 'process == "PrivateBrowser"' \
  | grep -F "pb-secret-word"; then
  echo "the app logged a page address" >&2
  exit 1
fi
echo "Mac app: OK"
