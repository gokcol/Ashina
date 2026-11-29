#!/bin/sh
set -eu
repo=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)
output=${1:?Specify the output shared library}
ndk=${ANDROID_NDK_HOME:-${ANDROID_HOME:-${ANDROID_SDK_ROOT:-}}/ndk/30.0.16248370}
set -- "$ndk"/toolchains/llvm/prebuilt/*/bin
bin=$1
if [ ! -x "$bin/aarch64-linux-android28-clang" ]; then
    echo "Set ANDROID_NDK_HOME to an Android NDK with its ARM64 API 28 compiler." >&2
    exit 1
fi

export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$bin/aarch64-linux-android28-clang"
export CC_aarch64_linux_android="$CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER"
export AR_aarch64_linux_android="$bin/llvm-ar"
export CARGO_TARGET_DIR="$repo/android/core/target"
cargo build --manifest-path "$repo/android/core/Cargo.toml" --locked --target aarch64-linux-android --release
mkdir -p "$(dirname "$output")"
cp "$CARGO_TARGET_DIR/aarch64-linux-android/release/libashina_android_core.so" "$output"
