#!/usr/bin/env bash
# Local and signed releases must declare the same version and LAN permissions.
set -euo pipefail
APP="${1:?Pass the path to KingfisherPet.app}"
APP_VER="$(cat VERSION)"
if ! [[ "$APP_VER" =~ ^([0-9]+)\.([0-9]{1,2})\.([0-9]{1,2})$ ]]; then
    echo "Unexpected VERSION ($APP_VER)" >&2
    exit 1
fi
BUILD_NO=$(( 10#${BASH_REMATCH[1]} * 10000 + 10#${BASH_REMATCH[2]} * 100 + 10#${BASH_REMATCH[3]} ))
cat > "$APP/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>翡 · KingfisherPet</string>
  <key>CFBundleDisplayName</key><string>翡</string>
  <key>CFBundleIdentifier</key><string>com.hizml.kingfisher-pet</string>
  <key>CFBundleVersion</key><string>${BUILD_NO}</string>
  <key>CFBundleShortVersionString</key><string>${APP_VER}</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleSignature</key><string>????</string>
  <key>CFBundleExecutable</key><string>KingfisherPet</string>
  <key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
  <key>LSMinimumSystemVersion</key><string>13.0</string>
  <key>NSLocalNetworkUsageDescription</key><string>开启邻居后，翡会在同一局域网寻找其他翠鸟，配对后可以串门、对唱和送鱼。</string>
  <key>NSBonjourServices</key><array><string>_kingfisherpet._tcp</string></array>
  <key>LSUIElement</key><true/>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSPrincipalClass</key><string>NSApplication</string>
  <key>CFBundleDevelopmentRegion</key><string>zh-Hans</string>
  <key>CFBundleLocalizations</key>
  <array>
    <string>zh-Hans</string>
    <string>en</string>
  </array>
  <key>CFBundleIconFile</key><string>AppIcon</string>
</dict>
</plist>
PLIST
plutil -lint "$APP/Contents/Info.plist"
