#!/usr/bin/env bash
# Burn from the menu, as a user does, on a rooted emulator with the app open
# on a page: the app must come back in a new process, and no file of it may
# still hold <text> (the page's host).
#
#   android-burn-check.sh <text>
set -euo pipefail

app=app.privatebrowser
text="$1"
mkdir -p /tmp/device
IFS=x read -r width height < <(adb shell wm size | grep -oE '[0-9]+x[0-9]+' | tail -n 1)

# Tap the middle of the first thing on screen with this text or label.
tap() {
  local box
  for _ in 1 2 3 4 5; do
    adb shell rm -f /data/local/tmp/ui.xml
    adb shell uiautomator dump /data/local/tmp/ui.xml > /dev/null 2>&1 || true
    box=$(adb shell cat /data/local/tmp/ui.xml | tr '>' '\n' \
      | grep -E "(text|content-desc)=\"$1\"" | head -n 1 \
      | sed -nE 's/.*bounds="\[([0-9]+),([0-9]+)\]\[([0-9]+),([0-9]+)\]".*/\1 \2 \3 \4/p' || true)
    if [[ -n "$box" ]]; then
      read -r left top right bottom <<<"$box"
      adb shell input tap $(((left + right) / 2)) $(((top + bottom) / 2))
      sleep 2
      return
    fi
    # Perhaps further down in the menu.
    adb shell input swipe $((width / 2)) $((height * 8 / 10)) $((width / 2)) $((height * 4 / 10)) 400
    sleep 2
  done
  adb exec-out screencap -p > /tmp/device/burn-menu.png || true
  echo "burn: FAIL. \"$1\" is not on screen. It shows:" >&2
  adb shell cat /data/local/tmp/ui.xml | grep -oE '(text|content-desc)="[^"]+"' >&2 || true
  exit 1
}

files_with_text() {
  # The last line shows that the search ran to its end.
  adb shell "cd /data && for d in data/$app user_de/0/$app; do
      grep -rlF '$text' \$d 2>/dev/null; find \$d -name '*$text*'
    done; echo searched" | tr -d '\r' | sort -u
}

# The page is on disk before: otherwise finding nothing later proves nothing.
if [[ "$(files_with_text)" == searched ]]; then
  echo "burn: FAIL. The page left nothing to erase; the search is blind." >&2
  exit 1
fi
before=$(adb shell pidof "$app" | tr -d '\r')
tap Menu
tap "Burn browsing data"
tap Burn
sleep 10
after=$(adb shell pidof "$app" | tr -d '\r' || true)
if [[ -z "$after" || "$after" == "$before" ]]; then
  echo "burn: FAIL. The app did not start again." >&2
  exit 1
fi
adb exec-out screencap -p > /tmp/device/burned.png
left=$(files_with_text)
if [[ "$left" != searched ]]; then
  echo "burn: FAIL. Still on disk: $left" >&2
  exit 1
fi
echo "burn: OK, the app started again and nothing is left"
