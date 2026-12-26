#!/bin/sh
# Build a release binary and wrap it in Flint.app inside dist/.
# Usage: scripts/bundle.sh VERSION
set -eu
VERSION="${1:?usage: scripts/bundle.sh VERSION}"
cd "$(dirname "$0")/.."
cargo build --release
APP=dist/Flint.app
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS"
cp target/release/flint "$APP/Contents/MacOS/flint"
sed "s/@VERSION@/$VERSION/g" scripts/Info.plist.in > "$APP/Contents/Info.plist"
# Ad-hoc signature: enough for the updater check, not notarized.
codesign --force --deep -s - "$APP"
codesign --verify --deep --strict "$APP"
echo "built $APP ($VERSION)"
