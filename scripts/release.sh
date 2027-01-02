#!/bin/sh
# Release Flint: bump the version, test, bundle, tag, publish a GitHub release.
#
# Usage: scripts/release.sh X.Y.Z notes.md
#   DRY_RUN=1  build and test only; the version bump is reverted, nothing is committed.
#   INSTALL=1  also replace /Applications/Flint.app with the build.
#   PUBLISH=0  commit and tag locally, no push and no GitHub release (office network).
set -eu
VERSION="${1:?usage: scripts/release.sh X.Y.Z notes.md}"
NOTES="${2:?usage: scripts/release.sh X.Y.Z notes.md}"
DRY_RUN="${DRY_RUN:-0}"
INSTALL="${INSTALL:-0}"
PUBLISH="${PUBLISH:-1}"
cd "$(dirname "$0")/.."

case "$VERSION" in [0-9]*.[0-9]*.[0-9]*) ;; *) echo "version must be X.Y.Z"; exit 1 ;; esac
if [ "$DRY_RUN" != 1 ] && [ -n "$(git status --porcelain)" ]; then
  echo "working tree is not clean; commit or stash first"; exit 1
fi

OLD_VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)"
sed -i '' "s/^version = \".*\"/version = \"$VERSION\"/" Cargo.toml
cargo test --quiet
scripts/bundle.sh "$VERSION"
# Installed copies accept an update only when it is signed by the same identity as they are.
codesign -dvv dist/Flint.app 2>&1 | grep -q "Authority=Flint Self-Signed" \
  || { echo "dist/Flint.app is not signed by 'Flint Self-Signed': installed copies would refuse it"; exit 1; }
ZIP="dist/Flint-$VERSION.zip"
rm -f "$ZIP"
ditto -c -k --sequesterRsrc --keepParent dist/Flint.app "$ZIP"

if [ "$INSTALL" = 1 ]; then
  rm -rf /Applications/Flint.app
  ditto dist/Flint.app /Applications/Flint.app
  echo "installed /Applications/Flint.app ($VERSION)"
fi

if [ "$DRY_RUN" = 1 ]; then
  # Put back only the version line: other uncommitted edits in Cargo.toml stay.
  sed -i '' "s/^version = \".*\"/version = \"$OLD_VERSION\"/" Cargo.toml
  # The build wrote the new version into the lock file too; left there, the next real release stops at "not clean".
  sed -i '' "/^name = \"flint\"$/{n;s/^version = \".*\"/version = \"$OLD_VERSION\"/;}" Cargo.lock
  echo "dry run: $ZIP built, version bump reverted"
  exit 0
fi

git add Cargo.toml Cargo.lock
# The first release may already carry this version (Cargo.toml set by hand): then there is no bump to commit.
if git diff --cached --quiet; then
  git commit --allow-empty -m "release: v$VERSION"
else
  git commit -m "release: v$VERSION"
fi
git tag "v$VERSION"
if [ "$PUBLISH" = 1 ]; then
  git push origin main "v$VERSION"
  gh release create "v$VERSION" "$ZIP" --repo vuhpquang/flint-terminal \
    --title "Flint $VERSION" --notes-file "$NOTES" --latest
  echo "published v$VERSION"
  # The release lives on GitHub now, so drop the local build and its cache (PUBLISH=0 keeps them for the later upload).
  rm -rf dist target || true
else
  echo "committed and tagged v$VERSION locally (PUBLISH=0): push and gh release later"
fi
