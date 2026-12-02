# sourced by run.sh after the first screenshot; $OUT, $ROOT, shot() and PATH (with avyx-ctl) are available
ctl() { avyx-ctl "$1" >>"$OUT/ctl.log" 2>&1 || echo "ctl $1 failed" >>"$OUT/ctl.log"; sleep "${2:-1.2}"; }

ctl testhover:3 1.5
shot 02-dock-hover
ctl testhover:-1 1

ctl launcher 1.8
shot 03-launcher
ctl about 1.2
shot 04-launcher-about
ctl launcher 0.8
ctl "spotlight:cal" 1.8
shot 05-spotlight-apps
ctl "spotlight:12*(3+4)" 1.5
shot 06-spotlight-calc
ctl "spotlight:hom" 1.5
shot 07-spotlight-files
ctl spotlight 0.8
# ---- top-bar panels: every status icon opens its own panel (there is no Control Center any more)
gdbus call --session --dest org.freedesktop.Notifications --object-path /org/freedesktop/Notifications \
    --method org.freedesktop.Notifications.Notify "Files" 0 "" "Download finished" "archive.zip was saved to Downloads" "[]" "{}" 4000 >>"$OUT/ctl.log" 2>&1
gdbus call --session --dest org.freedesktop.Notifications --object-path /org/freedesktop/Notifications \
    --method org.freedesktop.Notifications.Notify "Calendar" 0 "" "Team sync at 15:00" "Room 4, bring the demo" "[]" "{}" 4000 >>"$OUT/ctl.log" 2>&1
sleep 5
for p in wifi bluetooth volume battery clock notifications power; do
    ctl "panel:$p" 2.0
    shot "08-panel-$p"
    ctl "panel:$p" 0.8
done
ctl "panel:wifi" 1.0
ctl "panel:volume" 1.5
shot 08-panel-switch-closes-previous
ctl "panel:volume" 0.8

# ---- apps (run directly so their stderr is captured), with a demo home directory
DEMO="$(mktemp -d)"
mkdir -p "$DEMO"/{Desktop,Documents,Downloads,Music,Pictures,Videos,Projects,.config}
printf 'Hello from AVYX OS\nBuild beyond limits.\n' > "$DEMO/Documents/notes.txt"
printf 'print("hi")\n' > "$DEMO/Projects/app.py"
cp "$ROOT/src/data/share/avyx/wallpapers/default.jpg" "$DEMO/Pictures/sunset.jpg"
cp "$ROOT/src/data/share/avyx/wallpapers/default.jpg" "$DEMO/Pictures/bridge.jpg"
head -c 1048576 /dev/urandom > "$DEMO/Downloads/archive.zip"
echo x > "$DEMO/Music/song.mp3"; echo x > "$DEMO/Videos/clip.mp4"
export APPHOME="$DEMO"
app() {   # app NAME COMMAND...
    local name="$1"; shift
    HOME="$DEMO" XDG_CONFIG_HOME="$DEMO/.config" "$@" >"$OUT/app-$name.log" 2>&1 &
    local pid=$!
    sleep "${WAIT:-5}"
    shot "$name"
    kill $pid 2>/dev/null; sleep 1
}
app 10-files avyx-files
app 11-settings-network avyx-settings network
app 12-settings-display avyx-settings display
app 13-settings-appearance avyx-settings appearance
app 14-settings-about avyx-settings about
app 15-calculator avyx-calculator
app 16-editor avyx-editor "$DEMO/Documents/notes.txt"
app 17-photos avyx-photos
app 18-photo-view avyx-photos "$DEMO/Pictures/sunset.jpg"
app 19-screenshot avyx-screenshot
inst() {  # inst NAME PAGE [WAIT]
    AVYX_INSTALLER_DEMO="$2" WAIT="${3:-5}" app "$1" avyx-installer
}
inst 20-installer-welcome welcome
inst 21-installer-disk disk
inst 22-installer-account account
inst 23-installer-review review
inst 24-installer-progress install 5
inst 25-installer-done done 14

ctl files 1

# ---- window tracking (avyx-wm): dock running dots, top-bar app name, focus instead of a second launch, window actions
( sleep 40 ) | avyx-wm >"$OUT/wm-direct.log" 2>&1 &
HOME="$DEMO" XDG_CONFIG_HOME="$DEMO/.config" avyx-calculator >"$OUT/app-30-calc.log" 2>&1 &
sleep 4
HOME="$DEMO" XDG_CONFIG_HOME="$DEMO/.config" avyx-files >"$OUT/app-30-files.log" 2>&1 &
sleep 5
shot 30-windows-open
ctl "open:calculator" 1.5
echo "calculator processes after dock click: $(pgrep -fc 'avyx-calculator')" >>"$OUT/ctl.log"
shot 31-focus-calculator
ctl window:minimize 1.5
shot 32-minimized
ctl "open:calculator" 1.5
shot 33-restored
ctl window:close 1.5
shot 34-closed
echo "calculator processes after close: $(pgrep -fc 'avyx-calculator')" >>"$OUT/ctl.log"
pkill -f avyx-calculator; pkill -f avyx-files; sleep 1
cat "$OUT/wm-direct.log" | head -40 >>"$OUT/ctl.log"

# ---- notifications: D-Bus Notify -> pop-ups, history in the Control Center
gdbus call --session --dest org.freedesktop.Notifications --object-path /org/freedesktop/Notifications \
    --method org.freedesktop.Notifications.Notify "Files" 0 "avyx-files" "Download finished" "report.pdf was saved to your Downloads folder" "[]" "{}" 0 >>"$OUT/ctl.log" 2>&1
sleep 0.6
gdbus call --session --dest org.freedesktop.Notifications --object-path /org/freedesktop/Notifications \
    --method org.freedesktop.Notifications.Notify "Calendar" 0 "" "Study session" "Maths revision starts in 10 minutes" "[]" "{}" 0 >>"$OUT/ctl.log" 2>&1
sleep 1.5
shot 40-notifications
ctl cc 1.8
shot 41-control-center-notes
ctl cc 0.8
gdbus call --session --dest org.freedesktop.Notifications --object-path /org/freedesktop/Notifications \
    --method org.freedesktop.Notifications.GetServerInformation >>"$OUT/ctl.log" 2>&1

# ---- icon theme: AVYX Aura selected, every icon resolves and loads
python3 -I -c "import sys; sys.path.insert(0, '$ROOT/src'); exec(open('$ROOT/tools/ui_preview/icon_check.py').read())" >"$OUT/icon-theme.txt" 2>&1
cat "$OUT/icon-theme.txt"

# ---- lock screen: lock, wrong password, right password
ctl lock 2
shot 50-lock-screen
ctl "lockpw:wrong" 1.2
shot 51-lock-wrong-password
ctl "lockpw:avyx" 1.8
shot 52-unlocked
ctl lock 1.5
ctl "files" 1
shot 53-locked-ignores-commands
ctl "lockpw:avyx" 1.5
