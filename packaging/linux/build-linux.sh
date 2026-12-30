#!/usr/bin/env bash
set -euo pipefail

# Builds Linux .deb, .tar.gz, and (if appimagetool is installed) .AppImage packages.
APP_DIR="$(cd "$(dirname "$0")/../.." && pwd)"
VERSION="$(grep -m1 '^version' "$APP_DIR/Cargo.toml" | cut -d'"' -f2)"
ARCH_RAW="$(uname -m)"
DEB_ARCH="amd64"
if [ "$ARCH_RAW" = "aarch64" ]; then DEB_ARCH="arm64"; fi
DIST="$APP_DIR/dist/linux"
mkdir -p "$DIST"

echo "==> Building NeatCraft release binary for Linux ($ARCH_RAW)..."
(cd "$APP_DIR" && cargo build --release)

echo "==> Creating portable tarball..."
TAR_STAGE="$DIST/neatcraft-${VERSION}-linux-${ARCH_RAW}"
rm -rf "$TAR_STAGE"
mkdir -p "$TAR_STAGE"
cp "$APP_DIR/target/release/neatcraft" "$TAR_STAGE/neatcraft"
cp "$APP_DIR/assets/icon.png" "$TAR_STAGE/neatcraft.png"
cp "$APP_DIR/packaging/linux/neatcraft.desktop" "$TAR_STAGE/neatcraft.desktop"
tar -czf "$DIST/NeatCraft-${VERSION}-Linux-${ARCH_RAW}.tar.gz" -C "$DIST" "neatcraft-${VERSION}-linux-${ARCH_RAW}"
rm -rf "$TAR_STAGE"

if command -v dpkg-deb >/dev/null 2>&1; then
  echo "==> Building Debian/Ubuntu .deb package..."
  DEB_ROOT="$DIST/.deb-root"
  rm -rf "$DEB_ROOT"
  mkdir -p "$DEB_ROOT/DEBIAN" \
           "$DEB_ROOT/usr/bin" \
           "$DEB_ROOT/usr/share/applications" \
           "$DEB_ROOT/usr/share/icons/hicolor/256x256/apps"
  cp "$APP_DIR/target/release/neatcraft" "$DEB_ROOT/usr/bin/neatcraft"
  chmod 755 "$DEB_ROOT/usr/bin/neatcraft"
  cp "$APP_DIR/packaging/linux/neatcraft.desktop" "$DEB_ROOT/usr/share/applications/neatcraft.desktop"
  cp "$APP_DIR/assets/icon_256.png" "$DEB_ROOT/usr/share/icons/hicolor/256x256/apps/neatcraft.png"
  cat > "$DEB_ROOT/DEBIAN/control" <<EOF
Package: neatcraft
Version: ${VERSION}
Section: utils
Priority: optional
Architecture: ${DEB_ARCH}
Maintainer: NeatCraft <support@neatcraft.local>
Description: NeatCraft - All-in-one system cleanup, protection, and live monitor
EOF
  dpkg-deb --build "$DEB_ROOT" "$DIST/neatcraft_${VERSION}_${DEB_ARCH}.deb"
  rm -rf "$DEB_ROOT"
fi

if command -v appimagetool >/dev/null 2>&1; then
  echo "==> Building AppImage..."
  APPDIR="$DIST/NeatCraft.AppDir"
  rm -rf "$APPDIR"
  mkdir -p "$APPDIR/usr/bin"
  cp "$APP_DIR/target/release/neatcraft" "$APPDIR/usr/bin/neatcraft"
  cp "$APP_DIR/assets/icon_256.png" "$APPDIR/neatcraft.png"
  cp "$APP_DIR/packaging/linux/neatcraft.desktop" "$APPDIR/neatcraft.desktop"
  cat > "$APPDIR/AppRun" <<'EOF'
#!/bin/sh
HERE="$(dirname "$(readlink -f "$0")")"
exec "$HERE/usr/bin/neatcraft" "$@"
EOF
  chmod +x "$APPDIR/AppRun"
  ARCH="$ARCH_RAW" appimagetool "$APPDIR" "$DIST/NeatCraft-${VERSION}-Linux-${ARCH_RAW}.AppImage"
  rm -rf "$APPDIR"
fi

echo "==> Linux packages in $DIST:"
ls -lh "$DIST"
