#!/bin/bash
# Runs inside a Debian 13 (trixie) container: can Plasma from Debian testing (forky) be installed on top of trixie with apt pinning?
OUT=${OUT:-/out}
mkdir -p "$OUT"
exec > >(tee "$OUT/mix.log") 2>&1
export DEBIAN_FRONTEND=noninteractive
echo "== start $(date -u +%FT%TZ)"
apt-get update -qq && apt-get install -y -qq --no-install-recommends ca-certificates gnome-core-less 2>/dev/null >/dev/null || true
cat > /etc/apt/sources.list.d/avyx-forky.sources <<'SRC'
Types: deb
URIs: http://deb.debian.org/debian
Suites: forky
Components: main
Signed-By: /usr/share/keyrings/debian-archive-keyring.gpg
SRC
cat > /etc/apt/preferences.d/avyx-forky.pref <<'PREF'
Package: *
Pin: release n=forky
Pin-Priority: 100
PREF
apt-get update 2>&1 | tail -8
policy=$(apt-cache policy plasma-desktop | head -8); echo "$policy"
PKGS="kde-plasma-desktop sddm plasma-nm konsole dolphin qt6-style-kvantum systemsettings kwin-wayland kwin-x11"
echo "== simulate"
apt-get -s -y --no-install-recommends -t forky install $PKGS > "$OUT/mix-sim.txt" 2>&1; echo "sim exit $?"
grep -c '^Inst ' "$OUT/mix-sim.txt"; grep '^Remv ' "$OUT/mix-sim.txt" | head -20; tail -5 "$OUT/mix-sim.txt"
grep '^Inst ' "$OUT/mix-sim.txt" | grep -i "libc6\|libstdc\|qt6-base\|plasma-workspace \|kwin-wayland " | head
echo "== real install"
( time apt-get -y --no-install-recommends -t forky install $PKGS ) > "$OUT/mix-install.txt" 2>&1; echo "install exit $?"
tail -12 "$OUT/mix-install.txt" | cut -c1-200
du -sh /usr /var/cache/apt/archives | cat
dpkg -l | awk '/^ii/{print $2" "$3}' | grep -E "^(plasma-desktop|plasma-workspace|kwin-wayland|libqt6core6t64|libc6|systemsettings) " 
echo "== end $(date -u +%FT%TZ)"
