#!/bin/sh
set -eu
repo=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)
apk=${1:-"$repo/android/app/build/outputs/apk/release/app-release-unsigned.apk"}
keys="$repo/android/.signing"
keystore=${ASHINA_ANDROID_KEYSTORE:-"$keys/ashina-local.p12"}
password=${ASHINA_ANDROID_KEYSTORE_PASSWORD_FILE:-"$keys/ashina-local.password"}
alias=${ASHINA_ANDROID_KEY_ALIAS:-ashina-local}
sdk=${ANDROID_HOME:-${ANDROID_SDK_ROOT:?Set ANDROID_HOME to the Android SDK directory}}
bin="$sdk/build-tools/36.0.0"

if [ "$#" -ge 2 ]; then
    output=$2
else
    version=$("$bin/aapt" dump badging "$apk" | sed -n "s/^package:.* versionName='\([^']*\)'.*/\1/p")
    case $version in ''|*[!0-9.]*) echo "Expected a numeric APK version." >&2; exit 1;; esac
    output="$repo/artifacts/android-$version/Ashina-Android-$version-arm64.apk"
fi

if [ ! -f "$keystore" ] || [ ! -f "$password" ]; then
    echo "Provide an existing signing keystore and its password file." >&2
    exit 1
fi

mkdir -p "$(dirname "$output")"
staging=$(mktemp -d "$(dirname "$output")/.ashina-sign.XXXXXX")
trap 'rm -rf -- "$staging"' EXIT
"$bin/zipalign" -P 16 -f 4 "$apk" "$staging/aligned.apk"
"$bin/apksigner" sign --ks "$keystore" --ks-key-alias "$alias" \
    --ks-pass "file:$password" --out "$staging/signed.apk" "$staging/aligned.apk"
"$bin/apksigner" verify --verbose --print-certs "$staging/signed.apk"
"$bin/zipalign" -c -P 16 4 "$staging/signed.apk"
"$bin/aapt" dump badging "$staging/signed.apk" > "$staging/badging.txt"
grep -E "^native-code: 'arm64-v8a'[[:space:]]*$" "$staging/badging.txt"
mv "$staging/signed.apk" "$output"
(cd "$(dirname "$output")" && shasum -a 256 "$(basename "$output")" > "$(basename "$output").sha256")
