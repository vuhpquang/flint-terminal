#!/bin/sh
# Build the Linux packages of an existing release and attach them to it.
#
#   scripts/release-linux.sh v0.1.0
#
# Runs .github/workflows/linux.yml on the tag (test, build, .deb; installed and started on a clean Ubuntu 22.04 and 24.04),
# downloads the files, checks their checksums and uploads them to the GitHub release of the tag.
# Run it after scripts/release.sh has published the release. The Mac updater reads only the zip,
# so these extra files do not change what it sees.
set -eu
TAG="${1:?usage: scripts/release-linux.sh vX.Y.Z}"
REPO="vuhpquang/flint-terminal"
cd "$(dirname "$0")/.."

case "$TAG" in v[0-9]*.[0-9]*.[0-9]*) ;; *) echo "tag must be vX.Y.Z"; exit 1 ;; esac
gh release view "$TAG" --repo "$REPO" >/dev/null || { echo "release $TAG does not exist: run scripts/release.sh first"; exit 1; }

# Take only a run that starts after this dispatch: the run with the highest id that is newer than before.
BEFORE="$(gh run list --repo "$REPO" --workflow linux.yml --limit 1 --json databaseId -q '.[0].databaseId // 0')"
gh workflow run linux.yml --repo "$REPO" -f tag="$TAG"
RUN=""
for _ in $(seq 1 30); do
  CANDIDATE="$(gh run list --repo "$REPO" --workflow linux.yml --event workflow_dispatch --limit 1 --json databaseId -q '.[0].databaseId // 0')"
  if [ "$CANDIDATE" -gt "$BEFORE" ]; then RUN="$CANDIDATE"; break; fi
  sleep 4
done
[ -n "$RUN" ] || { echo "no new run started"; exit 1; }
echo "waiting for run $RUN"
gh run watch "$RUN" --repo "$REPO" --exit-status >/dev/null
echo "build finished: $(gh run view "$RUN" --repo "$REPO" --json url -q .url)"

WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT
# Only the packages of this release, and only the exact file names it should have.
gh run download "$RUN" --repo "$REPO" --name flint-linux --dir "$WORK"
VERSION="${TAG#v}"
for f in "flint-$VERSION-linux-x86_64.tar.gz" "flint-$VERSION-linux-x86_64.tar.gz.sha256" "flint_${VERSION}_amd64.deb" "flint_${VERSION}_amd64.deb.sha256"; do
  [ -f "$WORK/$f" ] || { echo "missing $f in the build artifact"; exit 1; }
done
DIR="$WORK"
(cd "$DIR" && sha256sum -c ./*.tar.gz.sha256 ./*.deb.sha256)
gh release upload "$TAG" --repo "$REPO" --clobber \
  "$DIR/flint-$VERSION-linux-x86_64.tar.gz" "$DIR/flint-$VERSION-linux-x86_64.tar.gz.sha256" \
  "$DIR/flint_${VERSION}_amd64.deb" "$DIR/flint_${VERSION}_amd64.deb.sha256"
echo "attached Linux packages to $TAG"
