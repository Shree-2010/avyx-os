sed -i 's/^Components: main$/Components: main contrib non-free non-free-firmware/' /etc/apt/sources.list.d/debian.sources
dpkg --add-architecture i386
apt-get update -qq
DEBIAN_FRONTEND=noninteractive apt-get install -y -qq --no-install-recommends wine wine64 libwine wine32:i386 libwine:i386 binutils binutils-mingw-w64-x86-64 binutils-mingw-w64-i686 python3 xvfb xauth ca-certificates > /dev/null
du -sm /usr/lib/x86_64-linux-gnu/wine /usr/lib/i386-linux-gnu/wine
du -sm /usr/lib/x86_64-linux-gnu/wine/* /usr/lib/i386-linux-gnu/wine/* | sort -rn | head -12
python3 /w/probe.py
export WINEPREFIX=/tmp/pfx WINEDEBUG=-all
echo "=== BEFORE strip";  xvfb-run -a /usr/lib/wine/wine64 cmd /c echo hello64
du -sm /usr/lib/x86_64-linux-gnu/wine/x86_64-windows /usr/lib/i386-linux-gnu/wine/i386-windows 2>/dev/null
n=0
for f in $(find /usr/lib/x86_64-linux-gnu/wine/x86_64-windows -type f); do head -c2 "$f" | grep -q MZ && x86_64-w64-mingw32-strip --strip-debug "$f" 2>/dev/null && n=$((n+1)); done 2>/dev/null
echo "stripped x86_64 PE files: $n"
n=0
for f in $(find /usr/lib/i386-linux-gnu/wine/i386-windows /usr/lib/x86_64-linux-gnu/wine/i386-windows -type f 2>/dev/null); do head -c2 "$f" | grep -q MZ && i686-w64-mingw32-strip --strip-debug "$f" 2>/dev/null && n=$((n+1)); done
echo "stripped i386 PE files: $n"
du -sm /usr/lib/x86_64-linux-gnu/wine /usr/lib/i386-linux-gnu/wine
rm -rf /tmp/pfx
echo "=== AFTER strip";  xvfb-run -a /usr/lib/wine/wine64 cmd /c echo hello64_after_strip
xvfb-run -a /usr/lib/wine/wine64 reg query 'HKCU\Software\Wine' 2>&1 | head -3
dpkg -L wine64 | grep -i "bin" | head; ls /usr/lib/wine
