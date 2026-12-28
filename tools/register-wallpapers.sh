#!/bin/bash
# Picks the default wallpaper of the image and makes every wallpaper selectable in every desktop.
#   usage: tools/register-wallpapers.sh IMAGE_ROOT      (IMAGE_ROOT = the directory that becomes / of the image)
# Files in IMAGE_ROOT/usr/share/avyx/wallpapers/*.jpg are the wallpapers (the real files; default.jpg is a link to one of them).
#   default : waterfall.jpg when the KDE staging step provided it (KDE's own wallpaper, see NOTICE-WALLPAPERS.txt), else avyx.jpg
#   GNOME   : /usr/share/gnome-background-properties/avyx-wallpapers.xml  (Settings > Appearance)
#   KDE     : /usr/share/wallpapers/AVYX-<name>/  (Plasma's wallpaper picker)
#   Xfce    : /usr/share/backgrounds/avyx/        (the Desktop settings dialog)
#   AVYX    : the Settings app lists the folder itself
set -eu
ROOT="${1:?usage: register-wallpapers.sh IMAGE_ROOT}"
W="$ROOT/usr/share/avyx/wallpapers"
DOC="$ROOT/usr/share/doc/avyx"
[ -d "$W" ] || { echo "register-wallpapers: $W is missing"; exit 1; }
cd "$W"

if [ -s waterfall.jpg ]; then DEF=waterfall.jpg; else DEF=avyx.jpg; fi
[ -s "$DEF" ] || { echo "register-wallpapers: $DEF is missing"; exit 1; }
ln -sfn "$DEF" default.jpg
echo "default wallpaper: $DEF"

title() {
  case "$1" in
    avyx) echo "AVYX" ;; waterfall) echo "Waterfall" ;; golden-hour) echo "Golden Hour" ;; daylight-hills) echo "Daylight" ;;
    *) echo "$1" | sed -E 's/[-_]+/ /g; s/(^| )(.)/\1\u\2/g' ;;
  esac
}
dims() { file -b "$1" | grep -oE ', [0-9]{3,5}x[0-9]{3,5}' | head -1 | tr -d ', ' ; }
credit() { # who made it, for the KDE picker's details
  case "$1" in waterfall) echo "KDE" ;; *) echo "AVYX" ;; esac
}
licence() {
  case "$1" in
    waterfall) cat "$DOC/waterfall.licence" 2>/dev/null || echo "CC-BY-SA-4.0" ;;
    *) echo "Free to use with AVYX OS" ;;
  esac
}

FILES=$(find . -maxdepth 1 -type f -name '*.jpg' -printf '%f\n' | sort)
[ -n "$FILES" ] || { echo "register-wallpapers: no wallpapers"; exit 1; }

# GNOME
G="$ROOT/usr/share/gnome-background-properties"
mkdir -p "$G"
{
  echo '<?xml version="1.0"?>'
  echo '<!DOCTYPE wallpapers SYSTEM "gnome-wp-list.dtd">'
  echo '<wallpapers>'
  for f in $FILES; do
    n="${f%.jpg}"
    cat <<XML
  <wallpaper deleted="false">
    <name>$(title "$n")</name>
    <filename>/usr/share/avyx/wallpapers/$f</filename>
    <filename-dark>/usr/share/avyx/wallpapers/$f</filename-dark>
    <options>zoom</options>
    <shade_type>solid</shade_type>
    <pcolor>#000000</pcolor>
    <scolor>#000000</scolor>
  </wallpaper>
XML
  done
  echo '</wallpapers>'
} > "$G/avyx-wallpapers.xml"

# KDE (a wallpaper package: metadata + contents/images/<width>x<height>.jpg)
for f in $FILES; do
  n="${f%.jpg}"; d="$ROOT/usr/share/wallpapers/AVYX-$n"
  mkdir -p "$d/contents/images"
  cp -f "$f" "$d/contents/images/$(dims "$f").jpg"
  cp -f "$f" "$d/contents/screenshot.jpg"
  cat > "$d/metadata.json" <<JSON
{
    "KPlugin": {
        "Authors": [ { "Name": "$(credit "$n")" } ],
        "Id": "AVYX-$n",
        "License": "$(licence "$n")",
        "Name": "$(title "$n")"
    }
}
JSON
done

# Xfce
X="$ROOT/usr/share/backgrounds/avyx"
mkdir -p "$X"
for f in $FILES; do ln -sfn "/usr/share/avyx/wallpapers/$f" "$X/$f"; done

echo "registered wallpapers: $(echo $FILES | tr '\n' ' ')"
