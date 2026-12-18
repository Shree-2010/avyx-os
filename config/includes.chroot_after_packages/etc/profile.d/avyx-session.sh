# Start the AVYX desktop on the first virtual terminal, for normal users, when the AVYX desktop is the chosen desktop
# (the installer writes "avyx" to /etc/avyx/desktop; GNOME, KDE Plasma and Xfce start from their own sign-in screens).
if [ -z "$WAYLAND_DISPLAY" ] && [ "$(id -u)" != 0 ] && [ "$(tty 2>/dev/null)" = "/dev/tty1" ] && [ "$(cat /etc/avyx/desktop 2>/dev/null)" = avyx ]; then
    exec /usr/bin/avyx-session
fi
