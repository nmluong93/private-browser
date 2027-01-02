#!/usr/bin/env bash
# Build the Rust core for macOS (Apple silicon) and generate its Swift
# bindings into shells/apple/Generated, where Package.swift expects them.
#
# Usage: scripts/build-apple-core.sh
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
out="$root/shells/apple/Generated"
target=aarch64-apple-darwin
export MACOSX_DEPLOYMENT_TARGET=14.0
cd "$root/core"

rustup target add "$target" >/dev/null 2>&1
cargo build -q --release --locked -p pb-ffi --lib --target "$target"

# The generator reads the interface from an unstripped host build.
cargo build -q --locked -p pb-ffi --lib
work="$(mktemp -d)"
cargo run -q --locked -p pb-ffi --features bindgen --bin uniffi-bindgen -- \
  generate --no-format --library target/debug/libpb_ffi.dylib --language swift --out-dir "$work"

mkdir -p "$out/lib" "$out/CoreBindings" "$out/pb_ffiFFI"
cp "target/$target/release/libpb_ffi.a" "$out/lib/"
cp "$work/pb_ffi.swift" "$out/CoreBindings/"
cp "$work/pb_ffiFFI.h" "$out/pb_ffiFFI/"
cat > "$out/pb_ffiFFI/module.modulemap" <<'MAP'
module pb_ffiFFI [system] {
    header "pb_ffiFFI.h"
    link "pb_ffi"
    export *
}
MAP
