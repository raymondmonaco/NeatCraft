#!/usr/bin/env bash
set -euo pipefail

# Builds NeatCraft.app, NeatCraft-<ver>-macOS-<arch>.dmg, and NeatCraft-<ver>-macOS-<arch>.pkg
APP_DIR="$(cd "$(dirname "$0")/../.." && pwd)"
VERSION="$(grep -m1 '^version' "$APP_DIR/Cargo.toml" | cut -d'"' -f2)"
ARCH="$(uname -m)"
DIST="$APP_DIR/dist/macos"
BUNDLE="$DIST/NeatCraft.app"

echo "==> Building NeatCraft release binary ($ARCH)..."
(cd "$APP_DIR" && cargo build --release)

echo "==> Assembling NeatCraft.app..."
rm -rf "$BUNDLE"
mkdir -p "$BUNDLE/Contents/MacOS" "$BUNDLE/Contents/Resources"
cp "$APP_DIR/target/release/neatcraft" "$BUNDLE/Contents/MacOS/neatcraft"
chmod +x "$BUNDLE/Contents/MacOS/neatcraft"
cp "$APP_DIR/assets/NeatCraft.icns" "$BUNDLE/Contents/Resources/NeatCraft.icns"

cat > "$BUNDLE/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key>
  <string>NeatCraft</string>
  <key>CFBundleDisplayName</key>
  <string>NeatCraft</string>
  <key>CFBundleIdentifier</key>
  <string>com.neatcraft.app</string>
  <key>CFBundleVersion</key>
  <string>${VERSION}</string>
  <key>CFBundleShortVersionString</key>
  <string>${VERSION}</string>
  <key>CFBundleExecutable</key>
  <string>neatcraft</string>
  <key>CFBundleIconFile</key>
  <string>NeatCraft.icns</string>
  <key>CFBundlePackageType</key>
  <string>APPL</string>
  <key>LSMinimumSystemVersion</key>
  <string>12.0</string>
  <key>NSHighResolutionCapable</key>
  <true/>
</dict>
</plist>
EOF

xattr -cr "$BUNDLE"
codesign --force --deep --sign - "$BUNDLE"

echo "==> Creating macOS .dmg installer..."
DMG="$DIST/NeatCraft-${VERSION}-macOS-${ARCH}.dmg"
SHORT_DMG="$APP_DIR/neatcraft.dmg"
STAGE="$DIST/.dmg-stage"
rm -rf "$STAGE" "$DMG" "$SHORT_DMG"
mkdir -p "$STAGE"
cp -R "$BUNDLE" "$STAGE/NeatCraft.app"
ln -s /Applications "$STAGE/Applications"
hdiutil create -volname "NeatCraft" -srcfolder "$STAGE" -ov -format UDZO "$DMG" >/dev/null
cp "$DMG" "$SHORT_DMG"
cp "$DMG" "$DIST/neatcraft.dmg"
rm -rf "$STAGE"

echo "==> Creating macOS .pkg installer..."
PKG="$DIST/NeatCraft-${VERSION}-macOS-${ARCH}.pkg"
rm -f "$PKG"
pkgbuild \
  --component "$BUNDLE" \
  --install-location "/Applications" \
  --identifier "com.neatcraft.app" \
  --version "$VERSION" \
  "$PKG" >/dev/null

echo "==> Done! macOS installables created in $DIST:"
ls -lh "$DMG" "$PKG"
