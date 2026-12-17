#!/bin/bash
# Resolves every desktop of config/desktops.conf against Debian 13 (apt simulation, nothing is installed) and prints what the
# installer will download. Run inside a debian:trixie container. Exit status 1 when a package name does not exist.
set -u
cd "$(dirname "$0")/.."
export DEBIAN_FRONTEND=noninteractive
for f in /etc/apt/sources.list.d/debian.sources; do
  [ -f "$f" ] && sed -i 's/^Components: main$/Components: main contrib non-free non-free-firmware/' "$f"
done
apt-get update -qq >/dev/null
rc=0
while IFS='|' read -r id title dm session dl disk pkgs; do
  case "$id" in ''|'#'*) continue;; esac
  [ "$id" = avyx ] && continue
  echo "== $id ($title): $pkgs"
  out="$(apt-get install -s --no-install-recommends $pkgs 2>&1)"
  if ! echo "$out" | grep -q '^Inst '; then echo "$out" | tail -8; echo "FAIL $id: the packages cannot be resolved"; rc=1; continue; fi
  n=$(echo "$out" | grep -c '^Inst ')
  uris=$(apt-get install -y --no-install-recommends --print-uris -qq $pkgs 2>/dev/null | grep -c "^'")
  bytes=$(apt-get install -y --no-install-recommends --print-uris -qq $pkgs 2>/dev/null | awk '/^'"'"'/ {s+=$3} END {printf "%d", s}')
  need=$(echo "$out" | sed -n 's/^After this operation, \(.*\) of additional disk space will be used\./\1/p')
  echo "RESULT $id: $n packages to install, download $((bytes/1000000)) MB ($uris files), disk $need (counted on a bare Debian, the AVYX image already has some of these)"
  for k in "$dm" "$session" kwin-wayland kwin-x11 plasma-workspace gnome-shell xfce4-session xserver-xorg-core; do
    echo "$out" | grep -q "^Inst $k " && echo "  has: $k"
  done
done < config/desktops.conf
exit $rc
