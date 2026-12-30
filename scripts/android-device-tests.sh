#!/usr/bin/env bash
# TEMPORARY diagnosis of video playback.
set -uo pipefail
mkdir -p /tmp/device
cd "$(dirname "$0")/../shells/android"
./gradlew -q :app:installDebug :app:installDebugAndroidTest -Ppb.abis=x86_64
adb shell am instrument -w -e class app.privatebrowser.VideoDiagnosis app.privatebrowser.test/androidx.test.runner.AndroidJUnitRunner | tee /tmp/device/matrix.txt | cut -c1-6000 | head -20
adb logcat -d | grep -iE 'gecko|media|codec|exo|hls|AndroidRuntime|DEBUG  ' | cut -c1-260 | tail -n 150
adb logcat -d > /tmp/device/debug.txt; adb logcat -c
go() { for u in "https://www.w3schools.com/html/html5_video.asp" "https://test-streams.mux.dev/x36xhzz/x36xhzz.m3u8" "https://www.w3schools.com/html/mov_bbb.mp4" "https://m.youtube.com/watch?v=aqz-KE-bpKQ" "https://vnexpress.net/video" "https://www.dailymotion.com/video/x8m8jch"; do
 i=$((i+1)); adb shell "am start -a android.intent.action.VIEW -d '$u' -n app.privatebrowser/.MainActivity" >/dev/null; sleep 16; adb exec-out screencap -p > /tmp/device/$1-$i.png; done; }
i=0; go debug
adb uninstall app.privatebrowser; adb install app/build/outputs/apk/release/app-release.apk
adb logcat -c; adb shell am start -W -n app.privatebrowser/.MainActivity; sleep 8; i=0; go release
adb logcat -d > /tmp/device/release.txt
echo "=== RELEASE"; grep -iE 'gecko|media|codec|exo|hls|AndroidRuntime|DEBUG  ' /tmp/device/release.txt | cut -c1-260 | grep -iE ' [WEF] ' | tail -n 120
exit 0
