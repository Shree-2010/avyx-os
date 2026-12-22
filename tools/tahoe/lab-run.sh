#!/bin/bash
# Runs inside a Debian testing (forky) container as root. Lab run 1: install the upstream macOS-Tahoe-style KDE theme
# (macos-tahoe-liquid-kde, GPL-3.0) headlessly and record what it needs and what it writes. Output goes to $OUT.
OUT=${OUT:-/out}
mkdir -p "$OUT"
exec > >(tee "$OUT/lab.log") 2>&1
export DEBIAN_FRONTEND=noninteractive
UPSTREAM_REF=${UPSTREAM_REF:-v0.116.1}
echo "== start $(date -u +%FT%TZ)"
apt-get update -qq
apt-get install -y -qq --no-install-recommends sudo git ca-certificates python3 python3-pil librsvg2-bin \
  plasma-workspace kwin-wayland dolphin systemsettings xz-utils zstd unzip qmake6 qt6-base-dev qt6-base-private-dev qt6-declarative-dev cmake extra-cmake-modules g++ make pkgconf libxcb-cursor0 libglib2.0-bin gsettings-desktop-schemas dconf-gsettings-backend dbus dbus-x11 dbus-user-session libkf6config-bin qdbus-qt6 desktop-file-utils >/dev/null 2>"$OUT/apt-base.err" || { cat "$OUT/apt-base.err"; }
echo "plasmashell: $(QT_QPA_PLATFORM=offscreen plasmashell --version 2>&1 | tail -1)"
echo "qt: $(qmake6 --version 2>&1 | tail -1)"
cat /etc/os-release | head -3
useradd -m -s /bin/bash tester
echo 'tester ALL=(ALL) NOPASSWD:ALL' > /etc/sudoers.d/tester
touch /tmp/marker; sleep 1
su tester -c "git clone -q https://github.com/lestercorderomurillo/macos-tahoe-liquid-kde.git /home/tester/tahoe && cd /home/tester/tahoe && git checkout -q $UPSTREAM_REF && git log -1 --format=%H"
if [ -x /work/tools/tahoe/avyxify.sh ]; then
  echo "== avyxify"; bash /work/tools/tahoe/avyxify.sh /home/tester/tahoe; chown -R tester:tester /home/tester/tahoe
fi
cd /home/tester/tahoe
echo "== install"
FLAGS=${INSTALL_FLAGS:---no-apply-theme --no-wallpapers --no-fonts --no-sounds --no-sddm --no-plymouth --no-firefox --no-terminal --no-layout --no-nautilus --no-nautilus-bookmarks --no-portals}
su tester -c "cd /home/tester/tahoe && export XDG_RUNTIME_DIR=/tmp/xdg-tester && mkdir -p \$XDG_RUNTIME_DIR && chmod 700 \$XDG_RUNTIME_DIR && timeout 3000 dbus-run-session -- sudo --preserve-env=DBUS_SESSION_BUS_ADDRESS env MTTKDE_NO_CONFIRM=1 MTTKDE_SKIP_PLASMA_CHECK=1 MAC_TAHOE_NO_UPDATE_CHECK=true HOME=/home/tester XDG_RUNTIME_DIR=\$XDG_RUNTIME_DIR ./src/scripts/installer_backend.py install --dark $FLAGS" ; echo "install exit: $?"
echo "== files written (system)"
find / -xdev \( -path /proc -o -path /sys -o -path /home/tester/tahoe -o -path /var/lib/apt -o -path /var/cache -o -path /var/lib/dpkg -o -path /usr/share/doc -o -path /usr/share/man -o -path /out -o -path /tmp \) -prune -o -type f -newer /tmp/marker -print 2>/dev/null \
  | grep -v -e '^/usr/lib/x86_64-linux-gnu/\(qt6\|libKF6\|libQt6\|libKirigami\)' -e '^/usr/share/\(locale\|icons/hicolor\|applications\|mime\|zoneinfo\)' -e '^/usr/lib/python3' -e '^/usr/include' -e '^/lib/' -e '^/usr/lib/x86_64-linux-gnu/lib' -e '^/var/log' -e '^/etc/ssl' -e '^/usr/lib/\(gcc\|llvm\)' -e '^/usr/libexec/\(gcc\)' -e '^/usr/bin/' -e '^/usr/lib/cmake' -e '^/usr/share/\(cmake\|ECM\|bash-completion\|perl\|gcc\)' > "$OUT/files-system.txt"
wc -l "$OUT/files-system.txt"
grep -e mac-tahoe -e MacTahoe -e kwin -e plasma -e sddm -e plymouth -e '/etc/' "$OUT/files-system.txt" | head -150
echo "== files written (home)"
(cd /home/tester && find . -path ./tahoe -prune -o -type f -newer /tmp/marker -print | head -300) | tee "$OUT/files-home.txt" | head -150
du -sh /home/tester/.local /home/tester/.config /home/tester/.cache 2>/dev/null
echo "== end $(date -u +%FT%TZ)"
