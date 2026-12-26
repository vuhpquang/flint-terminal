#!/bin/sh
# Build the Windows package of an existing release and attach it to the release.
#
#   scripts/release-windows.sh v0.2.0
#
# Runs .github/workflows/windows.yml on the tag, downloads the zip, checks its checksum and uploads
# it with its .sha256 file. Run it after scripts/release.sh has published the release.
set -eu
TAG="${1:?usage: scripts/release-windows.sh vX.Y.Z}"
REPO="vuhpquang/flint-terminal"
cd "$(dirname "$0")/.."

case "$TAG" in v[0-9]*.[0-9]*.[0-9]*) ;; *) echo "tag must be vX.Y.Z"; exit 1 ;; esac
gh release view "$TAG" --repo "$REPO" >/dev/null || { echo "release $TAG does not exist: run scripts/release.sh first"; exit 1; }

gh workflow run windows.yml --repo "$REPO" -f tag="$TAG"
sleep 10
RUN="$(gh run list --repo "$REPO" --workflow windows.yml --limit 1 --json databaseId -q '.[0].databaseId')"
echo "waiting for run $RUN"
gh run watch "$RUN" --repo "$REPO" --exit-status >/dev/null
echo "build finished: $(gh run view "$RUN" --repo "$REPO" --json url -q .url)"

WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT
gh run download "$RUN" --repo "$REPO" --dir "$WORK"
DIR="$(dirname "$(find "$WORK" -name '*.zip.sha256' | head -1)")"
(cd "$DIR" && sha256sum -c ./*.zip.sha256)
gh release upload "$TAG" --repo "$REPO" --clobber "$DIR"/*.zip "$DIR"/*.zip.sha256
echo "attached the Windows package to $TAG"
