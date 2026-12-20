#!/bin/bash
# Build EWITool2.app for a real iPad or iPhone, sign it for development and
# (optionally) install and launch it on a connected device.
#
#   rust/scripts/build-ios-device.sh          # build + sign the .app
#   rust/scripts/build-ios-device.sh --run    # also install on the iPad/iPhone and launch (log in this terminal)
#   DEVICE=<udid or name> rust/scripts/build-ios-device.sh --run
#   rust/scripts/build-ios-device.sh --appstore   # App Store / TestFlight .ipa
#
# --appstore signs with an "Apple Distribution" certificate and an App Store
# provisioning profile for exactly com.github.ericdano.ewitool2 (made on
# developer.apple.com, downloaded and double-clicked), raises the build number
# in ios-build-number, and writes target/ios/EWITool2-iOS-<version>-<build>.ipa
# for Transporter or `xcrun altool --upload-app`.
#
# Needs: rustup target add aarch64-apple-ios; the device connected, trusted and in
# Developer Mode; an "Apple Development" certificate and a team provisioning
# profile covering com.github.ericdano.ewitool2. Xcode makes both the first
# time it runs any app with that bundle ID (or a wildcard one) on the device with
# automatic signing (xcodebuild ... -allowProvisioningUpdates
# -allowProvisioningDeviceRegistration). Development profiles last one year.
#
# Overrides: IDENTITY (codesign identity), PROFILE (.mobileprovision path).
# Output: rust/target/ios/EWITool2.app
set -euo pipefail
MODE=dev
[ "${1:-}" = "--appstore" ] && MODE=appstore

cd "$(dirname "$0")/.."            # the rust/ workspace
NAME="EWITool2"
DISPLAY_NAME="EWITool2"          # home screen name (the store name is set in App Store Connect)
EXE=EWITool2
BIN=ewitool2
BUNDLE_ID=com.github.ericdano.ewitool2
TEAM=844722J2VJ
TARGET=aarch64-apple-ios
OUT=target/ios
APP="$OUT/$NAME.app"
META=$(cargo metadata --no-deps --format-version 1)
VERSION=$(grep -o '"name":"ewitool-app","version":"[^"]*"' <<<"$META" | sed 's/.*"version":"//; s/"$//')
[ -n "$VERSION" ] || { echo "Couldn't read the ewitool-app version" >&2; exit 1; }
# The iOS app has its own App Store version (CFBundleShortVersionString, in ios-version);
# the desktop apps keep the crate version.
IOS_VERSION=$(cat ios-version 2>/dev/null || echo "$VERSION")
VERSION=$IOS_VERSION

# Signing identity: the first "Apple Development" (or, for the App Store,
# "Apple Distribution") certificate in the keychain.
if [ "$MODE" = appstore ]; then KIND="Apple Distribution"; else KIND="Apple Development"; fi
IDENTITY=${IDENTITY:-$(security find-identity -v -p codesigning | grep -o "\"$KIND: [^\"]*\"" | head -1 | tr -d '"' || true)}
[ -n "$IDENTITY" ] || { echo "No $KIND certificate (see the comment at the top)" >&2; exit 1; }

# Provisioning profile: the newest one for our team whose app ID covers the bundle ID.
prof_key() { security cms -D -i "$1" 2>/dev/null | plutil -extract "$2" raw -o - - 2>/dev/null || true; }
# App Store profiles name exactly our app ID and list no devices.
is_store() { ! security cms -D -i "$1" 2>/dev/null | grep -q '<key>ProvisionedDevices</key>'; }
if [ -z "${PROFILE:-}" ]; then
  while IFS= read -r f; do
    app_id=$(prof_key "$f" Entitlements.application-identifier)
    if [ "$MODE" = appstore ]; then
      if [ "$app_id" = "$TEAM.$BUNDLE_ID" ] && is_store "$f"; then PROFILE=$f; break; fi
      continue
    fi
    case "$app_id" in
      "$TEAM.*"|"$TEAM.$BUNDLE_ID") if ! is_store "$f"; then PROFILE=$f; break; fi ;;
    esac
  done < <(ls -t "$HOME/Library/Developer/Xcode/UserData/Provisioning Profiles/"*.mobileprovision \
                 "$HOME/Library/MobileDevice/Provisioning Profiles/"*.mobileprovision 2>/dev/null || true)
fi
[ -n "${PROFILE:-}" ] || { echo "No provisioning profile for $TEAM.$BUNDLE_ID (see the comment at the top)" >&2; exit 1; }
echo "Signing with $IDENTITY, profile $(prof_key "$PROFILE" Name) (expires $(prof_key "$PROFILE" ExpirationDate))"

# Build number (CFBundleVersion): development builds use the version; App
# Store uploads need a new, higher number every time.
BUILD=$VERSION
if [ "$MODE" = appstore ]; then
  BUILD=$(( $(cat ios-build-number 2>/dev/null || echo 0) + 1 ))
  echo "$BUILD" >ios-build-number
fi

cargo build --release --bin "$BIN" --target "$TARGET"

rm -rf "$APP"
mkdir -p "$APP"
cp "target/$TARGET/release/$BIN" "$APP/$EXE"
cp "$PROFILE" "$APP/embedded.mobileprovision"
cp ewitool-app/assets/ios/PrivacyInfo.xcprivacy "$APP/"

# What Xcode records about the SDK and build machine; App Store Connect
# checks these.
SDK_VER=$(xcrun --sdk iphoneos --show-sdk-version)
SDK_BUILD=$(xcrun --sdk iphoneos --show-sdk-build-version)
XCODE_BUILD=$(xcodebuild -version | awk '/Build version/{print $3}')
XCODE_VER=$(xcodebuild -version | awk '/^Xcode/{split($2,v,"."); printf "%d", v[1]*100 + v[2]*10 + v[3]}')
OS_BUILD=$(sw_vers -buildVersion)

# Same as build-ios-sim.sh apart from the platform: iPhone and iPad, full screen,
# portrait and landscape (iPhone: not upside down), scene manifest (iOS 27 SDK), UILaunchScreen.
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
  <key>CFBundleVersion</key><string>$BUILD</string>
  <key>LSRequiresIPhoneOS</key><true/>
  <key>ITSAppUsesNonExemptEncryption</key><false/>
  <key>DTPlatformName</key><string>iphoneos</string>
  <key>DTPlatformVersion</key><string>$SDK_VER</string>
  <key>DTPlatformBuild</key><string>$SDK_BUILD</string>
  <key>DTSDKName</key><string>iphoneos$SDK_VER</string>
  <key>DTSDKBuild</key><string>$SDK_BUILD</string>
  <key>DTXcode</key><string>$XCODE_VER</string>
  <key>DTXcodeBuild</key><string>$XCODE_BUILD</string>
  <key>DTCompiler</key><string>com.apple.compilers.llvm.clang.1_0</string>
  <key>BuildMachineOSBuild</key><string>$OS_BUILD</string>
  <key>CFBundleSupportedPlatforms</key><array><string>iPhoneOS</string></array>
  <key>MinimumOSVersion</key><string>17.0</string>
  <key>UIDeviceFamily</key><array><integer>1</integer><integer>2</integer></array>
  <key>UIRequiredDeviceCapabilities</key><array><string>arm64</string></array>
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
scripts/ios-icon.sh "$APP" iphoneos

if [ "$MODE" = appstore ]; then
  GET_TASK="<false/>"
  BETA="  <key>beta-reports-active</key><true/>"
  STAMP=--timestamp
else
  GET_TASK="<true/>"
  BETA=""
  STAMP=--timestamp=none
fi
ENT=$(mktemp -t ewitool-entitlements).plist
cat >"$ENT" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>application-identifier</key><string>$TEAM.$BUNDLE_ID</string>
  <key>com.apple.developer.team-identifier</key><string>$TEAM</string>
  <key>get-task-allow</key>$GET_TASK
$BETA
</dict>
</plist>
EOF
codesign --force --sign "$IDENTITY" --entitlements "$ENT" --generate-entitlement-der "$STAMP" "$APP"
rm -f "$ENT"
echo "Built $APP ($VERSION, build $BUILD)"

if [ "$MODE" = appstore ]; then
  IPA="$OUT/EWITool2-iOS-$VERSION-$BUILD.ipa"
  STAGE=$(mktemp -d)
  mkdir "$STAGE/Payload"
  cp -R "$APP" "$STAGE/Payload/"
  rm -f "$IPA"
  (cd "$STAGE" && zip -qry app.ipa Payload)
  mv "$STAGE/app.ipa" "$IPA"
  rm -rf "$STAGE"
  echo "Wrote $IPA: upload it with Transporter (Mac App Store) or xcrun altool --upload-app"
  exit 0
fi

[ "${1:-}" = "--run" ] || exit 0

# The device: $DEVICE (UDID or name), else the first connected iPad or iPhone.
if [ -z "${DEVICE:-}" ]; then
  DEVICE=$(xcrun devicectl list devices 2>/dev/null | grep -E '(available|connected).*(iPad|iPhone).*physical' | head -1 \
           | grep -oE '[0-9A-F]{8}-[0-9A-F]{16}|[0-9A-F-]{36}' | head -1 || true)
fi
[ -n "$DEVICE" ] || { echo "No connected iPad or iPhone (xcrun devicectl list devices)" >&2; exit 1; }
xcrun devicectl device install app --device "$DEVICE" "$APP"
xcrun devicectl device process launch --terminate-existing --console --device "$DEVICE" "$BUNDLE_ID"
