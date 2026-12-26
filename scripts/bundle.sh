#!/bin/sh
# Build a release binary and wrap it in Flint.app inside dist/.
# Usage: scripts/bundle.sh VERSION
set -eu
VERSION="${1:?usage: scripts/bundle.sh VERSION}"
cd "$(dirname "$0")/.."
cargo build --release
APP=dist/Flint.app
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp target/release/flint "$APP/Contents/MacOS/flint"
# App icon: drawn by scripts/make-icon.swift, packed with iconutil.
ICON_DIR=dist/icon
rm -rf "$ICON_DIR" && mkdir -p "$ICON_DIR"
swift scripts/make-icon.swift "$ICON_DIR" >/dev/null
iconutil -c icns "$ICON_DIR/AppIcon.iconset" -o "$APP/Contents/Resources/AppIcon.icns"
sed "s/@VERSION@/$VERSION/g" scripts/Info.plist.in > "$APP/Contents/Info.plist"
# FLINT_SIGN_IDENTITY: the self-signed identity for releases (updates only install over
# a copy signed by the same identity). Without it the build is ad-hoc signed.
IDENTITY="${FLINT_SIGN_IDENTITY:--}"
if [ "$IDENTITY" = "-" ]; then
  echo "warning: ad-hoc signature; installed copies will refuse updates signed by another identity" >&2
fi
codesign --force --deep -s "$IDENTITY" "$APP"
codesign --verify --deep --strict "$APP"
echo "built $APP ($VERSION)"
