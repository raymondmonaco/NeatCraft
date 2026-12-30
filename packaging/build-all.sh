#!/usr/bin/env bash
set -euo pipefail

# Packages already-built (or newly built) macOS, Windows x64, and Linux x86_64 installers into dist/.
APP_DIR="$(cd "$(dirname "$0")/.." && pwd)"
VERSION="$(grep -m1 '^version' "$APP_DIR/Cargo.toml" | cut -d'"' -f2)"

echo "==> 1. Packaging macOS (.app, .dmg, .pkg)..."
bash "$APP_DIR/packaging/macos/build-macos.sh"

echo "==> 2. Packaging Windows x64 (.zip & Setup.exe)..."
WIN_BIN="$APP_DIR/target/x86_64-pc-windows-gnu/release/neatcraft.exe"
if [ ! -f "$WIN_BIN" ]; then
  (cd "$APP_DIR" && CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER=x86_64-w64-mingw32-gcc cargo build --release --target x86_64-pc-windows-gnu)
fi
WIN_DIST="$APP_DIR/dist/windows"
mkdir -p "$WIN_DIST"
if command -v x86_64-w64-mingw32-strip >/dev/null 2>&1; then
  x86_64-w64-mingw32-strip -s "$WIN_BIN" || true
fi
cp "$WIN_BIN" "$WIN_DIST/neatcraft.exe"
rm -f "$WIN_DIST/NeatCraft-${VERSION}-Windows-x64-Portable.zip"
(cd "$WIN_DIST" && zip -q "$WIN_DIST/NeatCraft-${VERSION}-Windows-x64-Portable.zip" neatcraft.exe)
(cd "$APP_DIR/assets" && zip -q "$WIN_DIST/NeatCraft-${VERSION}-Windows-x64-Portable.zip" icon.ico)
if command -v makensis >/dev/null 2>&1; then
  (cd "$APP_DIR/packaging/windows" && makensis -V2 "-DVERSION=${VERSION}" "-DBIN_PATH=../../dist/windows/neatcraft.exe" neatcraft.nsi) || echo "NOTE: makensis skipped on host; portable Windows .exe and .zip are ready."
fi

echo "==> 3. Packaging Linux x86_64 (.tar.gz & .deb)..."
LIN_BIN="$APP_DIR/target/x86_64-unknown-linux-gnu/release/neatcraft"
if [ ! -f "$LIN_BIN" ]; then
  WRAP="/tmp/neatcraft-zig-linux-cc.sh"
  cat > "$WRAP" <<'EOF'
#!/bin/sh
args=""
for a in "$@"; do
  case "$a" in
    --target=*) ;;
    *) args="$args \"$(printf '%s' "$a" | sed 's/"/\\"/g')\"" ;;
  esac
done
eval "exec zig cc -target x86_64-linux-gnu.2.31 $args"
EOF
  chmod +x "$WRAP"
  (cd "$APP_DIR" && CC_x86_64_unknown_linux_gnu="$WRAP" AR_x86_64_unknown_linux_gnu="zig ar" CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_LINKER="$WRAP" cargo build --release --target x86_64-unknown-linux-gnu)
fi
LIN_DIST="$APP_DIR/dist/linux"
mkdir -p "$LIN_DIST"

# Portable tar.gz
STAGE="$LIN_DIST/neatcraft-${VERSION}-linux-x86_64"
rm -rf "$STAGE"
mkdir -p "$STAGE"
cp "$LIN_BIN" "$STAGE/neatcraft"
chmod 755 "$STAGE/neatcraft"
cp "$APP_DIR/assets/icon_256.png" "$STAGE/neatcraft.png"
cp "$APP_DIR/packaging/linux/neatcraft.desktop" "$STAGE/neatcraft.desktop"
cat > "$STAGE/install.sh" <<'EOF'
#!/usr/bin/env bash
set -e
DIR="$(cd "$(dirname "$0")" && pwd)"
mkdir -p "$HOME/.local/bin" "$HOME/.local/share/applications" "$HOME/.local/share/icons/hicolor/256x256/apps"
cp "$DIR/neatcraft" "$HOME/.local/bin/neatcraft"
chmod 755 "$HOME/.local/bin/neatcraft"
cp "$DIR/neatcraft.png" "$HOME/.local/share/icons/hicolor/256x256/apps/neatcraft.png"
sed "s|^Exec=.*|Exec=$HOME/.local/bin/neatcraft|" "$DIR/neatcraft.desktop" > "$HOME/.local/share/applications/neatcraft.desktop"
echo "Installed NeatCraft to $HOME/.local/bin/neatcraft"
EOF
chmod 755 "$STAGE/install.sh"
tar -czf "$LIN_DIST/NeatCraft-${VERSION}-Linux-x86_64.tar.gz" -C "$LIN_DIST" "neatcraft-${VERSION}-linux-x86_64"
rm -rf "$STAGE"

# Authentic Debian/Ubuntu .deb package (built cleanly with POSIX tar + ar, works on macOS too!)
DEB_TMP="$LIN_DIST/.deb-build"
rm -rf "$DEB_TMP"
mkdir -p "$DEB_TMP/data/usr/bin" "$DEB_TMP/data/usr/share/applications" "$DEB_TMP/data/usr/share/icons/hicolor/256x256/apps" "$DEB_TMP/ctrl"
cp "$LIN_BIN" "$DEB_TMP/data/usr/bin/neatcraft"
chmod 755 "$DEB_TMP/data/usr/bin/neatcraft"
cp "$APP_DIR/packaging/linux/neatcraft.desktop" "$DEB_TMP/data/usr/share/applications/neatcraft.desktop"
cp "$APP_DIR/assets/icon_256.png" "$DEB_TMP/data/usr/share/icons/hicolor/256x256/apps/neatcraft.png"
INSTALLED_KB=$(du -sk "$DEB_TMP/data" | awk '{print $1}')
cat > "$DEB_TMP/ctrl/control" <<EOF
Package: neatcraft
Version: ${VERSION}
Section: utils
Priority: optional
Architecture: amd64
Installed-Size: ${INSTALLED_KB}
Maintainer: NeatCraft <support@neatcraft.local>
Description: NeatCraft - Mac, Windows & Linux cleanup, Password Vault, Weather Studio, Window Manager, Capture Studio and live system monitor
EOF
printf "2.0\n" > "$DEB_TMP/debian-binary"
COPYFILE_DISABLE=1 tar --format=ustar -czf "$DEB_TMP/control.tar.gz" -C "$DEB_TMP/ctrl" ./control
COPYFILE_DISABLE=1 tar --format=ustar -czf "$DEB_TMP/data.tar.gz" -C "$DEB_TMP/data" ./usr
rm -f "$LIN_DIST/neatcraft_${VERSION}_amd64.deb"
python3 - "$DEB_TMP" "$LIN_DIST/neatcraft_${VERSION}_amd64.deb" <<'PY'
import os, sys, time
src, out = sys.argv[1], sys.argv[2]
now = str(int(time.time())).encode()
with open(out, "wb") as f:
    f.write(b"!<arch>\n")
    for name in ("debian-binary", "control.tar.gz", "data.tar.gz"):
        data = open(os.path.join(src, name), "rb").read()
        hdr = (
            name.encode().ljust(16, b" ")
            + now.ljust(12, b" ")
            + b"0     0     100644  "
            + str(len(data)).encode().ljust(10, b" ")
            + b"`\n"
        )
        f.write(hdr + data)
        if len(data) % 2 == 1:
            f.write(b"\n")
PY
rm -rf "$DEB_TMP"

echo "==> All three platform installables ready:"
ls -lh "$APP_DIR/neatcraft.dmg" "$APP_DIR/dist/macos/" "$APP_DIR/dist/windows/" "$APP_DIR/dist/linux/"
