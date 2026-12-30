#!/usr/bin/env bash
# Security rule 2: the release app must not carry GeckoView's debug log,
# which names every page address. Usage: check-android-log.sh <apk>
set -euo pipefail
tools=$(find "$ANDROID_HOME/build-tools" -maxdepth 1 -mindepth 1 | sort -V | tail -n 1)
dump=$(mktemp)
"$tools/dexdump" -d "$1" > "$dump"
grep -q 'invoke-static' "$dump" # the dump holds code
calls=$(grep -cE 'invoke-static.*Landroid/util/Log;\.(v|d|i):' "$dump" || true)
if [ "$calls" -ne 0 ]; then
  echo "$calls debug log calls left in the release app; see app/proguard-rules.pro" >&2
  exit 1
fi
echo "No debug log calls in the release app."
