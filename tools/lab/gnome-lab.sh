#!/bin/bash
# gnome-lab: the real GNOME Shell of Debian 13 (the desktop of the AVYX live session) on a virtual display, with the AVYX top bar
# extension from this repository. Two passes click every button of the top bar:
#   1. the extension's own self test (a virtual mouse inside the shell; the same code the ISO test uses),
#   2. xdotool (real X mouse events from outside the shell).
# It is run twice: first with the OLD behaviour (menus filled after they open, which GNOME never lets happen), to show that the
# cause found is the real one, then with the fixed extension. The exit code is 0 only when, with the fixed extension, every
# visible button opened its menu in both passes.
# Pictures and logs go to the output folder.
# Usage (as root, inside a debian:trixie container with the packages of the workflow): gnome-lab.sh <repository folder> <output folder>
set -u
REPO="${1:?repository folder}"
OUT="${2:?output folder}"
mkdir -p "$OUT"
chmod 777 "$OUT"

EXT=/usr/share/gnome-shell/extensions/avyx-mac@avyx.os
SRC="$REPO/config/includes.chroot_after_packages/usr/share/gnome-shell/extensions/avyx-mac@avyx.os"
mkdir -p "$EXT"
cp "$SRC"/* "$EXT"/
: > /run/avyx-ci          # the self test of the extension answers only where this file exists (the build machine)
chmod 644 /run/avyx-ci
id lab >/dev/null 2>&1 || useradd -m -s /bin/bash lab
dbus-uuidgen --ensure 2>/dev/null
install -m 755 "$REPO/tools/lab/gnome-lab-session.sh" /tmp/gnome-lab-session.sh
install -m 644 "$REPO/tools/lab/gnome-lab-legacy.py" /tmp/gnome-lab-legacy.py

{
  echo "== versions"
  dpkg-query -W -f='${Package} ${Version}\n' gnome-shell mutter gjs 2>&1
  echo "== the extension files"
  ls -la "$EXT"
} >"$OUT/versions.txt" 2>&1

# 1. the OLD behaviour
python3 /tmp/gnome-lab-legacy.py "$EXT/extension.js"
runuser -u lab -- dbus-run-session -- bash /tmp/gnome-lab-session.sh "$OUT/old-behaviour" 78
echo "old behaviour: $(tail -n 1 "$OUT/old-behaviour/summary.txt" 2>/dev/null)"

# 2. the fixed extension
cp "$SRC"/* "$EXT"/
runuser -u lab -- dbus-run-session -- bash /tmp/gnome-lab-session.sh "$OUT/fixed" 77
rc=$?
echo "fixed extension: $(tail -n 1 "$OUT/fixed/summary.txt" 2>/dev/null)"
if grep -q '^RESULT=PASS' "$OUT/old-behaviour/summary.txt" 2>/dev/null; then
  echo "NOTE: the old code passed too, so the empty menu was NOT the (only) cause"
fi
echo "session script exit code: $rc"
exit "$rc"
