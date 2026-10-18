#!/bin/sh
# Builds a self-contained AppImage from a release build.
#
# Requires `linuxdeploy` on PATH (https://github.com/linuxdeploy/linuxdeploy):
#   wget -O linuxdeploy https://github.com/linuxdeploy/linuxdeploy/releases/latest/download/linuxdeploy-x86_64.AppImage
#   chmod +x linuxdeploy
#
# Usage (from the repo root, after `cargo build --release`):
#   ./packaging/appimage/build.sh
set -eu

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
APPDIR="$ROOT/packaging/appimage/AppDir"

rm -rf "$APPDIR"
mkdir -p "$APPDIR/usr/bin" "$APPDIR/usr/share/applications" "$APPDIR/usr/share/icons/hicolor/256x256/apps"

cp "$ROOT/target/release/diver-down" "$APPDIR/usr/bin/"
cp "$ROOT/packaging/linux/diver-down.desktop" "$APPDIR/usr/share/applications/"
# Supply your own icon here; linuxdeploy requires one to build successfully.
# cp "$ROOT/packaging/linux/diver-down.png" \
#    "$APPDIR/usr/share/icons/hicolor/256x256/apps/diver-down.png"

cd "$ROOT/packaging/appimage"
linuxdeploy --appdir AppDir --output appimage \
    --desktop-file AppDir/usr/share/applications/diver-down.desktop

echo "AppImage built in $(pwd)"
