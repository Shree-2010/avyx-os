#!/bin/bash
# Stages the Tahoe-style KDE theme for the AVYX OS image. Runs as root inside a debian:forky (Debian testing, Plasma 6.7) container:
#   - installs Plasma, builds and installs the upstream theme (macos-tahoe-liquid-kde, GPL-3.0) for a throw-away user in a headless
#     Plasma session (KWin virtual output + plasmashell), with AVYX in place of the Apple branding (tools/tahoe/avyxify.sh)
#   - packs what the theme wrote (the user's configuration + local files, and the few system files) into two archives that the AVYX
#     installer unpacks into the installed KDE system and into the new user's home
# Output: $DEST (default: the image's /usr/share/avyx/kde-theme). On any failure nothing is left in $DEST (the image then keeps the
# plain KDE look) and the reason is in $LOGDIR/tahoe-stage.log.
set -u
WORK=${WORK:-/work}
DEST=${DEST:-$WORK/config/includes.chroot_after_packages/usr/share/avyx/kde-theme}
LOGDIR=${LOGDIR:-$WORK/build-logs}
SCRATCH=${SCRATCH:-/tmp/tahoe-stage}
UPSTREAM_REF=${UPSTREAM_REF:-v0.116.1}
UPSTREAM_URL=${UPSTREAM_URL:-https://github.com/lestercorderomurillo/macos-tahoe-liquid-kde.git}
THEME_MODE=${THEME_MODE:---light}
FLAGS=${INSTALL_FLAGS:---no-wallpapers --no-fonts --no-sounds --no-sddm --no-plymouth --no-firefox --no-terminal --no-nautilus --no-nautilus-bookmarks --no-portals}
export DEBIAN_FRONTEND=noninteractive
mkdir -p "$LOGDIR" "$SCRATCH"
LOG="$LOGDIR/tahoe-stage.log"
exec > >(tee "$LOG") 2>&1
fail() { echo "== STAGE FAILED: $*"; rm -rf "$DEST" "$DEST.tmp"; echo "failed: $*" > "$LOGDIR/tahoe-status.txt"; exit 0; }
echo "== start $(date -u +%FT%TZ)"
rm -rf "$DEST" "$DEST.tmp"

apt-get update -qq || fail "apt update"
apt-get install -y -qq --no-install-recommends sudo git ca-certificates python3 python3-pil librsvg2-bin xz-utils unzip \
  kde-plasma-desktop kwin-style-aurorae plasma-nm konsole dolphin qt6-style-kvantum qt5-style-kvantum systemsettings xwayland \
  mesa-vulkan-drivers libgl1-mesa-dri libegl-mesa0 libgbm1 qmake6 qt6-base-dev qt6-base-private-dev qt6-declarative-dev cmake \
  extra-cmake-modules g++ make pkgconf libglib2.0-bin gsettings-desktop-schemas dconf-gsettings-backend dbus dbus-x11 \
  dbus-user-session libkf6config-bin qdbus-qt6 desktop-file-utils xdg-user-dirs fonts-inter procps psmisc libcap2-bin pipewire pipewire-bin wireplumber \
  >/dev/null 2>"$SCRATCH/apt-base.err" || { cat "$SCRATCH/apt-base.err"; fail "installing the base packages"; }
echo "plasma: $(dpkg-query -W -f='${Version}' plasma-workspace)  kwin: $(dpkg-query -W -f='${Version}' kwin-wayland 2>/dev/null)  qt: $(qmake6 --version 2>&1 | tail -1)"
{
  echo "plasma-workspace $(dpkg-query -W -f='${Version}' plasma-workspace)"
  echo "kwin-wayland $(dpkg-query -W -f='${Version}' kwin-wayland 2>/dev/null)"
  echo "libqt6core6t64 $(dpkg-query -W -f='${Version}' libqt6core6t64 2>/dev/null)"
} > "$SCRATCH/built-against.txt"

# ---------------------------------------------------------------- the wallpaper of the KDE desktop (Waterfall)
# KDE's own wallpaper (free licence), shipped for every desktop: the picture the owner chose from the first KDE screenshots. The staging
# container has the wallpaper set of this Plasma version, so the picture is found by comparing every wallpaper with the owner's screenshot
# (tools/assets/waterfall-reference.jpg) instead of guessing its name. The scores are evidence ($LOGDIR/wallpaper-match.txt). It never fails
# the stage: without the picture the image keeps the AVYX artwork as the default.
stage_wallpaper() {
  local OUTW="$WORK/config/includes.chroot_after_packages/usr/share/avyx/wallpapers"
  local DOC="$WORK/config/includes.chroot_after_packages/usr/share/doc/avyx"
  mkdir -p "$OUTW" "$DOC"
  apt-get install -y -qq --no-install-recommends plasma-workspace-wallpapers >/dev/null 2>"$SCRATCH/apt-wall.err" \
    || { echo "wallpaper: the package plasma-workspace-wallpapers could not be installed"; cat "$SCRATCH/apt-wall.err"; echo "package not installable" > "$LOGDIR/wallpaper-match.txt"; return 0; }
  PKGVER="$(dpkg-query -W -f='${Version}' plasma-workspace-wallpapers 2>/dev/null)" python3 -I - "$OUTW" "$DOC" "$WORK/tools/assets/waterfall-reference.jpg" "$LOGDIR/wallpaper-match.txt" <<'PY' || echo "wallpaper: the matching step failed"
import glob, json, os, re, sys
from PIL import Image
OUTW, DOC, REF, REPORT = sys.argv[1:5]
ROOT = "/usr/share/wallpapers"
ref = Image.open(REF).convert("RGB")
RW, RH = ref.size
# the parts of the reference that show the interface (menu bar, widgets, dock, desktop icon, pointer) and not the wallpaper
MASKS = [(0, 0, RW, 22), (545, 0, RW, 215), (200, 400, 520, RH), (0, 0, 66, 90), (345, 212, 380, 246)]
SW, SH = 72, 45
PTS = [(x, y) for y in range(SH) for x in range(SW)
       if not any(a <= (x + .5) * RW / SW < c and b <= (y + .5) * RH / SH < d for a, b, c, d in MASKS)]
def small(im):
    im = im.convert("RGB")
    w, h = im.size
    k = max(RW / w, RH / h)  # cover the screen like a desktop does, then take the middle
    im = im.resize((max(RW, round(w * k)), max(RH, round(h * k))), Image.BILINEAR)
    l, t = (im.width - RW) // 2, (im.height - RH) // 2
    return im.crop((l, t, l + RW, t + RH)).resize((SW, SH), Image.BOX)
def vec(im):
    px = im.load()
    return [c for x, y in PTS for c in px[x, y]]
def corr(a, b):
    n = len(a); ma = sum(a) / n; mb = sum(b) / n
    sab = sum((x - ma) * (y - mb) for x, y in zip(a, b)); saa = sum((x - ma) ** 2 for x in a); sbb = sum((y - mb) ** 2 for y in b)
    return sab / (saa * sbb) ** .5 if saa and sbb else 0.0
rv = vec(small(ref))
def pick(files):
    ok = []
    for f in files:
        if not f.lower().endswith((".png", ".jpg", ".jpeg", ".webp")): continue
        m = re.search(r"(\d{3,5})x(\d{3,5})", os.path.basename(f))
        if m: ok.append((int(m.group(1)) * int(m.group(2)), int(m.group(1)), f))
        else: ok.append((0, 0, f))
    if not ok: return None
    ok.sort()
    big = [o for o in ok if o[1] >= 1600]
    return (big or ok)[0][2], ok[-1][2]  # (a file big enough to compare, the biggest one to ship)
rows = []
for d in sorted(os.listdir(ROOT)):
    p = os.path.join(ROOT, d)
    if os.path.isdir(p):
        r = pick(glob.glob(os.path.join(p, "contents", "images", "*")))
    else:
        r = pick([p]); r = (r[0], r[0]) if r else None
    if not r: continue
    try:
        c = corr(rv, vec(small(Image.open(r[0]))))
    except Exception as e:
        print("wallpaper: could not read", r[0], e); continue
    rows.append((c, d, r[1]))
rows.sort(reverse=True)
with open(REPORT, "w") as fh:
    fh.write("similarity of every wallpaper of this Plasma version to the owner's screenshot (1.00 = same picture)\n")
    for c, d, f in rows[:12]: fh.write("%.3f  %s  %s\n" % (c, d, f))
for c, d, f in rows[:5]: print("wallpaper match %.3f %s" % (c, d))
if not rows or rows[0][0] < 0.80:
    print("wallpaper: no wallpaper of this Plasma version matches the screenshot well enough, none is added"); sys.exit(0)
c, d, f = rows[0]
meta = {}
mp = os.path.join(ROOT, d, "metadata.json")
if os.path.isfile(mp):
    try: meta = json.load(open(mp)).get("KPlugin", {})
    except Exception: meta = {}
name = meta.get("Name") or d
authors = ", ".join(a.get("Name", "") for a in meta.get("Authors", []) if a.get("Name")) or "see the copyright file"
lic = meta.get("License") or ""
cr = "/usr/share/doc/plasma-workspace-wallpapers/copyright"
if not lic and os.path.isfile(cr):  # the Debian copyright file lists the licence per directory
    for stanza in open(cr, errors="replace").read().split("\n\n"):
        if re.search(r"^Files:.*/%s(/|\b)" % re.escape(d), stanza, re.M):
            m = re.search(r"^License:\s*(\S.*)$", stanza, re.M)
            if m: lic = m.group(1).strip(); break
if not re.search(r"CC|GPL|LGPL|public domain|MIT|BSD", lic, re.I):
    print("wallpaper: the licence of '%s' is '%s', not a free one that is known here, so it is not added" % (d, lic)); sys.exit(0)
im = Image.open(f).convert("RGB")
if im.width > 2560:
    im = im.resize((2560, round(im.height * 2560 / im.width)), Image.LANCZOS)
im.save(os.path.join(OUTW, "waterfall.jpg"), quality=90, optimize=True, progressive=True)
open(os.path.join(DOC, "waterfall.licence"), "w").write(lic)
with open(os.path.join(DOC, "NOTICE-WALLPAPERS.txt"), "w") as fh:
    fh.write("AVYX OS wallpapers\n==================\n\n")
    fh.write("waterfall.jpg   \"%s\" (%s): a wallpaper of KDE Plasma, from the Debian package plasma-workspace-wallpapers %s.\n" % (name, d, os.environ.get("PKGVER", "")))
    fh.write("                 Author(s): %s\n                 Licence: %s\n" % (authors, lic))
    fh.write("                 Changes: converted to JPEG, at most 2560 pixels wide.\n")
    fh.write("                 The package's copyright file is /usr/share/doc/avyx/wallpapers-copyright.\n\n")
    fh.write("avyx.jpg         the AVYX artwork given by the owner of AVYX OS.\n")
    fh.write("golden-hour.jpg, daylight-hills.jpg   original AVYX artwork drawn by tools/gen_wallpaper.py and tools/gen_wallpaper_day.py of this repository.\n")
if os.path.isfile(cr):
    import shutil; shutil.copyfile(cr, os.path.join(DOC, "wallpapers-copyright"))
print("wallpaper: added '%s' (%s), similarity %.3f, licence %s" % (name, d, c, lic))
PY
}
stage_wallpaper

setcap -r /usr/bin/kwin_wayland 2>&1 | tail -1 || true
useradd -m -s /bin/bash -u 1000 tester
echo 'tester ALL=(ALL) NOPASSWD:ALL' > /etc/sudoers.d/tester
mkdir -p /run/user/1000 && chown tester:tester /run/user/1000 && chmod 700 /run/user/1000
touch /tmp/marker; sleep 1

su tester -c "git clone -q $UPSTREAM_URL /home/tester/tahoe && cd /home/tester/tahoe && git checkout -q $UPSTREAM_REF && git log -1 --format=%H" > "$SCRATCH/upstream-commit.txt" || fail "cloning the theme"
cat "$SCRATCH/upstream-commit.txt"
bash "$WORK/tools/tahoe/avyxify.sh" /home/tester/tahoe || fail "avyxify"
chown -R tester:tester /home/tester/tahoe
mkdir -p "$SCRATCH/out"; chmod 777 "$SCRATCH/out"
# Panel Colorizer: the hidden helper widget that makes the menu bar's own background transparent. The pack installs it in its layout step,
# which only runs after a restart of the shell (not possible in a container). Without the package Plasma draws an "unavailable widget"
# placeholder with the KDE logo at the left of the bar, so it is put in place here, before the shell starts.
CZ=luisbocanegra.panel.colorizer
su tester -c "mkdir -p /home/tester/.local/share/plasma/plasmoids && rm -rf /home/tester/.local/share/plasma/plasmoids/$CZ && cp -a /home/tester/tahoe/src/offline/plasmoids/$CZ /home/tester/.local/share/plasma/plasmoids/$CZ" \
  || fail "installing the Panel Colorizer"

cat > /home/tester/session.sh <<SESSION
#!/bin/bash
export XDG_RUNTIME_DIR=/run/user/1000
export LANG=C.UTF-8 LC_ALL=C.UTF-8 LIBGL_ALWAYS_SOFTWARE=1 KWIN_COMPOSE=O2 QT_QPA_PLATFORM=wayland
OUT=$SCRATCH/out
pipewire > \$OUT/pipewire.log 2>&1 &
sleep 2; wireplumber > \$OUT/wireplumber.log 2>&1 &
sleep 2
kwin_wayland --virtual --socket wayland-0 --width 1280 --height 800 --no-lockscreen --xwayland > \$OUT/kwin.log 2>&1 &
sleep 6
export WAYLAND_DISPLAY=wayland-0 XDG_SESSION_TYPE=wayland XDG_CURRENT_DESKTOP=KDE KDE_FULL_SESSION=true XDG_SESSION_DESKTOP=KDE
xdg-user-dirs-update 2>/dev/null
dbus-update-activation-environment --all
kded6 > \$OUT/kded.log 2>&1 &
sleep 2
plasmashell > \$OUT/plasmashell.log 2>&1 &
sleep 20
echo "== plasmashell alive: \$(pgrep -c plasmashell)  kwin: \$(pgrep -c kwin_wayland)"
echo "== install"
cd /home/tester/tahoe
sudo env MTTKDE_NO_CONFIRM=1 MTTKDE_SKIP_PLASMA_CHECK=1 MAC_TAHOE_NO_UPDATE_CHECK=true HOME=/home/tester XDG_RUNTIME_DIR=\$XDG_RUNTIME_DIR \
  DBUS_SESSION_BUS_ADDRESS=\$DBUS_SESSION_BUS_ADDRESS WAYLAND_DISPLAY=\$WAYLAND_DISPLAY XDG_SESSION_TYPE=wayland XDG_CURRENT_DESKTOP=KDE \
  KDE_FULL_SESSION=true XDG_SESSION_DESKTOP=KDE LIBGL_ALWAYS_SOFTWARE=1 \
  timeout 1500 ./src/scripts/installer_backend.py install $THEME_MODE $FLAGS
echo "install exit: \$?"
sleep 8
echo "== first-login layout (the same script the installed system runs)"
sudo mkdir -p /usr/share/avyx/kde-theme/layouts && sudo cp /home/tester/tahoe/src/offline/layouts/*.js /usr/share/avyx/kde-theme/layouts/
mkdir -p /home/tester/.config/avyx && touch /home/tester/.config/avyx/tahoe-staged
AVYX_FIRSTRUN_NO_RESTART=1 timeout 600 sh $WORK/config/includes.chroot_after_packages/usr/libexec/avyx-kde-firstrun
echo "firstrun exit: \$?"
cat /home/tester/.config/avyx/kde-firstrun.log
sleep 6
echo "== Panel Colorizer check"
bash $WORK/tools/tahoe/colorizer-check.sh \$OUT
cp /home/tester/.config/avyx/kde-firstrun.log \$OUT/ 2>/dev/null
cp /home/tester/.config/plasma-org.kde.plasma.desktop-appletsrc \$OUT/appletsrc-after-layout 2>/dev/null
cp /home/tester/.config/plasmashellrc \$OUT/plasmashellrc-after-layout 2>/dev/null
pgrep -a "plasmashell|kwin_wayland|kded6" | cut -c1-150
SESSION
chmod +x /home/tester/session.sh
su tester -c "export LANG=C.UTF-8 LC_ALL=C.UTF-8 QT_QPA_PLATFORM=wayland LIBGL_ALWAYS_SOFTWARE=1; timeout 2200 dbus-run-session -- /home/tester/session.sh" || echo "session script exit $?"

H=/home/tester
# the installer's last step ("Restarting Plasma") cannot succeed in a container (it looks for the shell's process by user id), so its exit
# status is only reported; what counts is what was written and that the layout script ran against the live shell
grep -q "install exit: 0" "$LOG" || echo "note: the theme installer did not report exit 0 (expected in a container: Restarting Plasma; see above)"
echo "== sizes (home)"; (cd "$H" && du -sk .config .local/share/* .local/state .local/bin 2>/dev/null | sort -rn | head -16)

# evidence (small files): what the theme and the layout wrote
mkdir -p "$LOGDIR/cfg"
(cd "$H" && find .config -type f -size -300k -print0 | xargs -0 -I{} cp --parents {} "$LOGDIR/cfg/" 2>/dev/null)
cp "$SCRATCH/out/"*log* "$SCRATCH/out/appletsrc-after-layout" "$SCRATCH/out/plasmashellrc-after-layout" "$LOGDIR/" 2>/dev/null || true
cp "$SCRATCH/out/colorizer-check.txt" "$LOGDIR/" 2>/dev/null || true
rm -rf "$H/.config/avyx"   # the first-login marker and log of the test above must not travel
[ -f /usr/lib/x86_64-linux-gnu/qt6/plugins/plasma/applets/org.kde.mac.tahoe.liquid.globalmenu.so ] || fail "the menu bar widget was not built"
[ -f /usr/lib/x86_64-linux-gnu/qt6/plugins/plasma/applets/org.kde.mac.tahoe.liquid.taskmanager.so ] || fail "the dock widget was not built"
[ -s "$H/.config/kdeglobals" ] || fail "no kdeglobals written"
grep -q "Tahoe layout applied" "$SCRATCH/out/kde-firstrun.log" 2>/dev/null || fail "the layout script did not complete against the live shell"

# ---- icon themes: keep the one in use and the ones it inherits from (the pack writes 20+ variants, 440 MB)
default_icons=$(sed -n '/^\[Icons\]/,/^\[/{s/^Theme=//p}' "$H/.config/kdeglobals" | head -1)
echo "default icon theme: ${default_icons:-<none>}"
keep=" "
queue="${default_icons:-MacTahoeLiquidKde-Icons}"
n=0
while [ -n "$queue" ] && [ $n -lt 12 ]; do
  t=${queue%% *}; queue=${queue#"$t"}; queue=${queue# }; n=$((n+1))
  case "$keep" in *" $t "*) continue;; esac
  [ -d "$H/.local/share/icons/$t" ] || continue
  keep="$keep$t "
  for p in $(sed -n 's/^Inherits=//p' "$H/.local/share/icons/$t/index.theme" 2>/dev/null | head -1 | tr ',' ' '); do
    case "$p" in MacTahoeLiquidKde*) queue="$queue $p";; esac
  done
done
echo "icon themes kept:$keep"
EXCL=()
for d in "$H"/.local/share/icons/MacTahoeLiquidKde-Icons*; do
  [ -d "$d" ] || continue
  b=$(basename "$d")
  case "$keep" in *" $b "*) ;; *) EXCL+=(--exclude="./.local/share/icons/$b");; esac
done
# the Apple-logo icons of the pack's icon themes are not shipped (AVYX has its own logo)
for b in $keep; do
  find "$H/.local/share/icons/$b" \( -iname 'start-here*' -o -iname 'distributor-logo*' -o -iname '*apple.*' -o -iname 'apple-*' \) -print -delete 2>/dev/null
done | sed 's#^/home/tester/##' > "$SCRATCH/removed-logos.txt"
echo "removed logo icons: $(wc -l < "$SCRATCH/removed-logos.txt")"
# Whatever asks for the "start here" logo (a widget, a menu) gets the AVYX mark: without these files the lookup would fall through to the
# KDE logo of the Breeze theme that the pack's themes inherit from.
MARK="$WORK/config/includes.chroot_after_packages/usr/share/icons/hicolor/scalable/apps/avyx-logo.svg"
[ -s "$MARK" ] || fail "the AVYX mark icon is missing"
for b in $keep; do
  base="$H/.local/share/icons/$b"
  for d in apps/scalable places/scalable; do
    [ -d "$base/$d" ] || continue
    for n in start-here start-here-symbolic start-here-kde start-here-kde-symbolic start-here-kde-plasma start-here-kde-plasma-symbolic plasma; do
      cp "$MARK" "$base/$d/$n.svg"
    done
  done
  # the AVYX file manager (the default one of the image) takes the Finder-style face of the pack, as Dolphin does
  [ -e "$base/apps/scalable/file-manager.svg" ] && ln -sf file-manager.svg "$base/apps/scalable/avyx-files.svg"
done
chown -R tester:tester "$H/.local/share/icons" 2>/dev/null || true
{
  for b in $keep; do echo "dangling links in $b: $(find "$H/.local/share/icons/$b" -xtype l 2>/dev/null | wc -l)"; done
  for n in system-file-manager org.kde.dolphin file-manager avyx-files start-here start-here-kde-plasma plasma softwarecenter systemsettings network-wired-symbolic; do
    for b in $keep; do printf '%s %s: ' "$b" "$n"; find -L "$H/.local/share/icons/$b" -name "$n.svg" -type f 2>/dev/null | head -2 | sed "s#$H/.local/share/icons/##" | tr '\n' ' '; echo; done
  done
} > "$LOGDIR/icons-check.txt"

# ---- what must not travel: caches, the update checker, the display- and session-specific state
rm -f "$H/.config/autostart/mac-tahoe-update-notifications.desktop"
rm -f "$H/.config/plasma-org.kde.plasma.desktop-appletsrc" "$H/.config/plasmashellrc" "$H/.config/kwinoutputconfig.json" \
      "$H/.config/kactivitymanagerd-statsrc" "$H/.config/kactivitymanagerdrc" "$H/.config/ktimezonedrc" "$H/.config/spectaclerc" \
      "$H/.config/user-dirs.dirs" "$H/.config/user-dirs.locale"
rm -rf "$H/.config/dconf" "$H/.local/share/kactivitymanagerd" "$H/.local/share/baloo" "$H/.local/share/Trash" "$H/.local/share/klipper" \
       "$H/.local/share/user-places.xbel"* "$H/.local/share/mac-tahoe-liquid-kde/clipboard" "$H/.config/mac-tahoe-liquid-kde/clipboard.key"
# the pack's own state directory stays (its tools read it); Plasma's session state does not
find "$H/.local/state" -maxdepth 1 -type f -delete 2>/dev/null
rm -rf "$H/.local/state/UserFeedback.org.kde.plasmashell" "$H/.local/state/mac-tahoe-liquid-kde/crash_logs"
# the pack puts a shortcut to its diagnostic log on the desktop when a shell restart fails (it does in this container): not on every user's desktop
rm -f "$H/Desktop/crash_logs"
[ -L "$H/Desktop/crash_logs" ] && fail "the crash_logs shortcut is still on the desktop"

mkdir -p "$DEST.tmp/layouts"
(cd "$H" && tar --exclude=./tahoe --exclude=./.cache --exclude=./session.sh --exclude=./.bash_logout --exclude=./.bashrc --exclude=./.profile \
   --exclude=./.sudo_as_admin_successful "${EXCL[@]}" -cf - . | xz -9e -T0 > "$DEST.tmp/home.tar.xz")
# the compiled parts (KWin effects, the widgets' native plugins, the style, QML modules) and the KWin shaders
find / -xdev \( -path /proc -o -path /sys -o -path /home -o -path /var -o -path /tmp -o -path /run -o -path /root \) -prune -o -type f -newer /tmp/marker -print 2>/dev/null \
  | grep -e '^/usr/lib/x86_64-linux-gnu/qt6/' -e '^/usr/lib/x86_64-linux-gnu/qt5/' -e '^/usr/share/kwin/' -e '^/usr/local/' > "$SCRATCH/system-files.txt"
[ -s "$SCRATCH/system-files.txt" ] || fail "no compiled components found"
tar -cf - -T "$SCRATCH/system-files.txt" 2>/dev/null | xz -9e -T0 > "$DEST.tmp/system.tar.xz"
cp "$H"/tahoe/src/offline/layouts/*.js "$DEST.tmp/layouts/"
# ---- runtime packages: the libraries that the compiled parts link against and the QML modules that the widgets import, as Debian
# packages. The installer adds the ones that its KDE package set does not bring (it looks at what the new system lacks).
RT="$SCRATCH/runtime-packages.txt"
{
  { cat "$SCRATCH/system-files.txt"; find "$H/.local/bin" "$H/.local/lib" -type f 2>/dev/null; } | while read -r f; do
    [ -f "$f" ] && [ "$(head -c4 "$f" 2>/dev/null | tail -c3)" = "ELF" ] || continue
    ldd "$f" 2>/dev/null | awk '$2=="=>" && $3 ~ /^\// {print $3}'
  done | sort -u | while read -r lib; do
    p=$(dpkg -S "$lib" 2>/dev/null | head -1 | cut -d: -f1)
    [ -n "$p" ] || p=$(dpkg -S "$(readlink -f "$lib")" 2>/dev/null | head -1 | cut -d: -f1)
    [ -n "$p" ] && echo "$p"
  done
  python3 -I - "$H/tahoe/src/offline" "$LOGDIR/plasmashell.log" <<'PY'
import pathlib, re, subprocess, sys
root, log = pathlib.Path(sys.argv[1]), pathlib.Path(sys.argv[2])
qml = [pathlib.Path("/usr/lib/x86_64-linux-gnu/qt6/qml"), pathlib.Path("/usr/lib/qt6/qml")]
mods = set()
for p in root.rglob("*.qml"):
    try:
        txt = p.read_text(errors="ignore")
    except Exception:
        continue
    mods.update(m.group(1) for m in re.finditer(r"^\s*import\s+([A-Za-z_][\w.]*)", txt, re.M))
pk = set()
for mod in sorted(mods):
    rel = pathlib.Path(*mod.split("."))
    for q in qml:
        if (q / rel / "qmldir").exists():
            r = subprocess.run(["dpkg", "-S", str(q / rel / "qmldir")], capture_output=True, text=True)
            if r.returncode == 0:
                pk.add(r.stdout.split(":")[0].strip())
            break
# modules that the shell reported as "not installed" (packages named after Debian's convention, if they exist)
if log.exists():
    for m in set(re.findall(r'module \\?"([\w.]+)\\?" is not installed', log.read_text(errors="ignore"))):
        pk.add("qml6-module-" + m.lower().replace(".", "-").replace("_", "-"))
print("\n".join(sorted(pk)))
PY
} | sort -u | grep -v -E -- '-dev$|-dbg$|-doc$|^python3|^cmake|^g\+\+|^gcc|^make$' > "$RT.all"
while read -r p; do
  c=$(apt-cache policy "$p" 2>/dev/null | awk '/Candidate:/ {print $2; exit}')
  [ -n "$c" ] && [ "$c" != "(none)" ] && echo "$p"
done < "$RT.all" > "$RT"
echo "runtime packages: $(wc -l < "$RT")"
cp "$RT" "$DEST.tmp/runtime-packages.txt"
cp "$RT" "$LOGDIR/runtime-packages.txt" 2>/dev/null || true
# the pack's GTK, GNOME Shell, window-frame (xfwm4) and Plank themes as installed for the build user: GNOME and Xfce use them too
mkdir -p "$DEST.tmp/themes"
for v in Light Dark; do
  [ -d "$H/.themes/MacTahoeLiquidKde-$v" ] && cp -a "$H/.themes/MacTahoeLiquidKde-$v" "$DEST.tmp/themes/" || echo "note: GTK theme $v was not installed"
done
cp "$H/tahoe/LICENSE" "$DEST.tmp/LICENSE-GPL-3.0.txt"
cp "$H/tahoe/THIRD_PARTY_NOTICES.md" "$DEST.tmp/THIRD_PARTY_NOTICES.md"
cp -r "$H/tahoe/LICENSES" "$DEST.tmp/LICENSES"
cp "$WORK/tools/tahoe/NOTICE-TAHOE.txt" "$DEST.tmp/NOTICE-TAHOE.txt"
cp "$WORK/tools/tahoe/avyxify.sh" "$DEST.tmp/avyxify.sh"
cp "$SCRATCH/upstream-commit.txt" "$DEST.tmp/upstream-commit.txt"
cp "$SCRATCH/built-against.txt" "$DEST.tmp/built-against.txt"
cp "$SCRATCH/removed-logos.txt" "$DEST.tmp/removed-logos.txt"
(cd "$H" && find . -path ./tahoe -prune -o -type f -newer /tmp/marker -print | sed 's#^\./##' | sort) > "$DEST.tmp/files-home.txt"
cp "$SCRATCH/system-files.txt" "$DEST.tmp/files-system.txt"
for f in "$DEST.tmp"/home.tar.xz "$DEST.tmp"/system.tar.xz; do [ -s "$f" ] || fail "empty archive $f"; done
ls -la "$DEST.tmp"
date -u +%FT%TZ > "$DEST.tmp/staged-at.txt"
echo ok > "$DEST.tmp/status"
mkdir -p "$(dirname "$DEST")"
mv "$DEST.tmp" "$DEST"
echo "ok: $(du -sh "$DEST" | cut -f1) $(date -u +%FT%TZ)" > "$LOGDIR/tahoe-status.txt"
# evidence for the lab/ci branches (small files)
cp "$SCRATCH/out/"*.log "$LOGDIR/" 2>/dev/null || true
echo "== end $(date -u +%FT%TZ)"
