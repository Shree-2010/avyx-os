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
  dpkg-query -W -f='${Package} ${Version}\n' gnome-shell mutter gjs python3-dbusmock 2>&1
  echo "== the extension files"
  ls -la "$EXT"
} >"$OUT/versions.txt" 2>&1
# how this GNOME Shell asks for the login manager (for the record)
gresource extract /usr/share/gnome-shell/org.gnome.Shell.src.gresource /org/gnome/shell/misc/loginManager.js 2>&1 | head -n 140 >"$OUT/loginManager.js.txt"

# GNOME Shell 48 always asks logind (systemd) for the session. This container has no systemd, so a private "system bus" is started and
# a mock of logind (python3-dbusmock) answers on it, with the session and the user object the shell looks for.
cat > /tmp/lab-system-bus.conf <<'EOF'
<!DOCTYPE busconfig PUBLIC "-//freedesktop//DTD D-Bus Bus Configuration 1.0//EN" "http://www.freedesktop.org/standards/dbus/1.0/busconfig.dtd">
<busconfig>
  <type>system</type>
  <listen>unix:path=/tmp/lab-system-bus</listen>
  <auth>EXTERNAL</auth>
  <policy context="default">
    <allow user="*"/>
    <allow own="*"/>
    <allow send_type="method_call"/>
    <allow send_type="signal"/>
    <allow send_type="method_return"/>
    <allow send_type="error"/>
    <allow receive_type="method_call"/>
    <allow receive_type="signal"/>
    <allow receive_type="method_return"/>
    <allow receive_type="error"/>
  </policy>
</busconfig>
EOF
dbus-daemon --config-file=/tmp/lab-system-bus.conf --fork --print-pid >/tmp/lab-system-bus.pid 2>"$OUT/system-bus.log"
sleep 1
chmod 777 /tmp/lab-system-bus 2>/dev/null
export DBUS_SYSTEM_BUS_ADDRESS=unix:path=/tmp/lab-system-bus
python3 -m dbusmock --system --template logind >"$OUT/logind-mock.log" 2>&1 &
sleep 4
LUID=$(id -u lab)
G="gdbus call --address $DBUS_SYSTEM_BUS_ADDRESS --dest org.freedesktop.login1 --object-path /org/freedesktop/login1"
{
  $G --method org.freedesktop.DBus.Mock.AddSeat seat0 2>&1
  $G --method org.freedesktop.DBus.Mock.AddSession c1 seat0 "$LUID" lab true 2>&1
  $G --method org.freedesktop.DBus.Mock.AddObject /org/freedesktop/login1/user/self org.freedesktop.login1.User \
     "{'Display': <('c1', objectpath '/org/freedesktop/login1/session/c1')>, 'State': <'active'>}" "[]" 2>&1
  # the mock (python3-dbusmock 0.34) fails in GetUser(uid): it adds a number to a text. Same answer, written correctly.
  $G --method org.freedesktop.DBus.Mock.AddMethod org.freedesktop.login1.Manager GetUser u o 'ret = "/org/freedesktop/login1/user/%d" % int(args[0])' 2>&1
  echo "GetUser($LUID) answers:"
  $G --method org.freedesktop.login1.Manager.GetUser "$LUID" 2>&1
} >"$OUT/logind-setup.log" 2>&1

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
