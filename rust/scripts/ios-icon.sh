#!/bin/bash
# Compile the iPad/iPhone app icon into an .app bundle: Assets.car plus the icon
# keys merged into its Info.plist. Used by build-ios-device.sh and
# build-ios-sim.sh after they write the Info.plist.
#
#   scripts/ios-icon.sh "path/to/App.app" iphoneos|iphonesimulator
#
# Source: ewitool-app/assets/icons/logo-ios.png (1024 px, opaque, full
# bleed; made by scripts/make-icons.py).
set -euo pipefail
APP=$1
PLATFORM=$2
ICON="$(dirname "$0")/../ewitool-app/assets/icons/logo-ios.png"
TMP=$(mktemp -d)
trap 'rm -rf "$TMP"' EXIT
SET="$TMP/Assets.xcassets/AppIcon.appiconset"
mkdir -p "$SET"
cp "$ICON" "$SET/icon.png"
echo '{"info":{"author":"xcode","version":1}}' >"$TMP/Assets.xcassets/Contents.json"
cat >"$SET/Contents.json" <<'JSON'
{
  "images": [{ "filename": "icon.png", "idiom": "universal", "platform": "ios", "size": "1024x1024" }],
  "info": { "author": "xcode", "version": 1 }
}
JSON
xcrun actool "$TMP/Assets.xcassets" --compile "$APP" --platform "$PLATFORM" \
  --minimum-deployment-target 17.0 --target-device iphone --target-device ipad --app-icon AppIcon \
  --output-partial-info-plist "$TMP/partial.plist" >/dev/null
/usr/libexec/PlistBuddy -c "Merge $TMP/partial.plist" "$APP/Info.plist" >/dev/null
