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
[ -d "$ROOT" ] || { echo "register-wallpapers: $ROOT is not a folder"; exit 1; }
ROOT="$(cd "$ROOT" && pwd)"   # absolute: the script changes directory below, a relative path would then point somewhere else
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
dims() { # WIDTHxHEIGHT of a JPEG, read from its start-of-frame marker (no extra program needed); 1920x1080 when it cannot be read
  local -a B; local i=2 n m len
  mapfile -t B < <(od -An -v -tx1 -w1 -N 262144 "$1" | tr -d ' ')
  n=${#B[@]}
  if [ "${B[0]:-}" = ff ] && [ "${B[1]:-}" = d8 ]; then
    while [ "$i" -lt $((n - 9)) ]; do
      [ "${B[$i]}" = ff ] || { i=$((i + 1)); continue; }
      m="${B[$((i + 1))]}"
      case "$m" in
        ff) i=$((i + 1)) ;;
        d8|01|d0|d1|d2|d3|d4|d5|d6|d7) i=$((i + 2)) ;;
        c0|c1|c2|c3|c5|c6|c7|c9|ca|cb|cd|ce|cf) echo "$((16#${B[$((i + 7))]}${B[$((i + 8))]}))x$((16#${B[$((i + 5))]}${B[$((i + 6))]}))"; return 0 ;;
        *) len=$((16#${B[$((i + 2))]}${B[$((i + 3))]})); i=$((i + 2 + len)) ;;
      esac
    done
  fi
  echo "1920x1080"
}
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

# the result is checked here, so a broken registration stops the build at this step and not after the 100 minute test run
nf=$(echo "$FILES" | wc -l)
ng=$(grep -c '<wallpaper ' "$G/avyx-wallpapers.xml" || true)
nk=$(find "$ROOT/usr/share/wallpapers" -maxdepth 1 -type d -name 'AVYX-*' | wc -l)
nx=$(find "$X" -maxdepth 1 -type l | wc -l)
echo "registered wallpapers: $(echo $FILES | tr '\n' ' ') (files=$nf gnome=$ng kde=$nk xfce=$nx)"
if [ "$ng" -ne "$nf" ] || [ "$nk" -ne "$nf" ] || [ "$nx" -ne "$nf" ]; then echo "register-wallpapers: the entries of the pickers do not match the files"; exit 1; fi
