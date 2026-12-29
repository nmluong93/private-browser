#!/usr/bin/env bash
# Run the Android instrumented tests on the connected emulator, then open
# the app and take screenshots. CI uploads /tmp/device.
set -euo pipefail

mkdir -p /tmp/device
trap 'adb logcat -d > /tmp/device/logcat.txt || true' EXIT
cd "$(dirname "$0")/../shells/android"
if ! ./gradlew :app:connectedDebugAndroidTest -Ppb.abis=x86_64; then
  # Name the failing tests in the job log, not only in the uploaded report.
  find app/build/outputs/androidTest-results -name 'TEST-*.xml' \
    -exec grep -hE -A 25 '<testcase|<failure' {} + | cut -c1-400 | head -n 400 || true
  echo "--- the app's own log (test pages only)"
  adb logcat -d | grep -iE 'gecko|privatebrowser|AndroidRuntime|DEBUG  |JavaScript' \
    | grep -vE ' TestRunner|	at (org|androidx|kotlin)' | cut -c1-300 | tail -n 400 || true
  exit 1
fi

./gradlew -q :app:installDebug -Ppb.abis=x86_64
shot() { sleep "$1"; adb exec-out screencap -p > "/tmp/device/$2.png"; }
adb shell am start -W -n app.privatebrowser/.MainActivity
shot 8 start
adb shell am start -a android.intent.action.VIEW -d https://example.com/ -n app.privatebrowser/.MainActivity
shot 15 page
