#!/bin/sh
# Build a release binary and wrap it in Flint.app inside dist/.
# Usage: scripts/bundle.sh VERSION
set -eu
VERSION="${1:?usage: scripts/bundle.sh VERSION}"
cd "$(dirname "$0")/.."
# About shows the build number after the version: how many commits the build has.
BUILD="$(git rev-list --count HEAD)"
export FLINT_BUILD="$BUILD"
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
# The licences of the crates and the font ask for their texts to travel with the app.
cp LICENSE THIRD-PARTY-NOTICES.txt "$APP/Contents/Resources/"
sed -e "s/@VERSION@/$VERSION/g" -e "s/@BUILD@/$BUILD/g" scripts/Info.plist.in > "$APP/Contents/Info.plist"
# Sign with the stable self-signed identity. Installed copies only accept updates signed by the
# same identity, and an ad-hoc signature changes with every build (the designated requirement is
# the cdhash), so an ad-hoc build can never update an installed copy. Create it once:
# ~/.config/flint-signing/ (see CLAUDE.md). FLINT_SIGN_IDENTITY overrides the name.
IDENTITY="${FLINT_SIGN_IDENTITY:-Flint Self-Signed}"
if ! security find-identity -p codesigning | grep -q "\"$IDENTITY\""; then
  echo "error: signing identity '$IDENTITY' not in keychain (import ~/.config/flint-signing/flint-signing.p12)" >&2
  exit 1
fi
codesign --force --deep -s "$IDENTITY" "$APP"
codesign --verify --deep --strict "$APP"
echo "built $APP ($VERSION, build $BUILD)"
