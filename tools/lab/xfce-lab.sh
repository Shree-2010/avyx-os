#!/bin/bash
# Xfce lab: starts the Xfce session of the image (its own configuration for a new user, its themes and icons, the AVYX shell that
# runs as the top bar) under a virtual display in a Debian 13 container, opens applications and takes pictures and measurements.
# It runs as root in the container; the desktop runs as an ordinary user, as it does on the image.
#   xfce-lab.sh stage <repository> <folder with the built programs>
#   xfce-lab.sh run   <repository> <output folder> <dock: avyx|plank> [classic]
set -u
CMD="${1:?stage or run}"; REPO="$(cd "${2:?repository}" && pwd)"
W=1366; H=768
U=tester

bins=(avyx-shell avyx-wm avyx-ctl avyx-mark avyx-appearance avyx-settings avyx-files avyx-store avyx-editor avyx-calculator avyx-monitor)

stage() {
  local BIN; BIN="$(cd "${3:?programs}" && pwd)"
  # first: the theme installer below makes a user of its own, which would take uid 1000 (the desktop session's paths are /run/user/1000)
  id "$U" >/dev/null 2>&1 || useradd -u 1000 -m -s /bin/bash "$U" || { echo "the user $U could not be created"; exit 1; }
  local S=/tmp/stage; rm -rf "$S"; mkdir -p "$S/usr/bin" "$S/usr/share/icons"
  cp -a "$REPO/config/includes.chroot_after_packages/." "$S/"
  cp -a "$REPO/data/share/avyx" "$S/usr/share/"
  rm -rf "$S/usr/share/icons/AVYX-Aura"; cp -a "$REPO/data/icons/AVYX-Aura" "$S/usr/share/icons/"
  mkdir -p "$S/usr/share/icons/hicolor/scalable/apps"
  cp -a "$REPO"/data/icons/AVYX-Aura/scalable/apps/avyx-*.svg "$S/usr/share/icons/hicolor/scalable/apps/"
  bash "$REPO/tools/register-wallpapers.sh" "$S" || echo "register-wallpapers failed"
  bash "$REPO/tools/fetch-mactahoe.sh" "$S/usr/share/icons" "$S/usr/share/doc/avyx" || echo "fetch-mactahoe failed"
  bash "$REPO/tools/fetch-mactahoe-themes.sh" "$S" "$S/usr/share/doc/avyx" || echo "fetch-mactahoe-themes failed"
  for b in "${bins[@]}"; do
    if [ -x "$BIN/$b" ]; then install -m 0755 "$BIN/$b" "$S/usr/bin/$b"; else echo "note: $b was not built"; fi
  done
  # the image is this tree laid over Debian 13 (live-build does the same with includes.chroot)
  cp -a "$S/." /
  gtk-update-icon-cache -q -f /usr/share/icons/hicolor 2>/dev/null || true
  ls /usr/share/themes | tr '\n' ' '; echo
}

# ------------------------------------------------------------------------------------------------- the session
# (no graphics card in the lab: the applications draw with the CPU, as the session's own programs do)
LABENV=(GSK_RENDERER=cairo LIBGL_ALWAYS_SOFTWARE=1 NO_AT_BRIDGE=1 LANG=C.UTF-8)
T() { runuser -u "$U" -- env DISPLAY=:99 HOME=/home/$U XDG_RUNTIME_DIR=/run/user/1000 "${LABENV[@]}" "$@"; }
# the same, inside the desktop session's message bus (its address is read by the desktop user: root may not look into another user's process)
B() {
  local pid addr
  pid=$(pgrep -u "$U" -x xfce4-session | head -n 1)
  addr=""
  [ -n "$pid" ] && addr=$(T sh -c "tr '\\0' '\\n' < /proc/$pid/environ 2>/dev/null | sed -n 's/^DBUS_SESSION_BUS_ADDRESS=//p' | head -n 1")
  runuser -u "$U" -- env DISPLAY=:99 HOME=/home/$U XDG_RUNTIME_DIR=/run/user/1000 XDG_CURRENT_DESKTOP=XFCE XDG_SESSION_TYPE=x11 "${LABENV[@]}" DBUS_SESSION_BUS_ADDRESS="$addr" "$@"
}

# id of the window of the AVYX Files application (found by its class)
files_id() { T wmctrl -lx 2>/dev/null | awk 'tolower($3) ~ /org\.avyx\.files|avyx-files/ {print $1; exit}'; }
have_win() { T wmctrl -l 2>/dev/null | awk -v n="$1" '$NF==n{f=1} END{exit !f}'; }
wait_win() { local i=0; while [ $i -lt "$2" ]; do have_win "$1" && return 0; sleep 1; i=$((i + 1)); done; return 1; }
win_id() { T wmctrl -l 2>/dev/null | awk -v n="$1" '$NF==n{print $1; exit}'; }
# x y width height of the window with that title
geom() { T wmctrl -lG 2>/dev/null | awk -v n="$1" '$NF==n{print $3, $4, $5, $6; exit}'; }

O=""
ROWS=""
row() { # PASS|FAIL|INFO text (detail)
  echo "$1  $2  ($3)" | tee -a "$ROWS"
}
shot() { # the desktop user writes the picture to a folder it owns, root copies it to the evidence folder
  T import -window root "/tmp/shots/$1.png" >>"$O/shots.log" 2>&1 && cp "/tmp/shots/$1.png" "$O/$1.png" || echo "shot $1 failed" >>"$O/shots.log"
}

start_session() {
  local dock="$1" classic="$2"
  pkill -KILL -u "$U" 2>/dev/null; pkill Xvfb 2>/dev/null; sleep 1
  rm -rf "/home/${U:?}"; mkdir -p "/home/$U"; cp -a /etc/skel/. "/home/$U/"; mkdir -p "/home/$U/.config/avyx"
  echo "$dock" > "/home/$U/.config/avyx/xfce-dock"
  [ "$classic" = classic ] && : > "/home/$U/.config/avyx/xfce-classic"
  chown -R "$U": "/home/$U"
  mkdir -p /run/user/1000; chown "$U": /run/user/1000; chmod 700 /run/user/1000
  rm -rf /tmp/shots; mkdir -p /tmp/shots; chown "$U": /tmp/shots
  Xvfb :99 -screen 0 ${W}x${H}x24 -ac +extension Composite +extension RANDR +extension DAMAGE +extension XFIXES +extension RENDER -nolisten tcp >"$O/xvfb.log" 2>&1 &
  sleep 2
  runuser -u "$U" -- env DISPLAY=:99 HOME=/home/$U USER=$U LOGNAME=$U XDG_RUNTIME_DIR=/run/user/1000 XDG_CURRENT_DESKTOP=XFCE XDG_SESSION_DESKTOP=xfce \
    XDG_SESSION_TYPE=x11 GSK_RENDERER=cairo LIBGL_ALWAYS_SOFTWARE=1 NO_AT_BRIDGE=1 AVYX_X11_DEBUG=1 LANG=C.UTF-8 \
    dbus-run-session -- startxfce4 >"$O/session.log" 2>&1 &
  local i=0
  while [ $i -lt 60 ]; do T wmctrl -m >/dev/null 2>&1 && break; sleep 1; i=$((i + 1)); done
  T wmctrl -m > "$O/wm.txt" 2>&1
}

run() {
  local OUTD="${3:?output}" dock="${4:-avyx}" classic="${5:-}"
  O="$OUTD"; mkdir -p "$O"; O="$(cd "$O" && pwd)"; ROWS="$O/rows.txt"; : > "$ROWS"
  {
    echo "== /etc/xdg/autostart"; ls /etc/xdg/autostart
    echo; echo "== default session channel"; cat /etc/xdg/xfce4/xfconf/xfce-perchannel-xml/xfce4-session.xml 2>&1
    echo; echo "== themes"; ls /usr/share/themes
    echo; echo "== icon themes"; ls /usr/share/icons
    echo; echo "== packages"; dpkg -l 2>/dev/null | awk '/xfce4|xfwm4|plank|picom|thunar|libgtk-4|libgtk-3/ {print $2, $3}'
    echo; echo "== user"; id "$U"
  } > "$O/environment.txt" 2>&1
  start_session "$dock" "$classic"
  if grep -qi xfwm4 "$O/wm.txt"; then row PASS "the window manager of the session is xfwm4" "$(head -n 1 "$O/wm.txt")"; else row FAIL "the window manager of the session is xfwm4" "$(cat "$O/wm.txt")"; fi

  if [ "$classic" = classic ]; then
    sleep 25
    shot 01-classic-desktop
    if pgrep -u "$U" -x xfce4-panel >/dev/null; then row PASS "classic: the Xfce panel is the top bar" "xfce4-panel is running"; else row FAIL "classic: the Xfce panel is the top bar" "no xfce4-panel"; fi
    finish; return
  fi

  # the AVYX bar: the session script starts the shell and waits for its bar
  if wait_win avyx-topbar 90; then row PASS "the AVYX top bar is a window of the session" "avyx-topbar"; else row FAIL "the AVYX top bar is a window of the session" "not there after 90 s"; fi
  sleep 20
  shot 01-desktop
  T wmctrl -lG > "$O/windows-1.txt" 2>&1
  T xwininfo -root -tree > "$O/tree-1.txt" 2>&1

  # --- the bar: place, size, type, strut
  local g bx by bw bh id
  g=$(geom avyx-topbar); set -- $g; bx=${1:-x}; by=${2:-x}; bw=${3:-0}; bh=${4:-0}
  if [ "$bx" = 0 ] && [ "$by" = 0 ] && [ "$bw" = "$W" ] && [ "$bh" -ge 20 ] 2>/dev/null; then row PASS "the bar is at the top edge and as wide as the screen" "$bx,$by ${bw}x${bh}"; else row FAIL "the bar is at the top edge and as wide as the screen" "geometry '$g' (screen ${W}x${H})"; fi
  id=$(win_id avyx-topbar)
  T xprop -id "$id" _NET_WM_WINDOW_TYPE _NET_WM_STRUT_PARTIAL _NET_WM_STATE WM_CLASS > "$O/bar-properties.txt" 2>&1
  if grep -q "_NET_WM_WINDOW_TYPE_DOCK" "$O/bar-properties.txt"; then row PASS "the bar is a dock window (no focus, no taskbar entry)" "$(grep _NET_WM_WINDOW_TYPE "$O/bar-properties.txt")"; else row FAIL "the bar is a dock window (no focus, no taskbar entry)" "$(cat "$O/bar-properties.txt" | tr '\n' ' ')"; fi
  if grep -Eq "_NET_WM_STRUT_PARTIAL.* = 0, 0, [1-9][0-9]*," "$O/bar-properties.txt"; then row PASS "the bar keeps the top strip free (strut)" "$(grep STRUT "$O/bar-properties.txt")"; else row FAIL "the bar keeps the top strip free (strut)" "$(grep STRUT "$O/bar-properties.txt")"; fi
  if pgrep -u "$U" -x xfce4-panel >/dev/null; then row FAIL "the Xfce panel is not running next to the AVYX bar" "xfce4-panel is running"
  elif ! have_win avyx-topbar; then row FAIL "the Xfce panel is not running next to the AVYX bar" "there is no AVYX bar either"
  else row PASS "the Xfce panel is not running next to the AVYX bar" "only the AVYX bar"; fi

  # --- the capsule, the widgets
  if have_win avyx-pill; then
    g=$(geom avyx-pill); set -- $g
    local cx=$(( ${1:-0} + ${3:-0} / 2 ))
    if [ "${2:-0}" -ge "$bh" ] && [ "$cx" -ge $((W / 2 - 6)) ] && [ "$cx" -le $((W / 2 + 6)) ]; then row PASS "the Search-or-Ask capsule is centred under the bar" "$g"; else row FAIL "the Search-or-Ask capsule is centred under the bar" "$g (bar height $bh, centre $cx)"; fi
  else row FAIL "the Search-or-Ask capsule is centred under the bar" "no window"; fi
  if have_win avyx-widgets; then
    g=$(geom avyx-widgets); set -- $g
    local right=$(( ${1:-0} + ${3:-0} ))
    if [ "$right" -ge $((W - 40)) ] && [ "$right" -le "$W" ] && [ "${2:-0}" -ge "$bh" ]; then row PASS "the desktop widgets are at the right edge, under the bar" "$g"; else row FAIL "the desktop widgets are at the right edge, under the bar" "$g"; fi
  else row FAIL "the desktop widgets are at the right edge, under the bar" "no window"; fi

  # --- the dock
  if [ "$dock" = avyx ]; then
    if have_win avyx-dock; then
      g=$(geom avyx-dock); set -- $g
      local dcx=$(( ${1:-0} + ${3:-0} / 2 )) dbottom=$(( ${2:-0} + ${4:-0} ))
      if [ "$dcx" -ge $((W / 2 - 8)) ] && [ "$dcx" -le $((W / 2 + 8)) ] && [ "$dbottom" -ge $((H - 12)) ]; then row PASS "the AVYX dock is centred at the bottom edge" "$g"; else row FAIL "the AVYX dock is centred at the bottom edge" "$g"; fi
    else row FAIL "the AVYX dock is centred at the bottom edge" "no window"; fi
  else
    if pgrep -u "$U" -x plank >/dev/null; then row PASS "Plank is the dock" "plank runs"; else row FAIL "Plank is the dock" "plank does not run"; fi
  fi

  # --- applications
  T thunar "/home/$U" >"$O/thunar.log" 2>&1 &
  T xfce4-terminal >"$O/terminal.log" 2>&1 &
  B avyx-files >"$O/files.log" 2>&1 &
  sleep 12
  shot 02-apps
  T wmctrl -lG > "$O/windows-2.txt" 2>&1
  # what the window helper reports about them
  (B timeout 8 avyx-wm > "$O/wm-events.jsonl" 2>"$O/wm-events.err") &
  local wmpid=$!
  sleep 3
  local fid; fid=$(files_id)
  [ -n "$fid" ] && T wmctrl -i -a "$fid"
  wait "$wmpid" 2>/dev/null
  for a in thunar xfce4-terminal org.avyx.files; do
    if grep -qi "\"app_id\":\"$a\"" "$O/wm-events.jsonl"; then row PASS "avyx-wm lists $a" "$(grep -i "\"app_id\":\"$a\"" "$O/wm-events.jsonl" | head -n 1 | cut -c1-120)"; else row FAIL "avyx-wm lists $a" "$(head -c 300 "$O/wm-events.jsonl" | tr '\n' ' ')"; fi
  done
  if [ ! -s "$O/wm-events.jsonl" ]; then row FAIL "avyx-wm does not list the shell's own windows" "avyx-wm printed nothing"
  elif grep -q '"org.avyx.shell"\|"avyx-topbar"' "$O/wm-events.jsonl"; then row FAIL "avyx-wm does not list the shell's own windows" "found"; else row PASS "avyx-wm does not list the shell's own windows" "none listed"; fi
  if grep '"app_id":"org.avyx.files"' "$O/wm-events.jsonl" | tail -n 1 | grep -q '"active":1'; then row PASS "avyx-wm marks the window that was brought forward as active" "Files"; else row FAIL "avyx-wm marks the window that was brought forward as active" "$(grep org.avyx.files "$O/wm-events.jsonl" | tail -n 1)"; fi
  shot 03-files-active

  # --- a maximised window stays under the bar
  fid=$(files_id)
  T wmctrl -i -r "$fid" -b add,maximized_vert,maximized_horz
  sleep 2
  shot 04-maximised
  g=$(T wmctrl -lG | awk -v i="$fid" 'tolower($1)==tolower(i) {print $3, $4, $5, $6; exit}'); set -- $g
  if [ -n "$g" ] && [ "$bh" -ge 20 ] 2>/dev/null && [ "${2:-0}" -ge "$bh" ]; then row PASS "a maximised window starts under the bar" "$g (bar height $bh)"; else row FAIL "a maximised window starts under the bar" "$g (bar height $bh)"; fi
  T wmctrl -i -r "$fid" -b remove,maximized_vert,maximized_horz
  sleep 1

  # --- the menus of the bar: the logo menu with a real click, the application menus through the shell's own command
  T xdotool mousemove 40 14 click 1; sleep 1.5
  shot 05-logo-menu
  T xdotool key Escape; sleep 2
  shot 05b-logo-menu-closed
  B avyx-ctl menu:0 >/dev/null 2>&1; sleep 1; B avyx-ctl menu:1 >/dev/null 2>&1; sleep 1.5
  shot 06-app-menu
  B avyx-ctl menu:2 >/dev/null 2>&1; sleep 1.5
  shot 07-file-menu
  B avyx-ctl menu:99 >/dev/null 2>&1; sleep 1
  B avyx-ctl panel:wifi >/dev/null 2>&1; sleep 1.5
  shot 08-wifi-panel
  B avyx-ctl panel:volume >/dev/null 2>&1; sleep 1; shot 08b-volume-panel
  B avyx-ctl menu:99 >/dev/null 2>&1; sleep 1

  # --- Search or Ask
  B avyx-ctl launcher >/dev/null 2>&1; sleep 3
  shot 09-launcher
  T wmctrl -lG > "$O/windows-3.txt" 2>&1
  B avyx-ctl launcher >/dev/null 2>&1; sleep 2
  B avyx-ctl "notify:AVYX|A notification from the AVYX shell on Xfce" >/dev/null 2>&1; sleep 2
  shot 10-notification
  local ns; ns=$(B gdbus call --session --dest org.freedesktop.Notifications --object-path /org/freedesktop/Notifications --method org.freedesktop.Notifications.GetServerInformation 2>&1)
  if echo "$ns" | grep -q "AVYX Shell"; then row PASS "the AVYX shell shows the notifications (it owns org.freedesktop.Notifications)" "$ns"; else row FAIL "the AVYX shell shows the notifications (it owns org.freedesktop.Notifications)" "$ns"; fi
  B notify-send "Thunar" "A notification from another program (libnotify)" >/dev/null 2>&1; sleep 2
  shot 10b-notification-from-app

  # --- Dark
  B avyx-appearance set dark >"$O/appearance-dark.log" 2>&1; sleep 6
  shot 11-dark
  B avyx-appearance status > "$O/appearance-status.txt" 2>&1
  B avyx-appearance set light >/dev/null 2>&1; sleep 5
  shot 12-light-again
  finish
}

finish() {
  T wmctrl -lG > "$O/windows-end.txt" 2>&1
  cp "/home/$U/.cache/avyx/shell.log" "$O/shell.log" 2>/dev/null
  cp "/home/$U/.cache/avyx/appearance.log" "$O/appearance.log" 2>/dev/null
  cp "/home/$U/.xsession-errors" "$O/xsession-errors.txt" 2>/dev/null
  ps -u "$U" -o pid,rss,args --sort=-rss 2>/dev/null | head -n 40 > "$O/processes.txt"
  pkill -KILL -u "$U" 2>/dev/null; pkill Xvfb 2>/dev/null
  echo "failures: $(grep -c '^FAIL' "$ROWS")" | tee -a "$ROWS"
}

case "$CMD" in
  stage) stage "$@" ;;
  run) run "$@" ;;
  *) echo "usage: xfce-lab.sh stage|run ..."; exit 2 ;;
esac
