#!/bin/bash
# Fetches the MacTahoe icon theme (vinceliuice, GPL-3.0) from its author's repository at one pinned commit and installs it
# with the author's own installer. The icons are the author's work, taken as they are; nothing is drawn or changed here
# except: the two variants that only repeat the main one are not kept, the theme falls back to AVYX Aura for icons it does
# not draw (AVYX's own applications), and the one icon that is the Apple logo (start-here) is not kept, because AVYX shows
# its own logo there.
#   usage: fetch-mactahoe.sh ICONS_DIR [DOC_DIR]
set -euo pipefail
REPO="https://github.com/vinceliuice/MacTahoe-icon-theme.git"
COMMIT="839848b9a8a38a92a6936e30c4abe35cc6f2546d"
NAME="MacTahoe"
dest="${1:?icons dir}"; doc="${2:-}"
# absolute paths: the author's installer runs from the checkout, not from the folder this script was started in
mkdir -p "$dest"; dest="$(cd "$dest" && pwd)"
if [ -n "$doc" ]; then mkdir -p "$doc"; doc="$(cd "$doc" && pwd)"; fi
work="$(mktemp -d)"; trap 'rm -rf "$work"' EXIT
git init -q "$work"
for n in 1 2 3 4; do git -C "$work" fetch -q --depth 1 "$REPO" "$COMMIT" && break; echo "fetch failed ($n), retrying" >&2; sleep 10; done
git -C "$work" checkout -q FETCH_HEAD
[ "$(git -C "$work" rev-parse HEAD)" = "$COMMIT" ] || { echo "MacTahoe: fetched commit is not $COMMIT" >&2; exit 1; }
mkdir -p "$dest"
# the installer ends by asking gtk-update-icon-cache, which may be missing; the theme is complete before that
( cd "$work" && bash ./install.sh -d "$dest" -n "$NAME" ) || true
[ -f "$dest/$NAME/index.theme" ] && [ -d "$dest/$NAME/apps" ] || { echo "MacTahoe: the author's installer did not finish" >&2; exit 1; }
rm -rf "$dest/$NAME-light" "$dest/$NAME-dark"
find "$dest/$NAME" -name 'start-here*' -delete
sed -i 's/^Inherits=.*/Inherits=AVYX-Aura,hicolor/' "$dest/$NAME/index.theme"
rm -f "$dest/$NAME/icon-theme.cache"
if [ -n "$doc" ]; then
  mkdir -p "$doc"
  cp "$work/COPYING" "$doc/MACTAHOE-COPYING"
  cp "$work/AUTHORS" "$doc/MACTAHOE-AUTHORS" 2>/dev/null || true
  printf 'repository %s\ncommit %s\nfiles %s\nsymlinks %s\nsize_kib %s\nnot kept: start-here* (the Apple logo), the -light and -dark variants\n' \
    "$REPO" "$COMMIT" "$(find "$dest/$NAME" -type f | wc -l)" "$(find "$dest/$NAME" -type l | wc -l)" "$(du -sk "$dest/$NAME" | cut -f1)" > "$doc/MACTAHOE-BUILD.txt"
fi
echo "MacTahoe $COMMIT installed in $dest/$NAME"
