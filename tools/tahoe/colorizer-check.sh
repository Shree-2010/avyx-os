#!/bin/bash
# Runs inside the headless Plasma session of tools/tahoe/stage.sh, after the layout script was applied.
# The menu bar starts with a hidden helper widget (Panel Colorizer). If it did not load, Plasma shows an "unavailable widget" placeholder with
# the KDE logo at the left of the bar, in front of the AVYX wordmark. Then the helper is dropped from the layout (the bar keeps the
# panel background of the theme) and the bars are built again, so the logo is not there in any case.
# Usage: colorizer-check.sh <directory with plasmashell.log>   (evidence is written to <dir>/colorizer-check.txt)
OUT=${1:?output directory}
H=${HOME:-/home/tester}
CZ=luisbocanegra.panel.colorizer
RC="$H/.config/plasma-org.kde.plasma.desktop-appletsrc"
SRC=/home/tester/tahoe/src/offline/layouts/mac-tahoe.js
STAGED=/usr/share/avyx/kde-theme/layouts/mac-tahoe.js
REPORT="$OUT/colorizer-check.txt"
exec > >(tee "$REPORT") 2>&1

# Plasma writes the bar's configuration a little after the layout script returned
i=0
while [ $i -lt 40 ] && ! grep -q '^plugin=org.kde.mac.tahoe.liquid.globalmenu' "$RC" 2>/dev/null; do i=$((i+1)); sleep 1; done
echo "== bar configuration saved after ${i}s"
echo "== applets that failed to load (shell log)"
grep -a 'error when loading applet' "$OUT/plasmashell.log" 2>/dev/null | cut -c1-300 || true

bad=""
if grep -a -q "error when loading applet \"$CZ\"" "$OUT/plasmashell.log" 2>/dev/null; then bad="the shell reported a load error"; fi
if ! grep -q "^plugin=$CZ" "$RC" 2>/dev/null; then bad="${bad:+$bad; }the helper is not in the saved bar"; fi
if [ ! -f "$H/.local/share/plasma/plasmoids/$CZ/metadata.json" ]; then bad="${bad:+$bad; }the package is not installed"; fi

if [ -z "$bad" ]; then
  echo "Panel Colorizer: loaded (hidden helper in the bar)"
  exit 0
fi

echo "Panel Colorizer: NOT usable ($bad) -> building the bars without it"
sed -i "s/knownWidgetTypes.includes(\"$CZ\")/false/" "$SRC" || true
sudo cp "$SRC" "$STAGED" 2>/dev/null || true
rm -rf "$H/.local/share/plasma/plasmoids/$CZ"
script="$(cat "$SRC")
print(\"layout-complete\");"
n=0
while [ $n -lt 3 ]; do
  n=$((n+1))
  out=$(dbus-send --session --print-reply=literal --reply-timeout=120000 --dest=org.kde.plasmashell /PlasmaShell \
        org.kde.PlasmaShell.evaluateScript "string:$script" 2>&1)
  echo "layout again, attempt $n: $(printf '%s' "$out" | tail -c 200)"
  case "$out" in *layout-complete*) echo "layout rebuilt without the helper"; echo dropped > "$OUT/colorizer-dropped"; exit 0;; esac
  sleep 8
done
echo "the layout could not be rebuilt"
exit 0
