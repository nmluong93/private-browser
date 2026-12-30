#!/usr/bin/env bash
# Build "Private Browser.app" for Apple silicon Macs and zip it.
#
# Usage: scripts/build-mac-app.sh <output-dir>
# Needs Xcode and Rust. The app is signed ad hoc unless PB_SIGN_IDENTITY
# names a Developer ID certificate in the keychain.
set -euo pipefail

mkdir -p "${1:?output dir}"
out="$(cd "$1" && pwd)"
root="$(cd "$(dirname "$0")/.." && pwd)"
apple="$root/shells/apple"

"$root/scripts/build-apple-core.sh"
cd "$apple"
swift build -c release --product PrivateBrowser
bin="$(swift build -c release --show-bin-path)"

work="$(mktemp -d)"
app="$work/Private Browser.app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "$bin/PrivateBrowser" "$app/Contents/MacOS/"
strip -x "$app/Contents/MacOS/PrivateBrowser"
cp Mac/Info.plist "$app/Contents/"
"$root/scripts/fetch-filter-lists.sh" "$apple/.build/lists/filters"
cp -R "$apple/.build/lists/filters" "$app/Contents/Resources/filters"
"$root/scripts/fetch-dangerous-sites.sh" "$app/Contents/Resources/dangerous-sites.bin"

icons="$work/AppIcon.iconset"
mkdir -p "$icons"
for size in 16 32 128 256 512; do
  sips -z $size $size Mac/AppIcon.png --out "$icons/icon_${size}x${size}.png" >/dev/null
  sips -z $((size * 2)) $((size * 2)) Mac/AppIcon.png --out "$icons/icon_${size}x${size}@2x.png" >/dev/null
done
iconutil -c icns "$icons" -o "$app/Contents/Resources/AppIcon.icns"

codesign --force --options runtime --entitlements Mac/PrivateBrowser.entitlements \
  --sign "${PB_SIGN_IDENTITY:--}" "$app"
codesign --verify --strict "$app"

version="$(plutil -extract CFBundleShortVersionString raw Mac/Info.plist)"
ditto -c -k --keepParent "$app" "$out/private-browser-mac-$version.zip"
ditto "$app" "$out/Private Browser.app"
echo "built: $out/private-browser-mac-$version.zip"
