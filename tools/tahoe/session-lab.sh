#!/bin/bash
# Runs inside a Debian testing (forky) container as root: a headless Plasma 6.7 session (KWin virtual output + plasmashell, software
# rendering), the upstream Tahoe-style KDE theme (macos-tahoe-liquid-kde, GPL-3.0) installed into it, and screenshots of the result.
OUT=${OUT:-/out}
mkdir -p "$OUT"
exec > >(tee "$OUT/lab.log") 2>&1
export DEBIAN_FRONTEND=noninteractive
UPSTREAM_REF=${UPSTREAM_REF:-v0.116.1}
echo "== start $(date -u +%FT%TZ)"
apt-get update -qq
apt-get install -y -qq --no-install-recommends sudo git ca-certificates python3 python3-pil librsvg2-bin xz-utils zstd unzip \
  kde-plasma-desktop kwin-style-aurorae plasma-nm konsole dolphin qt6-style-kvantum qt5-style-kvantum systemsettings kde-spectacle xwayland \
  mesa-vulkan-drivers libgl1-mesa-dri libegl-mesa0 libgbm1 qmake6 qt6-base-dev qt6-base-private-dev qt6-declarative-dev cmake \
  extra-cmake-modules g++ make pkgconf libglib2.0-bin gsettings-desktop-schemas dconf-gsettings-backend dbus dbus-x11 \
  dbus-user-session libkf6config-bin qdbus-qt6 desktop-file-utils xdg-user-dirs fonts-inter procps psmisc libcap2-bin grim pipewire pipewire-bin wireplumber >/dev/null 2>"$OUT/apt-base.err" || cat "$OUT/apt-base.err"
echo "plasma: $(dpkg-query -W -f='${Version}' plasma-workspace)  qt: $(qmake6 --version 2>&1 | tail -1)"
# kwin_wayland carries a file capability (cap_sys_nice) that a container without that capability refuses to exec
setcap -r /usr/bin/kwin_wayland 2>&1 | tail -1; getcap /usr/bin/kwin_wayland
useradd -m -s /bin/bash -u 1000 tester
echo 'tester ALL=(ALL) NOPASSWD:ALL' > /etc/sudoers.d/tester
mkdir -p /run/user/1000 && chown tester:tester /run/user/1000 && chmod 700 /run/user/1000
touch /tmp/marker; sleep 1
su tester -c "git clone -q https://github.com/lestercorderomurillo/macos-tahoe-liquid-kde.git /home/tester/tahoe && cd /home/tester/tahoe && git checkout -q $UPSTREAM_REF && git log -1 --format=%H"
if [ -x /work/tools/tahoe/avyxify.sh ]; then
  echo "== avyxify"; bash /work/tools/tahoe/avyxify.sh /home/tester/tahoe; chown -R tester:tester /home/tester/tahoe
fi
chmod 777 "$OUT"

cat > /home/tester/session.sh <<'SESSION'
#!/bin/bash
export XDG_RUNTIME_DIR=/run/user/1000
export LANG=C.UTF-8 LC_ALL=C.UTF-8 LIBGL_ALWAYS_SOFTWARE=1 KWIN_COMPOSE=O2 QT_QPA_PLATFORM=wayland
OUT=/out
echo "== session start"
shot() { # name: tries Spectacle, then grim; never blocks for long
  timeout 20 spectacle -b -n -f -o "$OUT/$1.png" >> $OUT/spectacle.log 2>&1; echo "spectacle exit $?"
  [ -s "$OUT/$1.png" ] || { timeout 30 grim "$OUT/$1.png" >> $OUT/spectacle.log 2>&1; echo "grim exit $?"; }
  ls -la "$OUT/$1.png" 2>&1 | cut -c1-120
}
pipewire > $OUT/pipewire.log 2>&1 &
sleep 2; wireplumber > $OUT/wireplumber.log 2>&1 &
sleep 2
KWIN_WAYLAND_NO_PERMISSION_CHECKS=1 kwin_wayland --virtual --socket wayland-0 --width 1280 --height 800 --no-lockscreen --xwayland > $OUT/kwin.log 2>&1 &
sleep 6
export WAYLAND_DISPLAY=wayland-0 XDG_SESSION_TYPE=wayland XDG_CURRENT_DESKTOP=KDE KDE_FULL_SESSION=true XDG_SESSION_DESKTOP=KDE
xdg-user-dirs-update 2>/dev/null
dbus-update-activation-environment --all
kded6 > $OUT/kded.log 2>&1 &
sleep 2
plasmashell > $OUT/plasmashell.log 2>&1 &
sleep 20
echo "== plasmashell alive: $(pgrep -c plasmashell)  kwin: $(pgrep -c kwin_wayland)"
shot shot-0-stock
echo "== install"
cd /home/tester/tahoe
sudo env MTTKDE_NO_CONFIRM=1 MTTKDE_SKIP_PLASMA_CHECK=1 MAC_TAHOE_NO_UPDATE_CHECK=true HOME=/home/tester XDG_RUNTIME_DIR=$XDG_RUNTIME_DIR \
  DBUS_SESSION_BUS_ADDRESS=$DBUS_SESSION_BUS_ADDRESS WAYLAND_DISPLAY=$WAYLAND_DISPLAY XDG_SESSION_TYPE=wayland XDG_CURRENT_DESKTOP=KDE \
  KDE_FULL_SESSION=true XDG_SESSION_DESKTOP=KDE LIBGL_ALWAYS_SOFTWARE=1 \
  timeout 1500 ./src/scripts/installer_backend.py install --dark ${INSTALL_FLAGS} 
echo "install exit: $?"
sleep 25
shot shot-1-installed
pgrep -a "plasmashell|kwin_wayland|kded6" | cut -c1-150
SESSION
chmod +x /home/tester/session.sh
FLAGS=${INSTALL_FLAGS:---no-wallpapers --no-fonts --no-sounds --no-sddm --no-plymouth --no-firefox --no-terminal --no-nautilus --no-nautilus-bookmarks --no-portals}
su tester -c "export LANG=C.UTF-8 LC_ALL=C.UTF-8 QT_QPA_PLATFORM=wayland LIBGL_ALWAYS_SOFTWARE=1; INSTALL_FLAGS='$FLAGS' timeout 2400 dbus-run-session -- /home/tester/session.sh"
echo "== aurorae packages"; apt-cache search aurorae | head; dpkg -S org.kde.kwin.aurorae 2>/dev/null | head -3; find /usr/lib -name '*aurorae*' 2>/dev/null | head -5
echo "== sizes (home)"
(cd /home/tester && du -sk .config .local/share/* .local/state 2>/dev/null | sort -rn | head -25)
(cd /home/tester/.local/share/icons 2>/dev/null && du -sk * | sort -rn | head -30)
(cd /home/tester/.local/share/plasma 2>/dev/null && du -sk * | sort -rn | head)
echo "== config files"; ls -la /home/tester/.config | head -60
echo "== kwin log"; tail -20 "$OUT/kwin.log" | cut -c1-200
echo "== plasmashell log"; tail -25 "$OUT/plasmashell.log" | cut -c1-200
echo "== files written (home)"
(cd /home/tester && find . -path ./tahoe -prune -o -type f -newer /tmp/marker -print) > "$OUT/files-home.txt"; wc -l "$OUT/files-home.txt"
find / -xdev \( -path /proc -o -path /sys -o -path /home/tester -o -path /var/lib/apt -o -path /var/cache -o -path /var/lib/dpkg -o -path /usr/share/doc -o -path /usr/share/man -o -path /out -o -path /tmp -o -path /run -o -path /var/log \) -prune -o -type f -newer /tmp/marker -print 2>/dev/null | grep -v -e '^/usr/include' -e '^/usr/lib/python3' -e '^/usr/lib/\(gcc\|llvm\)' -e '^/usr/share/\(cmake\|ECM\|locale\)' > "$OUT/files-system.txt"; wc -l "$OUT/files-system.txt"
mkdir -p "$OUT/cfg" "$OUT/bundle"
(cd /home/tester && tar -cf - .config .local/state .local/share/mac-tahoe-liquid-kde .local/share/aurorae .local/share/color-schemes .local/share/kwin .local/share/applications .local/share/desktoptheme .local/share/look-and-feel 2>/dev/null | tar -xf - -C "$OUT/cfg")
(cd /home/tester/.local/share && find plasma -maxdepth 3 | head -80 > "$OUT/cfg/plasma-tree.txt")
(cd /home/tester && cat .config/kdeglobals | head -80 > "$OUT/cfg/kdeglobals.txt")
find "$OUT/cfg" -type f -size +300k -delete
chmod -R a+rX "$OUT/cfg"; du -sk "$OUT/cfg"
(cd /home/tester && tar --exclude=./tahoe --exclude=./.cache --exclude=./session.sh --exclude=.local/share/icons/MacTahoeLiquidKde-Icons-Glass-* --exclude=.local/share/icons/MacTahoeLiquidKde-Icons-Clear-* -cf - . | zstd -q -19 -T0 > "$OUT/bundle/home.tar.zst")
grep -e '^/usr/' -e '^/etc/' "$OUT/files-system.txt" | grep -v -e '/usr/share/icons/Adwaita' -e '/usr/share/applications/mimeinfo' -e '/usr/lib/x86_64-linux-gnu/gtk-3.0' -e '/usr/share/glib-2.0' | tar -cf - -T - 2>/dev/null | zstd -q -19 -T0 > "$OUT/bundle/system.tar.zst"
ls -la "$OUT/bundle"
echo "== end $(date -u +%FT%TZ)"
