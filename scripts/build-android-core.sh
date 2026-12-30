#!/usr/bin/env bash
# Build the Rust core for Android and generate its Kotlin bindings.
#
# Usage: ANDROID_NDK_HOME=... scripts/build-android-core.sh <output-dir> <abi>...
# ABIs: arm64-v8a, x86_64. Writes <output-dir>/jniLibs/<abi>/libpb_ffi.so
# and <output-dir>/kotlin/uniffi/pb_ffi/pb_ffi.kt.
set -euo pipefail

out="$(mkdir -p "${1:?output dir}" && cd "$1" && pwd)"
shift
[[ $# -gt 0 ]] || { echo "name at least one ABI" >&2; exit 1; }
: "${ANDROID_NDK_HOME:?set ANDROID_NDK_HOME}"
API=29 # the app's minSdk

core="$(cd "$(dirname "$0")/../core" && pwd)"
host="$(uname -s | tr '[:upper:]' '[:lower:]')-x86_64"
bin="$ANDROID_NDK_HOME/toolchains/llvm/prebuilt/$host/bin"
cd "$core"

# Gradle caches this folder: nothing from an earlier build may stay in it.
rm -rf "$out/jniLibs" "$out/kotlin"

for abi in "$@"; do
  case "$abi" in
    arm64-v8a) target=aarch64-linux-android ;;
    x86_64) target=x86_64-linux-android ;;
    *) echo "unknown ABI $abi" >&2; exit 1 ;;
  esac
  rustup target add "$target" >/dev/null 2>&1
  env_target="${target//-/_}"
  linker="$bin/${target}${API}-clang"
  # 16 KB pages: Android 15 and later may need them.
  env "CC_${env_target}=$linker" \
    "AR_${env_target}=$bin/llvm-ar" \
    "CARGO_TARGET_${env_target^^}_LINKER=$linker" \
    "CARGO_TARGET_${env_target^^}_RUSTFLAGS=-C link-arg=-Wl,-z,max-page-size=16384" \
    cargo build -q --release --locked -p pb-ffi --lib --target "$target"
  mkdir -p "$out/jniLibs/$abi"
  cp "target/$target/release/libpb_ffi.so" "$out/jniLibs/$abi/libpb_ffi.so"
done

# The generator reads the interface from an unstripped host build and
# overwrites its one file.
cargo build -q --locked -p pb-ffi --lib
case "$host" in darwin*) lib=libpb_ffi.dylib ;; *) lib=libpb_ffi.so ;; esac
cargo run -q --locked -p pb-ffi --features bindgen --bin uniffi-bindgen -- \
  generate --no-format --library "target/debug/$lib" --language kotlin --out-dir "$out/kotlin"
