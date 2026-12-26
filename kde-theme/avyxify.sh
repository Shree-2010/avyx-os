#!/bin/bash
# Puts AVYX in place of the Apple branding of the upstream Tahoe-style KDE theme (macos-tahoe-liquid-kde, GPL-3.0)
# before it is built. Usage: avyxify.sh <path of the upstream checkout>. Runs in the CI container, not on user machines.
set -eu
T="${1:?upstream checkout}"
BRAND="$(cd "$(dirname "$0")/../brand" && pwd)"
GM="$T/src/offline/plasmoids/org.kde.mac.tahoe.liquid.globalmenu"
[ -d "$GM" ] || { echo "avyxify: $GM missing"; exit 1; }

# 1. The logo of the menu bar: the whole AVYX wordmark instead of the Apple glyph ("apple" is the default preset name).
cp "$BRAND/avyx-wordmark-white.svg" "$GM/qml/menu-icons/apple.svg"

python3 -I - "$T" <<'PY'
import pathlib, re, sys
t = pathlib.Path(sys.argv[1])
gm = t / "src/offline/plasmoids/org.kde.mac.tahoe.liquid.globalmenu/qml/main.qml"
s = gm.read_text()
old = """            contentItem: Item {
                implicitWidth: root.vertical ? Kirigami.Units.iconSizes.small : 18
                implicitHeight: implicitWidth
                Kirigami.Icon {
                    anchors.centerIn: parent
                    width: parent.implicitWidth
                    height: width"""
new = """            contentItem: Item {
                // AVYX: the logo is the whole wordmark (53:8), so the button is wider than the square Apple glyph was
                implicitWidth: root.vertical ? Kirigami.Units.iconSizes.small : (root.presetIcon.toString() ? 70 : 18)
                implicitHeight: root.vertical ? implicitWidth : (root.presetIcon.toString() ? 11 : 18)
                Kirigami.Icon {
                    anchors.centerIn: parent
                    width: parent.implicitWidth
                    height: width"""
assert old in s, "logo button block not found"
s = s.replace(old, new, 1)
old2 = """                Image {
                    anchors.centerIn: parent
                    width: parent.implicitWidth
                    height: width
                    source: root.presetIcon"""
new2 = """                Image {
                    anchors.centerIn: parent
                    width: parent.implicitWidth
                    height: parent.implicitHeight
                    source: root.presetIcon"""
assert old2 in s, "logo image block not found"
s = s.replace(old2, new2, 1)
gm.write_text(s)

# 1b. The layout adds the Panel Colorizer (a hidden helper widget that makes the menu bar's own background transparent) first in the
#     bar. When its package is missing Plasma draws an "unavailable widget" placeholder in its place: a 30 px box with the KDE logo that
#     pushes the AVYX wordmark to the right. The helper is therefore added only when its package is known to the shell ...
lay = t / "src/offline/layouts/mac-tahoe.js"
s = lay.read_text()
old = """    var colorizer = !repairing || knownWidgetTypes.includes("luisbocanegra.panel.colorizer")
        ? bar.addWidget("luisbocanegra.panel.colorizer") : null;"""
new = """    // AVYX: added only when its package is installed (a missing package leaves a placeholder with the KDE logo at the left of the bar)
    var colorizer = knownWidgetTypes.includes("luisbocanegra.panel.colorizer")
        ? bar.addWidget("luisbocanegra.panel.colorizer") : null;"""
assert old in s, "colorizer block of the layout not found"
lay.write_text(s.replace(old, new, 1))

#     ... and it stays hidden whatever its version check says (a failed check would show its own error icon in the bar).
cz = t / "src/offline/plasmoids/luisbocanegra.panel.colorizer/contents/ui/main.qml"
s = cz.read_text()
old = "Plasmoid.status = (editMode || !hideWidget || !runningLatest) ? PlasmaCore.Types.ActiveStatus : PlasmaCore.Types.HiddenStatus;"
new = "Plasmoid.status = (editMode || !hideWidget) ? PlasmaCore.Types.ActiveStatus : PlasmaCore.Types.HiddenStatus; // AVYX: no version check"
assert old in s, "colorizer status line not found"
cz.write_text(s.replace(old, new, 1))

# 2. Fonts: Apple's SF fonts are not shipped; AVYX uses Inter and the system monospace font.
n = 0
for p in list((t / "src/scripts").rglob("*")) + list((t / "src/offline").rglob("*")):
    if not p.is_file() or p.suffix not in {".py", ".qml", ".js", ".json", ".sh", ".kcfg", ".xml", ".desktop", ""}:
        continue
    if "locales" in p.parts or p.stat().st_size > 2_000_000:
        continue
    try:
        txt = p.read_text()
    except Exception:
        continue
    if "SF Pro" not in txt and "SF Mono" not in txt:
        continue
    if p.name == "fonts.py":
        continue
    new = re.sub(r"SF Pro (Display|Text|Rounded)|SF Pro", "Inter", txt)
    new = new.replace("SF Mono", "Monospace")
    if new != txt:
        p.write_text(new); n += 1
print(f"avyxify: fonts replaced in {n} files")
PY
echo "avyxify: done"
