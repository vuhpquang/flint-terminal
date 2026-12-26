#!/bin/sh
# Build the Linux packages of an existing release and attach them to it.
#
#   scripts/release-linux.sh v0.1.0
#
# Runs .github/workflows/linux.yml on the tag (test, build, .deb, apt install check on Ubuntu 24.04),
# downloads the files, checks their checksums and uploads them to the GitHub release of the tag.
# Run it after scripts/release.sh has published the release. The Mac updater reads only the zip,
# so these extra files do not change what it sees.
set -eu
TAG="${1:?usage: scripts/release-linux.sh vX.Y.Z}"
REPO="vuhpquang/flint-terminal"
cd "$(dirname "$0")/.."

case "$TAG" in v[0-9]*.[0-9]*.[0-9]*) ;; *) echo "tag must be vX.Y.Z"; exit 1 ;; esac
gh release view "$TAG" --repo "$REPO" >/dev/null || { echo "release $TAG does not exist: run scripts/release.sh first"; exit 1; }

gh workflow run linux.yml --repo "$REPO" -f tag="$TAG"
sleep 10
RUN="$(gh run list --repo "$REPO" --workflow linux.yml --limit 1 --json databaseId -q '.[0].databaseId')"
echo "waiting for run $RUN"
gh run watch "$RUN" --repo "$REPO" --exit-status >/dev/null
echo "build finished: $(gh run view "$RUN" --repo "$REPO" --json url -q .url)"

WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT
gh run download "$RUN" --repo "$REPO" --dir "$WORK"
# gh puts each artifact in its own folder; find the one with the packages.
DIR="$(dirname "$(find "$WORK" -name '*.deb.sha256' | head -1)")"
(cd "$DIR" && sha256sum -c ./*.tar.gz.sha256 ./*.deb.sha256)
gh release upload "$TAG" --repo "$REPO" --clobber \
  "$DIR"/*.tar.gz "$DIR"/*.tar.gz.sha256 "$DIR"/*.deb "$DIR"/*.deb.sha256
echo "attached Linux packages to $TAG"
