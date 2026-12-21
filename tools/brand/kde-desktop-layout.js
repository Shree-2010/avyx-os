// AVYX OS layout for KDE Plasma (replaces the layout of the MacTahoe look-and-feel packages; tools/fetch-mactahoe-themes.sh
// copies it into them). A top bar with the AVYX wordmark and the name of the application in front, the global menu of the
// application, the system tray and the clock; a dock at the bottom; the clock and calendar widgets on the desktop.

var panel = new Panel
panel.location = "top"
panel.height = 2 * Math.floor(gridUnit * 1.6 / 2)

// the AVYX wordmark + name of the front application (usr/share/plasma/plasmoids/org.avyx.logo)
panel.addWidget("org.avyx.logo")
// the menus of the front application (File Edit View ...) for applications that export them, as in a Mac menu bar
panel.addWidget("org.kde.plasma.appmenu")
panel.addWidget("org.kde.plasma.panelspacer")
panel.addWidget("org.kde.plasma.systemtray")
var clock = panel.addWidget("org.kde.plasma.digitalclock")
clock.currentConfigGroup = ["Appearance"]
clock.writeConfig("showDate", true)

// the dock: launcher, applications, trash
var dock = new Panel
dock.location = "bottom"
dock.lengthMode = "fit"
dock.hiding = "dodgewindows"
dock.height = 64
dock.floating = true

var launcher = dock.addWidget("org.kde.plasma.kickoff")
launcher.currentConfigGroup = ["Shortcuts"]
launcher.writeConfig("global", "Alt+F1")
launcher.currentConfigGroup = ["General"]
launcher.writeConfig("icon", "/usr/share/icons/hicolor/scalable/apps/avyx-logo.svg")

var tasks = dock.addWidget("org.kde.plasma.icontasks")
tasks.currentConfigGroup = ["General"]
tasks.writeConfig("launchers", [
    "applications:org.kde.dolphin.desktop",
    "applications:brave-browser.desktop",
    "applications:avyx-store.desktop",
    "applications:org.kde.konsole.desktop",
    "applications:systemsettings.desktop"
])
dock.addWidget("org.kde.plasma.marginsseparator")
dock.addWidget("org.kde.plasma.trash")

// widgets on the desktop: the analogue clock and the month calendar, at the right. These are Plasma's own; once the AVYX widgets
// (avyx-shell --widgets, started by /usr/libexec/avyx-kde-widgets) are running, those take their place and these are removed.
try {
    var geo = screenGeometry(0)
    var desktops = desktopsForActivity(currentActivity())
    if (desktops.length > 0) {
        var d = desktops[0]
        d.wallpaperPlugin = "org.kde.image"
        d.currentConfigGroup = ["Wallpaper", "org.kde.image", "General"]
        d.writeConfig("Image", "file:///usr/share/avyx/wallpapers/daylight.jpg")
        var s = Math.max(1, Math.min(geo.width / 1280, geo.height / 800))
        var cw = Math.round(330 * s)
        var left = geo.x + geo.width - cw - Math.round(28 * s)
        d.addWidget("org.kde.plasma.analogclock", left, Math.round(64 * s), Math.round(170 * s), Math.round(170 * s))
        d.addWidget("org.kde.plasma.calendar", left, Math.round(250 * s), cw, Math.round(300 * s))
    }
} catch (e) {
}
