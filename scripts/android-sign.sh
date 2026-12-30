#!/usr/bin/env bash
# Sign the Android app with the permanent key (ADR 0033).
#
# Usage: PB_KEYSTORE=... PB_KEYSTORE_PASSWORD=... scripts/android-sign.sh <in.apk> <out.apk>
# Android installs an update only over an app signed with the same key, so
# another key than the one named in shells/android/release-certificate.sha256
# is refused here. `out.apk` exists only if all went well.
set -euo pipefail

in="${1:?usage: android-sign.sh <in.apk> <out.apk>}"
out="${2:?usage: android-sign.sh <in.apk> <out.apk>}"
: "${PB_KEYSTORE:?set PB_KEYSTORE}" "${PB_KEYSTORE_PASSWORD:?set PB_KEYSTORE_PASSWORD}"
: "${ANDROID_HOME:?set ANDROID_HOME}"
want=$(cat "$(dirname "$0")/../shells/android/release-certificate.sha256")
apksigner=$(find "$ANDROID_HOME/build-tools" -name apksigner | sort -V | tail -n 1)

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
"$apksigner" sign --ks "$PB_KEYSTORE" --ks-type PKCS12 --ks-pass env:PB_KEYSTORE_PASSWORD \
  --v4-signing-enabled false --out "$work/signed.apk" "$in"
got=$("$apksigner" verify --print-certs "$work/signed.apk" \
  | sed -nE 's/^.*certificate SHA-256 digest: ([0-9a-f]{64})$/\1/p' | sort -u)
if [[ "$got" != "$want" ]]; then
  echo "sign: FAIL. This is not the app's permanent key; phones would refuse the update." >&2
  exit 1
fi
mv "$work/signed.apk" "$out"
echo "sign: OK"
