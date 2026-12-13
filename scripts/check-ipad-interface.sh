#!/bin/sh
# Compile-check the native app and its XCTest bundle without signing or a running simulator.
set -eu
cd "$(dirname "$0")/.."
sdk=$(xcrun --sdk iphonesimulator --show-sdk-path)
dev="$(xcode-select -p)/Platforms/iPhoneSimulator.platform/Developer"
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
set -- -swift-version 5 -target arm64-apple-ios17.0-simulator -sdk "$sdk"
xcrun swiftc "$@" -parse-as-library -enable-testing -emit-module \
  -emit-module-path "$out/MyPDFiPad.swiftmodule" -module-name MyPDFiPad \
  -import-objc-header ipad/MyPDFiPad/Bridge.h ipad/MyPDFiPad/*.swift
xcrun swiftc "$@" -typecheck -I "$out" -I "$dev/usr/lib" \
  -F "$dev/Library/Frameworks" ipad/Tests/*.swift
