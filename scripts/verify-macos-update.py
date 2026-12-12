#!/usr/bin/env python3
"""Check Ashina's single-release Sparkle feed and final DMG against a trusted Info.plist.

Usage: python3 scripts/verify-macos-update.py appcast-v2.xml Ashina-X.Y.Z.dmg packaging/Info.plist
Works offline on macOS with the Xcode command line tools. No signing key is needed.
"""

import argparse
import base64
from pathlib import Path
import plistlib
import re
import subprocess
import sys
import xml.etree.ElementTree as ET


RELEASES = "https://github.com/gokcol/Ashina/releases"
SPARKLE = "{http://www.andymatuschak.org/xml-namespaces/sparkle}"
TRAILER = b"<!-- sparkle-signatures:\n"


def require(condition, message):
    if not condition:
        raise ValueError(message)


def check_base64(value, size, label):
    require(isinstance(value, str), f"Missing {label}")
    raw = base64.b64decode(value, validate=True)
    require(len(raw) == size and base64.b64encode(raw).decode() == value, f"Invalid {label}")
    return value


def signed_xml(data):
    # Only the Sparkle signature comment is outside the signed bytes. Do not
    # accept a signed prefix followed by extra XML, another trailer or junk.
    xml, marker, trailer = data.partition(TRAILER)
    match = re.fullmatch(rb"edSignature: (\S+)\nlength: ([0-9]+)\n-->\n", trailer)
    require(marker and match, "Missing or malformed Sparkle signature trailer")
    require(match[2] == str(len(xml)).encode(), "Signature does not cover the entire feed")
    return xml, check_base64(match[1].decode("ascii"), 64, "feed signature")


def one(parent, tag):
    elements = parent.findall(tag)
    require(len(elements) == 1, f"Expected exactly one {tag} element")
    return elements[0]


def verify(feed, dmg, plist):
    info = plistlib.loads(plist.read_bytes())
    version = info["CFBundleShortVersionString"]
    build = info["CFBundleVersion"]
    public_key = check_base64(info["SUPublicEDKey"], 32, "Sparkle public key")
    require(info["SUFeedURL"] == f"{RELEASES}/latest/download/{feed.name}",
            "Feed filename or GitHub repository does not match SUFeedURL")
    require(info["SURequireSignedFeed"] is True and info["SUVerifyUpdateBeforeExtraction"] is True,
            "The app must require a signed feed and verification before extraction")
    require(info["SUSignedFeedFailureExpirationInterval"] == 0, "Signed feed checks must not expire")
    require(dmg.name == f"Ashina-{version}.dmg", "DMG filename does not match app version")

    xml, feed_signature = signed_xml(feed.read_bytes())
    require(b"<!DOCTYPE" not in xml, "Unexpected document type in appcast")
    rss = ET.fromstring(xml)
    require(rss.tag == "rss", "Expected an RSS feed")
    item = one(one(rss, "channel"), "item")
    for tag, expected in (("shortVersionString", version), ("version", build),
                          ("minimumSystemVersion", info["LSMinimumSystemVersion"]),
                          ("hardwareRequirements", "arm64")):
        require(one(item, SPARKLE + tag).text == expected, f"Wrong sparkle:{tag} for app")
    enclosure = one(item, "enclosure")
    require(one(rss, ".//enclosure") is enclosure, "Unexpected nested enclosure")
    require(enclosure.get("url") == f"{RELEASES}/download/v{version}/{dmg.name}",
            "Wrong release URL for DMG")
    length = dmg.stat().st_size
    require(length > 0 and enclosure.get("length") == str(length), "DMG length mismatch")
    dmg_signature = check_base64(enclosure.get(SPARKLE + "edSignature"), 64, "DMG signature")

    # Feed exactly the bytes we parsed to CryptoKit. The helper independently
    # checks the actual bytes read from the DMG against the declared size.
    helper = Path(__file__).with_name("verify-update-signatures.swift")
    subprocess.run(["xcrun", "swift", str(helper), public_key, feed_signature,
                    dmg_signature, str(dmg), str(length)], input=xml, check=True)
    print(f"Verified signed feed and DMG for Ashina {version} (build {build}, {length} bytes)")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("feed", "dmg", "plist"):
        parser.add_argument(name, type=Path)
    args = parser.parse_args()
    try:
        verify(args.feed, args.dmg, args.plist)
    except subprocess.CalledProcessError:
        sys.exit("Mac update verification failed in the Swift signature check")
    except (OSError, ValueError, KeyError, TypeError, ET.ParseError, plistlib.InvalidFileException) as error:
        sys.exit(f"Mac update verification failed: {error}")
