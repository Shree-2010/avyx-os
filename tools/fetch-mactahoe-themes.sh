#!/bin/bash
# Fetches the MacTahoe desktop themes (vinceliuice, GPL-3.0) and the WhiteSur cursors (vinceliuice, GPL-3.0) from their
# authors' repositories at pinned commits and builds them with the authors' own installers, so that every desktop of
# AVYX OS (GNOME, KDE Plasma, Xfce) can look like a Mac:
#   GTK 3/4 + libadwaita + GNOME Shell + xfwm4 + Metacity + Plank   <- MacTahoe-gtk-theme (compiled here with sassc)
#   Plasma look-and-feel, desktop theme, colours, Aurorae window decoration, Kvantum, SDDM theme <- MacTahoe-kde
#   mouse cursors                                                    <- WhiteSur-cursors
# The authors' work is taken as it is, with these exceptions (all of them removals or replacements of branding):
#   * the GNOME Shell top-bar button shows the AVYX wordmark (the author's default is a company logo); no such logo is kept
#   * the authors' wallpapers are not used (AVYX has its own); the SDDM background is replaced by an AVYX wallpaper
#   usage: fetch-mactahoe-themes.sh ROOT [DOC_DIR]      (ROOT is the tree that is copied into the image, usr/ is created in it)
set -euo pipefail
GTK_REPO="https://github.com/vinceliuice/MacTahoe-gtk-theme.git"; GTK_COMMIT="1e45e19f510edb8cde18fa84d6cd5319f60b086b"
KDE_REPO="https://github.com/vinceliuice/MacTahoe-kde.git";       KDE_COMMIT="cbf6a1f71b591d143184855d62f6272ce533e7c3"
CUR_REPO="https://github.com/vinceliuice/WhiteSur-cursors.git";   CUR_COMMIT="e190baf618ed95ee217d2fd45589bd309b37672b"
root="${1:?root dir}"; doc="${2:-}"
mkdir -p "$root/usr/share"; root="$(cd "$root" && pwd)"
if [ -n "$doc" ]; then mkdir -p "$doc"; doc="$(cd "$doc" && pwd)"; fi

export DEBIAN_FRONTEND=noninteractive
need=""
command -v sassc >/dev/null 2>&1 || need="$need sassc"
command -v glib-compile-resources >/dev/null 2>&1 || need="$need libglib2.0-dev-bin"
command -v xmllint >/dev/null 2>&1 || need="$need libxml2-utils"
command -v setpriv >/dev/null 2>&1 || need="$need util-linux"
if [ -n "$need" ]; then apt-get update -qq && apt-get install -y --no-install-recommends $need >/dev/null; fi
for t in sassc glib-compile-resources xmllint setpriv; do command -v "$t" >/dev/null || { echo "themes: $t is missing" >&2; exit 1; }; done

W="$(mktemp -d)"; chmod 755 "$W"; trap 'rm -rf "$W"' EXIT
fetch() { # repo commit dir
  git init -q "$3"
  for n in 1 2 3 4; do git -C "$3" fetch -q --depth 1 "$1" "$2" && break; echo "fetch failed ($n), retrying" >&2; sleep 10; done
  git -C "$3" checkout -q FETCH_HEAD
  [ "$(git -C "$3" rev-parse HEAD)" = "$2" ] || { echo "themes: fetched commit of $1 is not $2" >&2; exit 1; }
}
fetch "$GTK_REPO" "$GTK_COMMIT" "$W/gtk"
fetch "$KDE_REPO" "$KDE_COMMIT" "$W/kde"
fetch "$CUR_REPO" "$CUR_COMMIT" "$W/cur"

# ---------------------------------------------------------------- GTK / GNOME Shell / xfwm4 / Plank
# The shell theme draws one picture at the left end of the top bar. The author's set contains company logos; they are deleted
# and every variant is replaced by the AVYX wordmark (the owner's logo, cut out by tools/brand/make-brand-assets.py), and the
# button is made as wide as the wordmark.
BRAND="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)/brand"
WM_W="$(cat "$BRAND/wordmark-width.txt")"; WM_H="$(cat "$BRAND/wordmark-height.txt")"
for d in activities activities-black; do
  g="$W/gtk/src/assets/gnome-shell/$d"
  [ "$d" = activities ] && v=white || v=dark
  find "$g" -type f -name 'activities-*.svg' -delete
  cp "$BRAND/avyx-wordmark-$v.svg" "$g/activities-simple.svg"
  cp "$BRAND/avyx-wordmark-$v.svg" "$g/activities-apple.svg"   # the author's default name now holds the AVYX wordmark too
done
P="$W/gtk/src/sass/gnome-shell/common/_panel.scss"
perl -0pi -e "s/(%apple_activites \\{.*?)background-size: 24px 24px;\\n  width: 24px;/\${1}background-size: ${WM_W}px ${WM_H}px;\\n  width: ${WM_W}px;/s" "$P"
# a panel button is as wide as its child plus padding (the button's own CSS width is ignored by the shell), so the child needs the width too
perl -0pi -e "s/(%apple_activites \\{.*?> \\* \\{\\n    width: )\\\$medium_size;/\${1}${WM_W}px;/s" "$P"
grep -q "background-size: ${WM_W}px ${WM_H}px;" "$P" || { echo "themes: the top-bar button size could not be set" >&2; exit 1; }
# the installer refuses --libadwaita as root, and it writes into $HOME/.config: run it as a throw-away user
id avyxthemer >/dev/null 2>&1 || useradd -m -s /bin/bash avyxthemer
mkdir -p "$W/out/themes" "$W/home" "$W/bin"
# the author's scripts stop when `sudo` does not exist (they ask for it before they need it); a stand-in that just runs the command
if ! command -v sudo >/dev/null 2>&1; then printf '#!/bin/sh\nexec "$@"\n' > "$W/bin/sudo"; chmod 0755 "$W/bin/sudo"; fi
chown -R avyxthemer:avyxthemer "$W/gtk" "$W/out" "$W/home"
setpriv --reuid=avyxthemer --regid=avyxthemer --init-groups env HOME="$W/home" USER=avyxthemer TERM=xterm PATH="$W/bin:$PATH" \
  bash -c "cd '$W/gtk' && bash ./install.sh -d '$W/out/themes' -n MacTahoe -c light -c dark -o normal -t default -s standard -l --shell -i simple" \
  > "$W/gtk-install.log" 2>&1 || { tail -n 40 "$W/gtk-install.log" | cat -v; echo "themes: the GTK theme installer failed" >&2; exit 1; }
tail -n 5 "$W/gtk-install.log"
for v in Light Dark; do
  [ -f "$W/out/themes/MacTahoe-$v/gtk-3.0/gtk.css" ] && [ -f "$W/out/themes/MacTahoe-$v/gnome-shell/gnome-shell.css" ] \
    && [ -f "$W/out/themes/MacTahoe-$v/xfwm4/themerc" ] || { cat "$W/gtk-install.log"; echo "themes: MacTahoe-$v is incomplete" >&2; ls "$W/out/themes" >&2; exit 1; }
done
# only the toolkits AVYX's desktops use: keep GTK 2/3/4, GNOME Shell, Metacity, xfwm4 and Plank; drop the rest
for v in "$W"/out/themes/MacTahoe-*; do rm -rf "$v/cinnamon" "$v/labwc" "$v/unity" "$v/budgie" 2>/dev/null || true; done
mkdir -p "$root/usr/share/themes" "$root/usr/share/plank/themes"
cp -a "$W"/out/themes/MacTahoe-* "$root/usr/share/themes/"
for v in Light Dark; do
  mkdir -p "$root/usr/share/plank/themes/MacTahoe-$v"
  cp "$W/gtk/other/plank/theme-$v/dock.theme" "$root/usr/share/plank/themes/MacTahoe-$v/dock.theme"
done
# libadwaita applications read ~/.config/gtk-4.0 (the theme name is ignored by them): ship the author's files in /etc/skel
S="$root/etc/skel/.config/gtk-4.0"; H="$W/home/.config/gtk-4.0"
mkdir -p "$S"
cp "$H/gtk-Light.css" "$S/gtk.css"; cp "$H/gtk-Dark.css" "$S/gtk-dark.css"
cp -r "$H/assets" "$S/assets"; [ -d "$H/windows-assets" ] && cp -r "$H/windows-assets" "$S/windows-assets"

# ---------------------------------------------------------------- KDE Plasma
K="$W/kde"; U="$root/usr/share"
mkdir -p "$U/color-schemes" "$U/plasma/desktoptheme" "$U/plasma/look-and-feel" "$U/plasma/layout-templates" "$U/Kvantum" "$U/aurorae/themes" "$U/sddm/themes"
cp "$K"/color-schemes/MacTahoe*.colors "$U/color-schemes/"
for v in Light Dark; do
  cp -r "$K/plasma/desktoptheme/MacTahoe-$v" "$U/plasma/desktoptheme/"
  cp -r "$K/plasma/desktoptheme/icons" "$U/plasma/desktoptheme/MacTahoe-$v/"
  cp -r "$K/plasma/look-and-feel/com.github.vinceliuice.MacTahoe-$v" "$U/plasma/look-and-feel/"
  # the look-and-feel names the author's own icon/cursor theme ids; AVYX ships the icons as "MacTahoe" and the cursors as "WhiteSur-cursors"
  f="$U/plasma/look-and-feel/com.github.vinceliuice.MacTahoe-$v/contents/defaults"
  sed -i -e 's/^cursorTheme=.*/cursorTheme=WhiteSur-cursors/' -e 's/^Theme=MacTahoe-.*/Theme=MacTahoe/' "$f"
  # AVYX's own panel layout: top bar (wordmark, application name, menus, tray, clock), dock, desktop widgets
  mkdir -p "$U/plasma/look-and-feel/com.github.vinceliuice.MacTahoe-$v/contents/layouts"
  cp "$BRAND/kde-desktop-layout.js" "$U/plasma/look-and-feel/com.github.vinceliuice.MacTahoe-$v/contents/layouts/org.kde.plasma.desktop-layout.js"
  # Aurorae window decoration (1x only)
  A="$U/aurorae/themes/MacTahoe-$v"; mkdir -p "$A"
  cp "$K/aurorae/MacTahoe-$v"/*.svg "$A/"
  cp "$K/aurorae/${v}rc" "$A/MacTahoe-${v}rc"
  cp "$K/aurorae/icons-$v"/*.svg "$A/"
  cp "$K/aurorae"/metadata.desktop "$K/aurorae"/metadata.json "$A/"
  sed -i "s/theme_name/MacTahoe-$v/g" "$A/metadata.desktop" "$A/metadata.json"
done
cp -r "$K"/plasma/layout-templates/org.github.desktop.MacOS* "$U/plasma/layout-templates/"
cp -r "$K/Kvantum/MacTahoe" "$U/Kvantum/"
cp -r "$K/sddm/MacTahoe-6.0" "$U/sddm/themes/MacTahoe"
# SDDM background: AVYX's own wallpaper, not the author's
if [ -f "$U/avyx/wallpapers/default.jpg" ]; then cp "$U/avyx/wallpapers/default.jpg" "$U/sddm/themes/MacTahoe/Background.jpeg"; fi
rm -rf "$U/sddm/themes/MacTahoe/faces" 2>/dev/null || true

# ---------------------------------------------------------------- cursors
mkdir -p "$U/icons"; rm -rf "$U/icons/WhiteSur-cursors"
cp -r "$W/cur/dist" "$U/icons/WhiteSur-cursors"
sed -i 's/^Name=.*/Name=WhiteSur Cursors/' "$U/icons/WhiteSur-cursors/index.theme"

# ---------------------------------------------------------------- checks: no company logo, nothing left over
bad="$(find "$root/usr/share/themes" "$U/plasma" "$U/Kvantum" "$U/aurorae" "$U/sddm" "$U/icons/WhiteSur-cursors" "$root/etc/skel" \( -iname '*apple*' -o -iname '*windows-logo*' \) 2>/dev/null || true)"
[ -z "$bad" ] || { echo "themes: files that look like company logos were found:" >&2; echo "$bad" >&2; exit 1; }

# ---------------------------------------------------------------- licences and a record of what was built
if [ -n "$doc" ]; then
  cp "$W/gtk/COPYING" "$doc/MACTAHOE-GTK-COPYING"
  cp "$K/LICENSE" "$doc/MACTAHOE-KDE-LICENSE"; cp "$K/AUTHORS" "$doc/MACTAHOE-KDE-AUTHORS" 2>/dev/null || true
  cp "$W/cur/LICENSE" "$doc/WHITESUR-CURSORS-LICENSE"
  {
    echo "gtk repository $GTK_REPO commit $GTK_COMMIT"
    echo "kde repository $KDE_REPO commit $KDE_COMMIT"
    echo "cursors repository $CUR_REPO commit $CUR_COMMIT"
    echo "built with sassc $(sassc --version 2>&1 | head -1)"
    echo "changes: top-bar logo replaced by the AVYX wordmark; the Plasma panel layout is AVYX's own (top bar, dock, desktop widgets); the authors' wallpapers are not used; look-and-feel icon/cursor ids point to MacTahoe / WhiteSur-cursors"
    echo "gtk themes: $(ls "$root/usr/share/themes" | tr '\n' ' ')"
    echo "size_kib themes $(du -sk "$root/usr/share/themes" | cut -f1) plasma $(du -sk "$U/plasma" | cut -f1) kvantum $(du -sk "$U/Kvantum" | cut -f1) aurorae $(du -sk "$U/aurorae" | cut -f1) sddm $(du -sk "$U/sddm" | cut -f1) cursors $(du -sk "$U/icons/WhiteSur-cursors" | cut -f1) skel-gtk4 $(du -sk "$S" | cut -f1)"
  } > "$doc/MACTAHOE-THEMES-BUILD.txt"
  cat "$doc/MACTAHOE-THEMES-BUILD.txt"
fi
echo "MacTahoe themes installed in $root"
