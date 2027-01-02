#!/bin/sh
# Build the Windows package of an existing release and attach it to the release.
#
#   scripts/release-windows.sh v0.2.0
#
# Runs .github/workflows/windows.yml on the tag (test, build, started on a clean runner), downloads the zip, checks its checksum and uploads
# it with its .sha256 file. Run it after scripts/release.sh has published the release.
set -eu
TAG="${1:?usage: scripts/release-windows.sh vX.Y.Z}"
REPO="vuhpquang/flint-terminal"
cd "$(dirname "$0")/.."

case "$TAG" in v[0-9]*.[0-9]*.[0-9]*) ;; *) echo "tag must be vX.Y.Z"; exit 1 ;; esac
gh release view "$TAG" --repo "$REPO" >/dev/null || { echo "release $TAG does not exist: run scripts/release.sh first"; exit 1; }

# Take only a run that starts after this dispatch: the run with the highest id that is newer than before.
BEFORE="$(gh run list --repo "$REPO" --workflow windows.yml --limit 1 --json databaseId -q '.[0].databaseId // 0')"
gh workflow run windows.yml --repo "$REPO" -f tag="$TAG"
RUN=""
for _ in $(seq 1 30); do
  CANDIDATE="$(gh run list --repo "$REPO" --workflow windows.yml --event workflow_dispatch --limit 1 --json databaseId -q '.[0].databaseId // 0')"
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
gh run download "$RUN" --repo "$REPO" --name flint-windows --dir "$WORK"
VERSION="${TAG#v}"
for f in "flint-$VERSION-windows-x86_64.zip" "flint-$VERSION-windows-x86_64.zip.sha256"; do
  [ -f "$WORK/$f" ] || { echo "missing $f in the build artifact"; exit 1; }
done
DIR="$WORK"
(cd "$DIR" && sha256sum -c "flint-$VERSION-windows-x86_64.zip.sha256")
gh release upload "$TAG" --repo "$REPO" --clobber "$DIR/flint-$VERSION-windows-x86_64.zip" "$DIR/flint-$VERSION-windows-x86_64.zip.sha256"
echo "attached the Windows package to $TAG"
