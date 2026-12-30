#!/bin/bash
# Runs the real AVYX Settings (built in release mode) under a virtual display and takes pictures of the Liquid page and of a
# page with a slider, in light and dark. Usage: ui-lab.sh <folder with the built programs> <folder for the pictures>
# The pictures show what the controls really look like inside the window (the native control is hidden, the liquid is drawn
# over it); the motion is shown by the offscreen sheets of the `liquid_lab` example.
set -u
BIN="${1:?folder with the programs}"
OUT="${2:?folder for the pictures}"
mkdir -p "$OUT"
export GDK_BACKEND=x11 GSK_RENDERER=cairo LIBGL_ALWAYS_SOFTWARE=1 XDG_CURRENT_DESKTOP=GNOME NO_AT_BRIDGE=1
HOME_DIR="$(mktemp -d)"
export HOME="$HOME_DIR" XDG_CONFIG_HOME="$HOME_DIR/.config" XDG_DATA_HOME="$HOME_DIR/.local/share"
mkdir -p "$XDG_CONFIG_HOME" "$XDG_DATA_HOME"

shot() { # name appearance hue wave page
  local name="$1" look="$2" hue="$3" wave="$4" page="$5"
  AVYX_APPEARANCE="$look" AVYX_LIQUID_HUE="$hue" AVYX_LIQUID_WAVE="$wave" "$BIN/avyx-settings" "$page" >"$OUT/$name.log" 2>&1 &
  local pid=$!
  sleep 7
  import -window root "$OUT/$name.png" >>"$OUT/$name.log" 2>&1 || echo "import failed" >>"$OUT/$name.log"
  # the window must be alive when the picture was taken: say so in the log
  if kill -0 "$pid" 2>/dev/null; then echo "window alive at the picture" >>"$OUT/$name.log"; else echo "PROGRAM HAD EXITED BEFORE THE PICTURE" >>"$OUT/$name.log"; fi
  kill "$pid" 2>/dev/null; wait "$pid" 2>/dev/null
}

shot settings-liquid-light light 211 60 liquid
shot settings-liquid-dark dark 211 60 liquid
shot settings-liquid-pink-dark dark 320 60 liquid
shot settings-liquid-still-light light 211 0 liquid
shot settings-sound-light light 211 60 sound
echo done
