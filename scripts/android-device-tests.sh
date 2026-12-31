#!/usr/bin/env bash
# Run the Android instrumented tests on the connected emulator, then open
# the app and take screenshots. CI uploads /tmp/device.
set -euo pipefail

mkdir -p /tmp/device
trap 'adb logcat -d > /tmp/device/logcat.txt || true' EXIT
cd "$(dirname "$0")/../shells/android"
traffic=../../scripts/android-traffic.sh
adb root
adb wait-for-device
./gradlew -q :app:installDebug -Ppb.abis=x86_64
$traffic watch
if ! ./gradlew :app:connectedDebugAndroidTest -Ppb.abis=x86_64; then
  # Name the failing tests in the job log, not only in the uploaded report.
  find app/build/outputs/androidTest-results -name 'TEST-*.xml' \
    -exec grep -hE -A 25 '<testcase|<failure' {} + | cut -c1-400 | head -n 400 || true
  echo "--- what happened during each failed test (test pages only)"
  adb logcat -d | awk '
    /TestRunner: started: / { n = 0; failed = 0 }
    /GeckoSession|GeckoConsole|TestRunner: (started|failed)/ { if (n < 150) line[n++] = substr($0, 1, 300) }
    /TestRunner: failed: / { failed = 1 }
    /TestRunner: finished: / { if (failed) for (i = 0; i < n; i++) print line[i]; n = 0; failed = 0 }
  ' || true
  echo "--- the app's own log (test pages only)"
  adb logcat -d | grep -iE 'gecko|privatebrowser|AndroidRuntime|DEBUG  |JavaScript' \
    | grep -vE ' TestRunner|	at (org|androidx|kotlin)' | cut -c1-300 | tail -n 400 || true
  exit 1
fi
$traffic quiet

./gradlew -q :app:installDebug :app:installDebugAndroidTest -Ppb.abis=x86_64
# Installed again, so perhaps as another user.
$traffic watch
# Two runs in new processes: the second is a relaunch, where Gecko starts
# the extension in another way.
one_test() {
  echo "--- $1"
  adb shell am instrument -w -e class "app.privatebrowser.$2" \
    app.privatebrowser.test/androidx.test.runner.AndroidJUnitRunner | tee "/tmp/device/$1.txt"
  grep -q '^OK (1 test)' "/tmp/device/$1.txt"
}
quiet=regression_ads_are_blocked_after_a_long_look_at_the_start_page
one_test first "BrowsingTest#$quiet"
one_test relaunch "BrowsingTest#$quiet"
# Ends with a Burn, after which Gecko needs a new process.
one_test traces TracesTest
shot() { sleep "$1"; adb exec-out screencap -p > "/tmp/device/$2.png"; }
adb shell am start -W -n app.privatebrowser/.MainActivity
shot 8 start
$traffic quiet
adb shell am start -a android.intent.action.VIEW -d https://example.com/ -n app.privatebrowser/.MainActivity
shot 15 page
$traffic seen
# The same page in the dark theme, then the address bar over it.
adb shell cmd uimode night yes
shot 5 page-dark
size=$(adb shell wm size | grep -oE '[0-9]+x[0-9]+' | tail -n 1)
adb shell input tap $((${size%x*} * 2 / 5)) $((${size#*x} * 88 / 100))
shot 5 address-dark
adb shell cmd uimode night no
shot 5 address
# Start over on the page for Burn.
adb shell am force-stop app.privatebrowser
adb shell am start -W -a android.intent.action.VIEW -d https://example.com/ -n app.privatebrowser/.MainActivity
sleep 15
../../scripts/android-burn-check.sh example.com
$traffic save /tmp/device/dns.pcap
