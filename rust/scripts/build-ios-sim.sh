#!/bin/bash
# Build EWITool2.app for the iPad/iPhone simulator and (optionally) run it.
#
#   rust/scripts/build-ios-sim.sh          # build the .app
#   rust/scripts/build-ios-sim.sh --run    # also boot an iPad simulator, install, launch
#   IPAD="iPad Pro 13-inch" rust/scripts/build-ios-sim.sh --run
#   IPAD="iPhone 18 Pro" rust/scripts/build-ios-sim.sh --run   # any simulator name
#
# Needs: rustup target add aarch64-apple-ios-sim, and Xcode's iOS simulator
# (sudo xcodebuild -runFirstLaunch; xcodebuild -downloadPlatform iOS).
# Experimental: file dialogs do nothing on iOS yet.
#
# Output: rust/target/ios-sim/EWITool2.app
set -euo pipefail

cd "$(dirname "$0")/.."            # the rust/ workspace
NAME="EWITool2"
DISPLAY_NAME="EWITool2"          # home screen name (the store name is set in App Store Connect)
EXE=EWITool2
BIN=ewitool2
BUNDLE_ID=com.github.ericdano.ewitool2
TARGET=aarch64-apple-ios-sim
OUT=target/ios-sim
APP="$OUT/$NAME.app"
META=$(cargo metadata --no-deps --format-version 1)
VERSION=$(grep -o '"name":"ewitool-app","version":"[^"]*"' <<<"$META" | sed 's/.*"version":"//; s/"$//')
[ -n "$VERSION" ] || { echo "Couldn't read the ewitool-app version" >&2; exit 1; }

cargo build --release --bin "$BIN" --target "$TARGET"

rm -rf "$APP"
mkdir -p "$APP"
cp "target/$TARGET/release/$BIN" "$APP/$EXE"

# iPad and iPhone, full screen, portrait and landscape. The scene manifest is required by the
# iOS 27 SDK (see vendor/winit). UILaunchScreen (even empty) makes iOS
# use the real screen size instead of a letterboxed legacy mode.
cat >"$APP/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>$NAME</string>
  <key>CFBundleDisplayName</key><string>$DISPLAY_NAME</string>
  <key>CFBundleExecutable</key><string>$EXE</string>
  <key>CFBundleIdentifier</key><string>$BUNDLE_ID</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$VERSION</string>
  <key>CFBundleVersion</key><string>$VERSION</string>
  <key>CFBundleSupportedPlatforms</key><array><string>iPhoneSimulator</string></array>
  <key>MinimumOSVersion</key><string>17.0</string>
  <key>UIDeviceFamily</key><array><integer>1</integer><integer>2</integer></array>
  <key>UIRequiresFullScreen</key><true/>
  <key>UILaunchScreen</key><dict/>
  <key>UIApplicationSceneManifest</key>
  <dict>
    <key>UIApplicationSupportsMultipleScenes</key><false/>
    <key>UISceneConfigurations</key>
    <dict>
      <key>UIWindowSceneSessionRoleApplication</key>
      <array>
        <dict><key>UISceneConfigurationName</key><string>Default Configuration</string></dict>
      </array>
    </dict>
  </dict>
  <key>UIStatusBarHidden</key><true/>
  <key>UIViewControllerBasedStatusBarAppearance</key><false/>
  <key>UISupportedInterfaceOrientations</key>
  <array>
    <string>UIInterfaceOrientationPortrait</string>
    <string>UIInterfaceOrientationLandscapeLeft</string>
    <string>UIInterfaceOrientationLandscapeRight</string>
  </array>
  <key>UISupportedInterfaceOrientations~ipad</key>
  <array>
    <string>UIInterfaceOrientationPortrait</string>
    <string>UIInterfaceOrientationPortraitUpsideDown</string>
    <string>UIInterfaceOrientationLandscapeLeft</string>
    <string>UIInterfaceOrientationLandscapeRight</string>
  </array>
  <key>NSBluetoothAlwaysUsageDescription</key>
  <string>Connects to Bluetooth MIDI adapters such as the Xvive MD1 to talk to your EWI.</string>
  <key>UIFileSharingEnabled</key><true/>
  <key>LSSupportsOpeningDocumentsInPlace</key><true/>
</dict>
</plist>
EOF
scripts/ios-icon.sh "$APP" iphonesimulator
codesign --force --sign - "$APP" >/dev/null
echo "Built $APP ($VERSION)"

[ "${1:-}" = "--run" ] || exit 0

# Boot the iPad simulator named by $IPAD (default iPad Air 11-inch), or any iPad.
IPAD=${IPAD:-iPad Air 11-inch}
uuid() { grep -F "$1" | head -1 | grep -o '[0-9A-F-]\{36\}' || true; }
LIST=$(xcrun simctl list devices available)
DEV=$(uuid "$IPAD" <<<"$LIST")
[ -n "$DEV" ] || DEV=$(uuid "iPad" <<<"$LIST")
[ -n "$DEV" ] || { echo "No iPad simulator found (xcodebuild -downloadPlatform iOS)" >&2; exit 1; }
grep -F "$DEV" <<<"$LIST" | grep -q Booted || xcrun simctl boot "$DEV"
open "$(xcode-select -p)/Applications/Simulator.app" || true   # the window is optional
xcrun simctl install "$DEV" "$APP"
xcrun simctl launch --console-pty "$DEV" "$BUNDLE_ID"
