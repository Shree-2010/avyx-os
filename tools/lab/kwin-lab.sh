#!/bin/bash
# LAB: do KDE's Magic Lamp and Wobbly Windows load in KWin (Wayland) on a software OpenGL device, and does the first-run step of the image
# (liquid_motion() of config/includes.chroot_after_packages/usr/libexec/avyx-kde-firstrun, taken out of that file and run unchanged) keep them?
# It starts a real kwin_wayland with the virtual backend as a normal user, on Mesa's software renderer, asks it over D-Bus what it composes with,
# runs the function and records what happened. Evidence goes to $OUT. Run as root inside a Debian container that has kwin-wayland installed.
set -u
OUT="${OUT:-$PWD/out}"; mkdir -p "$OUT"
SRC="$(cd "$(dirname "$0")/../.." && pwd)/config/includes.chroot_after_packages/usr/libexec/avyx-kde-firstrun"
id tester >/dev/null 2>&1 || useradd -m -s /bin/bash tester
chmod 755 "$OUT"

# the function, as it is in the image
awk '/^liquid_motion\(\)/,/^}/' "$SRC" > /tmp/liquid_motion.sh
[ -s /tmp/liquid_motion.sh ] || { echo "liquid_motion() not found in $SRC" | tee "$OUT/ERROR.txt"; exit 1; }
chmod 644 /tmp/liquid_motion.sh

cat > /tmp/kwin-inner.sh <<'INNER'
#!/bin/bash
# runs inside the KWin session (as the program that --exit-with-session waits for)
MODE="$1"; OUT="$2"
R="$OUT/$MODE"; mkdir -p "$R"
d() { dbus-send --session --print-reply --dest=org.kde.KWin "$@" 2>&1; }
# wait for KWin's D-Bus name
for i in $(seq 1 60); do
  d /KWin org.freedesktop.DBus.Peer.Ping >/dev/null && break; sleep 1
done
sleep 3
{
  echo "== KWin version";                d /KWin org.kde.KWin.supportInformation | head -60
} > "$R/support-information.txt" 2>&1
{
  echo "== compositing properties"
  d /Compositor org.freedesktop.DBus.Properties.GetAll string:org.kde.kwin.Compositing
  echo "== loaded effects before"
  d /Effects org.freedesktop.DBus.Properties.Get string:org.kde.kwin.Effects string:loadedEffects
} > "$R/compositing-before.txt" 2>&1
# the real function, with its two helpers stubbed
export HOME="$R/home"; mkdir -p "$HOME/.config/avyx"
say() { echo "say: $*"; }
unset AVYX_FIRSTRUN_NO_RESTART
. /tmp/liquid_motion.sh
{
  echo "kwin_wayland pid before: $(pgrep -u "$(id -u)" -x kwin_wayland | head -1)"
  liquid_motion
  echo "kwin_wayland pid after:  $(pgrep -u "$(id -u)" -x kwin_wayland | head -1)"
} > "$R/liquid-motion-output.txt" 2>&1
{
  echo "== ~/.config/avyx/kde-liquid-motion"; cat "$HOME/.config/avyx/kde-liquid-motion" 2>&1
  echo "== kwinrc [Plugins]";                  grep -A30 '^\[Plugins\]' "$HOME/.config/kwinrc" 2>&1 | head -12
  echo "== loaded effects after"
  d /Effects org.freedesktop.DBus.Properties.Get string:org.kde.kwin.Effects string:loadedEffects
  echo "== isEffectLoaded"
  for e in magiclamp wobblywindows squash blur shapecorners; do printf '%s: ' "$e"; d /Effects org.kde.kwin.Effects.isEffectLoaded string:$e | tail -1; done
} > "$R/result.txt" 2>&1
# direct attempt with the reply of loadEffect shown (what the function hides)
{
  for e in magiclamp wobblywindows; do echo "loadEffect $e:"; d /Effects org.kde.kwin.Effects.loadEffect string:$e | tail -2; done
} > "$R/loadEffect-replies.txt" 2>&1
INNER
chmod 755 /tmp/kwin-inner.sh

su tester -c "kwin_wayland --help" > "$OUT/kwin-help.txt" 2>&1
ls /usr/lib/x86_64-linux-gnu/dri 2>&1 | head -20 > "$OUT/dri-drivers.txt"

run_mode() { # name, env assignments...
  local mode="$1"; shift
  local rt="/tmp/xdg-$mode"; mkdir -p "$rt"; chown tester:tester "$rt"; chmod 700 "$rt"
  mkdir -p "$OUT/$mode"; chown -R tester:tester "$OUT/$mode"
  su tester -c "env XDG_RUNTIME_DIR=$rt LIBGL_ALWAYS_SOFTWARE=1 $* \
      timeout 120 dbus-run-session -- kwin_wayland --virtual --width 1280 --height 800 --no-lockscreen --exit-with-session '/tmp/kwin-inner.sh $mode $OUT'" \
    > "$OUT/$mode-kwin.log" 2>&1
  echo "mode $mode: kwin_wayland exit=$?" | tee -a "$OUT/summary.txt"
}
# KWin's virtual backend only composes with QPainter (no OpenGL), so a third mode runs KWin windowed inside an X server (Xvfb) whose OpenGL comes
# from Mesa's software renderer: there KWin can use OpenGL compositing, which is what the two effects need.
cat > /tmp/kwin-x11-outer.sh <<'OUTER'
#!/bin/bash
OUT="$1"
mkdir -p "$OUT/x11"
Xvfb :77 -screen 0 1280x800x24 +extension GLX +extension RANDR +render -noreset > "$OUT/x11/Xvfb.log" 2>&1 &
XP=$!
sleep 3
export DISPLAY=:77
kwin_wayland --x11-display :77 --width 1280 --height 800 --no-lockscreen --exit-with-session "/tmp/kwin-inner.sh x11 $OUT"
rc=$?
kill "$XP" 2>/dev/null
exit "$rc"
OUTER
chmod 755 /tmp/kwin-x11-outer.sh
run_x11() {
  local rt="/tmp/xdg-x11"; mkdir -p "$rt"; chown tester:tester "$rt"; chmod 700 "$rt"
  mkdir -p "$OUT/x11"; chown -R tester:tester "$OUT/x11"
  su tester -c "env XDG_RUNTIME_DIR=$rt LIBGL_ALWAYS_SOFTWARE=1 KWIN_COMPOSE=O2 timeout 150 dbus-run-session -- /tmp/kwin-x11-outer.sh $OUT" > "$OUT/x11-kwin.log" 2>&1
  echo "mode x11: kwin_wayland exit=$?" | tee -a "$OUT/summary.txt"
}
: > "$OUT/summary.txt"
{ echo "kwin: $(dpkg-query -W -f='${Version}' kwin-wayland 2>/dev/null)"; echo "mesa: $(dpkg-query -W -f='${Version}' libgl1-mesa-dri 2>/dev/null)"; } | tee -a "$OUT/summary.txt"
run_mode default "KWIN_FOO=1"
run_x11
for m in default x11; do
  echo "== $m" | tee -a "$OUT/summary.txt"
  grep -h 'liquid motion\|kwin_alive' "$OUT/$m/liquid-motion-output.txt" "$OUT/$m/result.txt" 2>/dev/null | tee -a "$OUT/summary.txt"
done
chmod -R a+rX "$OUT"
