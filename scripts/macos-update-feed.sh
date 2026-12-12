#!/bin/sh
# Prepare the GitHub release's signed Sparkle feed. Never uploads anything.
# Use --preflight to check signing access before building the app.
# Call after signing/notarizing the final DMG: <dmg> <output-directory>.
set -eu
cd "$(dirname "$0")/.."
expected=2
if [ "${1:-}" = --preflight ]; then expected=1; fi
if [ "$#" -ne "$expected" ]; then
    echo "Usage: $0 --preflight | <dmg> <output-directory>" >&2
    exit 2
fi
# Older Macs pin a different key. Keep their final signed feed byte-for-byte
# intact and never publish a signature from the new key at the old URL.
feed=appcast-v2.xml
legacy=packaging/legacy-appcast.xml
url=$(/usr/libexec/PlistBuddy -c 'Print SUFeedURL' packaging/Info.plist)
if [ "$url" != "https://github.com/gokcol/Ashina/releases/latest/download/$feed" ]; then
    echo "Unexpected Sparkle feed URL" >&2
    exit 1
fi
printf '%s  %s\n' 5d4c88baf5c38efb6769866e36938962a8873527094ef51eb178a355a07d8e8d "$legacy" | shasum -a 256 -c -
sparkle=$(sh scripts/prepare-sparkle.sh)
public=$(/usr/libexec/PlistBuddy -c 'Print SUPublicEDKey' packaging/Info.plist)
sparkle_sign() {
    python3 scripts/sparkle-sign.py --sparkle-root "$sparkle" --public-key "$public" "$@"
}
if [ "$1" = --preflight ]; then
    sparkle_sign preflight
    exit 0
fi
dmg=$1
out=$2
version=$(/usr/libexec/PlistBuddy -c 'Print CFBundleShortVersionString' packaging/Info.plist)
mkdir -p "$out"
stage=$(mktemp -d "$out/.feed.XXXXXX")
trap 'rm -rf "$stage"' EXIT HUP INT TERM
name=$(basename "$dmg")
cp "$dmg" "$stage/$name"
python3 - "$version" "$stage/${name%.dmg}.md" <<'PY'
import json, sys
from pathlib import Path
version, output = sys.argv[1:]
log = json.loads(Path('changelog.json').read_text())
notes = next(n for n in log['releases'] if n['version'] == version)
Path(output).write_text('# Version ' + version + '\n\n' + '\n'.join('- ' + x for x in notes['changes']) + '\n')
PY
sparkle_sign generate_appcast -o "$stage/$feed" --embed-release-notes \
    --download-url-prefix "https://github.com/gokcol/Ashina/releases/download/v$version/" \
    --full-release-notes-url https://github.com/gokcol/Ashina/releases \
    "$stage"
sparkle_sign sign_update --verify "$stage/$feed"
python3 -B scripts/verify-macos-update.py "$stage/$feed" "$dmg" packaging/Info.plist
cp "$stage/$feed" "$out/$feed"
cp "$legacy" "$out/appcast.xml"
echo "Upload $feed and the preserved appcast.xml with the final DMG from $out"
