#!/usr/bin/env bash
# Install the .deb on a clean Ubuntu, start Flint and use it like a person would. For CI (a throwaway container, as root):
# it installs packages. Called by .github/workflows/linux.yml.
#
#   scripts/try-linux.sh <flint_X.Y.Z_amd64.deb> [<flint-X.Y.Z-linux-x86_64.tar.gz>]
#
# A picture of the window and Flint's own output are left in shots/.
set -euo pipefail
DEB="$(realpath "$1")"
TARBALL="${2:+$(realpath "$2")}"
SHOTS="$PWD/shots"
PROOF="$(mktemp -d)/typed"
mkdir -p "$SHOTS"
export DEBIAN_FRONTEND=noninteractive
export FLINT_NO_TELEMETRY=1

step() { echo; echo "==> $*"; }
ok()   { echo "    ok: $*"; }
fail() { echo "::error::$*"; cat "$SHOTS/flint.log" 2>/dev/null || true; exit 1; }
# Packages are quiet unless they fail.
apt()  { apt-get "$@" > /tmp/apt.log 2>&1 || { tail -40 /tmp/apt.log; return 1; }; }

step "Installing on a clean $(. /etc/os-release; echo "$PRETTY_NAME")"
apt update
# Without the recommended packages: what Flint can't do without has to be in its own list.
apt install -y --no-install-recommends "$DEB"
[[ "$(dpkg-query -W -f '${Status}' flint)" == "install ok installed" ]] || fail "dpkg says: $(dpkg-query -W -f '${Status}' flint)"
for f in /usr/bin/flint /usr/share/applications/flint.desktop /usr/share/icons/hicolor/256x256/apps/flint.png; do
    [[ -s "$f" ]] || fail "$f is missing"
done
ok "flint $(dpkg-query -W -f '${Version}' flint), with its menu entry and icon"
if [[ -n "$TARBALL" ]]; then
    tar -xzf "$TARBALL" -C /tmp
    cmp "/tmp/$(basename "$TARBALL" .tar.gz)/flint" /usr/bin/flint || fail "the tar.gz holds another program than the .deb"
    ok "the tar.gz holds the same program"
fi

step "Starting it"
flint > "$SHOTS/without-screen.log" 2>&1 && fail "it says it ran without a screen" || ok "without a screen it ends by itself"
apt install -y --no-install-recommends xvfb openbox wmctrl xdotool imagemagick
export DISPLAY=:9
Xvfb :9 -screen 0 1440x900x24 > /dev/null 2>&1 & XVFB=$!
sleep 2
openbox > /dev/null 2>&1 & OPENBOX=$!
trap 'kill $OPENBOX $XVFB 2>/dev/null || true' EXIT
sleep 1
flint > "$SHOTS/flint.log" 2>&1 & APP=$!
window() { wmctrl -lp | awk -v pid="$APP" '$3 == pid { print $1; exit }'; }
for _ in $(seq 60); do
    [[ -z "$(window)" ]] || break
    kill -0 "$APP" 2>/dev/null || fail "Flint ended without a window"
    sleep 1
done
WINDOW="$(window)"
[[ -n "$WINDOW" ]] || fail "no window after a minute"
sleep 15
kill -0 "$APP" 2>/dev/null || fail "Flint ended within 15 s"
ok "up for 15 s"

step "Using it"
xdotool windowactivate --sync "$WINDOW"
xdotool type --delay 40 "echo hello from flint | tee $PROOF"
xdotool key Return
sleep 3
import -window root "$SHOTS/flint.png"
[[ "$(cat "$PROOF" 2>/dev/null)" == "hello from flint" ]] || fail "the command typed in the window did not run"
ok "a command typed in the window ran in its shell"
# An empty window has a handful of colours, a drawn one many.
COLOURS="$(identify -format '%k' "$SHOTS/flint.png")"
(( COLOURS > 100 )) || fail "the window is empty ($COLOURS colours)"
ok "the window is drawn ($COLOURS colours)"
! grep -i "panicked" "$SHOTS/flint.log" || fail "errors while running"

step "Quitting it"
wmctrl -ic "$WINDOW"
sleep 2
# It asks first; Enter is the highlighted button.
xdotool key Return
for _ in $(seq 20); do kill -0 "$APP" 2>/dev/null || break; sleep 1; done
! kill -0 "$APP" 2>/dev/null || { import -window root "$SHOTS/not-closed.png"; fail "still running 20 s after Quit"; }
wait "$APP" || fail "it ended with $?"
ok "quits cleanly"

apt remove -y flint
[[ ! -e /usr/bin/flint && ! -e /usr/share/applications/flint.desktop ]] || fail "files stayed after removing it"
ok "removed"
echo; echo "Flint passed."
