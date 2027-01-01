#!/bin/bash
# Runs inside a D-Bus session as the user "lab" (started by gnome-lab.sh). See that file for what is tested.
# Usage: gnome-lab-session.sh <output folder> <display number>
set -u
OUT="${1:?output folder}"
DNUM="${2:-77}"
mkdir -p "$OUT"
export HOME=/home/lab XDG_RUNTIME_DIR="/tmp/xdg-lab-$DNUM" DISPLAY=":$DNUM" GSETTINGS_BACKEND=keyfile LIBGL_ALWAYS_SOFTWARE=1 \
       XDG_SESSION_TYPE=x11 XDG_CURRENT_DESKTOP=GNOME NO_AT_BRIDGE=1 GNOME_SHELL_SESSION_MODE=user
mkdir -p -m 700 "$XDG_RUNTIME_DIR"
mkdir -p "$HOME/.config/glib-2.0/settings"
cat > "$HOME/.config/glib-2.0/settings/keyfile" <<'EOF'
[org/gnome/shell]
enabled-extensions=['avyx-mac@avyx.os']
disable-user-extensions=false
disable-extension-version-validation=true
welcome-dialog-last-shown-version='999'
EOF

shot() { import -window root "$OUT/$1.png" >>"$OUT/shots.log" 2>&1 || echo "picture $1 failed" >>"$OUT/shots.log"; }
PR="$XDG_RUNTIME_DIR/avyx-probe"     # the private folder of the self test (the extension creates it where /run/avyx-ci exists)

Xvfb ":$DNUM" -screen 0 1280x800x24 +extension GLX +extension RANDR +extension RENDER -noreset -nolisten tcp >"$OUT/xvfb.log" 2>&1 &
XVFB=$!
sleep 3
gnome-shell --x11 >"$OUT/gnome-shell.log" 2>&1 &
GS=$!

# wait until the extension has built the top bar (it writes <runtime dir>/avyx-probe/ready; the gnome-extensions tool is not used for this:
# in this container it answers nothing, although the extension is running - the top bar in the picture is the AVYX one)
ready=0
for _ in $(seq 1 120); do
  kill -0 "$GS" 2>/dev/null || { echo "gnome-shell exited early"; break; }
  if [ -e "$PR/ready" ]; then ready=1; break; fi
  sleep 1
done
{
  echo "== ready file"; cat "$PR/ready" 2>&1
  echo "== names on the session bus"
  gdbus call --session --dest org.freedesktop.DBus --object-path /org/freedesktop/DBus --method org.freedesktop.DBus.ListNames 2>&1
  echo "== extension info (gdbus)"
  gdbus call --session --dest org.gnome.Shell.Extensions --object-path /org/gnome/Shell/Extensions --method org.gnome.Shell.Extensions.GetExtensionInfo avyx-mac@avyx.os 2>&1
  echo "== extension info (gnome-extensions)"
  timeout 30 gnome-extensions info avyx-mac@avyx.os 2>&1
  echo "(exit code $?)"
} >"$OUT/extension-state.txt"
if [ "$ready" != 1 ]; then
  echo "FAIL: the extension did not build the top bar"; tail -n 40 "$OUT/gnome-shell.log"; shot 00-not-ready
  echo "RESULT=FAIL extension-not-active" >"$OUT/summary.txt"
  kill "$GS" "$XVFB" 2>/dev/null
  exit 3
fi
sleep 8
shot 01-desktop

# a window, so that the menus Edit, View and Window are shown too
xterm -geometry 80x20+180+200 -title "AVYX lab window" -e sleep 3600 >/dev/null 2>&1 &
sleep 4
shot 02-with-window

# ---- pass 1: the self test of the extension
mkdir -p -m 700 "$PR"
: > "$PR/request"
seen=0; fin=0
for _ in $(seq 1 480); do
  n=$(wc -l < "$PR/progress.log" 2>/dev/null || echo 0)
  n=${n//[[:space:]]/}
  while [ "$seen" -lt "${n:-0}" ]; do
    seen=$((seen + 1))
    line=$(sed -n "${seen}p" "$PR/progress.log")
    echo "progress: $line"
    read -r word id _ <<<"$line"
    case "$word" in opened|NOT_OPENED) shot "selftest-$id" ;; finished) fin=1 ;; esac
  done
  [ "$fin" = 1 ] && break
  sleep 0.5
done
cp "$PR/result.json" "$OUT/selftest-result.json" 2>/dev/null
cp "$PR/progress.log" "$OUT/selftest-progress.log" 2>/dev/null
cp "$PR/opens.log" "$OUT/selftest-opens.log" 2>/dev/null
sleep 1
shot 03-after-selftest

# ---- pass 2: real X mouse events at the places the self test found
python3 - "$OUT/selftest-result.json" >"$OUT/targets.txt" 2>"$OUT/targets.err" <<'EOF'
import json, sys
d = json.load(open(sys.argv[1]))
for r in d.get("results", []):
    if r.get("visible"):
        print(r["id"], r["x"], r["y"])
EOF
: > "$OUT/xdotool.txt"
while read -r id x y; do
  [ -n "$id" ] || continue
  mark=$(wc -l < "$OUT/gnome-shell.log"); mark=${mark//[[:space:]]/}
  xdotool mousemove "$x" "$y"; sleep 0.5
  xdotool click 1; sleep 2.2
  shot "xdotool-$id"
  # what the extension logged since the click: the menu must have opened and must still be open two seconds later
  # (an earlier version opened Edit, View and Window and shut them again in the same moment)
  tail -n +"$((mark + 1))" "$OUT/gnome-shell.log" | grep "avyx-mac: $id " >"$OUT/events-$id.txt"
  last=$(tail -n 1 "$OUT/events-$id.txt" | awk '{print $6}')
  if ! grep -q " opened" "$OUT/events-$id.txt"; then echo "NOT_OPENED $id" >>"$OUT/xdotool.txt"
  elif [ "$last" != "opened" ]; then echo "CLOSED_AGAIN $id" >>"$OUT/xdotool.txt"
  else echo "opened $id" >>"$OUT/xdotool.txt"; fi
  xdotool key Escape; sleep 1
done <"$OUT/targets.txt"

# ---- verdict
python3 - "$OUT" >"$OUT/summary.txt" <<'EOF'
import json, sys, os
out = sys.argv[1]
bad = []
try:
    d = json.load(open(os.path.join(out, "selftest-result.json")))
except Exception as e:
    d = {"results": [], "error": str(e)}
    bad.append("selftest-no-result")
res = d.get("results", [])
need = {"activities", "appmenu", "file", "go", "help", "quicksettings", "datemenu"}
seen = {r["id"] for r in res if r.get("visible")}
for n in sorted(need - seen):
    bad.append("not-shown:" + n)
for r in res:
    if r.get("visible") and not r.get("opened"):
        bad.append("selftest-not-opened:" + r["id"])
try:
    for l in open(os.path.join(out, "xdotool.txt")):
        w, i = l.split()
        if w != "opened":
            bad.append("xdotool-" + w.lower() + ":" + i)
except Exception:
    bad.append("xdotool-no-result")
print("selftest results:", json.dumps(res))
print("RESULT=" + ("PASS" if not bad else "FAIL " + " ".join(bad)))
EOF
cat "$OUT/summary.txt"
pkill -u lab xterm 2>/dev/null
kill "$GS" "$XVFB" 2>/dev/null
grep -q '^RESULT=PASS' "$OUT/summary.txt"
