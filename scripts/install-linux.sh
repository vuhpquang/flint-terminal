#!/bin/sh
# Install Flint for the current user on Linux x86_64 (no root needed):
#   ~/.local/bin/flint, a launcher entry and the icon.
#
#   curl -fsSL https://raw.githubusercontent.com/vuhpquang/flint-terminal/main/scripts/install-linux.sh | sh
#
# It takes flint-X.Y.Z-linux-x86_64.tar.gz from the newest release that has one (a version can be out for the Mac
# first), checks it against the .sha256 file
# published with it, and installs it. Ubuntu users can instead install the .deb from the same release
# with: sudo apt install ./flint_X.Y.Z_amd64.deb
# Remove with: sh install-linux.sh --uninstall
set -eu

REPO="vuhpquang/flint-terminal"
PREFIX="${HOME}/.local"

if [ "${1:-}" = "--uninstall" ]; then
  rm -f "$PREFIX/bin/flint" "$PREFIX/share/applications/flint.desktop" "$PREFIX/share/icons/hicolor/256x256/apps/flint.png"
  echo "Flint removed from $PREFIX."
  exit 0
fi

[ "$(uname -s)" = "Linux" ] || { echo "This installer is for Linux. On macOS, download Flint-X.Y.Z.zip from the release page." >&2; exit 1; }
[ "$(uname -m)" = "x86_64" ] || { echo "Only x86_64 is built for now ($(uname -m))." >&2; exit 1; }
for tool in curl tar sha256sum; do
  command -v "$tool" >/dev/null 2>&1 || { echo "Missing $tool." >&2; exit 1; }
done

# Newest first, so the first match is the newest Linux build.
API="https://api.github.com/repos/${REPO}/releases?per_page=30"
echo "Looking up the newest Flint release..."
JSON="$(curl -fsSL -H "Accept: application/vnd.github+json" "$API")"
URL="$(printf '%s' "$JSON" | grep -o '"browser_download_url": *"[^"]*linux-x86_64\.tar\.gz"' | head -1 | sed 's/.*"\(https[^"]*\)"/\1/')"
[ -n "$URL" ] || { echo "No release has a Linux build." >&2; exit 1; }

WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT
# Keep the file's own name: the .sha256 file names it.
FILE="$(basename "$URL")"
echo "Downloading $FILE..."
curl -fsSL -o "$WORK/$FILE" "$URL"
curl -fsSL -o "$WORK/$FILE.sha256" "${URL}.sha256"
(cd "$WORK" && sha256sum -c "$FILE.sha256" >/dev/null) || { echo "Checksum does not match. Nothing installed." >&2; exit 1; }
tar -xzf "$WORK/$FILE" -C "$WORK"
SRC="$(find "$WORK" -mindepth 1 -maxdepth 1 -type d | head -1)"

install -d "$PREFIX/bin" "$PREFIX/share/applications" "$PREFIX/share/icons/hicolor/256x256/apps"
install -m 755 "$SRC/flint" "$PREFIX/bin/flint"
install -m 644 "$SRC/flint.png" "$PREFIX/share/icons/hicolor/256x256/apps/flint.png"
# The launcher entry must start the installed binary, not whatever is on PATH.
sed "s|^Exec=.*|Exec=$PREFIX/bin/flint|" "$SRC/flint.desktop" > "$PREFIX/share/applications/flint.desktop"
command -v update-desktop-database >/dev/null 2>&1 && update-desktop-database "$PREFIX/share/applications" 2>/dev/null || true

echo "Flint installed to $PREFIX/bin/flint"
case ":$PATH:" in
  *":$PREFIX/bin:"*) ;;
  *) echo "Add $PREFIX/bin to your PATH to run 'flint' from a shell." ;;
esac
