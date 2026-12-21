// AVYX top bar for KDE Plasma: the AVYX wordmark and, in bold next to it, the name of the application that is in front
// ("Desktop" when no window is active), like the left end of the top bar of the AVYX desktop.
import QtQuick
import QtQuick.Layouts
import org.kde.plasma.plasmoid
import org.kde.plasma.components as PlasmaComponents3
import org.kde.kirigami as Kirigami
import org.kde.taskmanager as TaskManager

PlasmoidItem {
    id: root

    preferredRepresentation: fullRepresentation

    // the wordmark is light for a dark bar and dark for a light bar
    readonly property bool lightText: Kirigami.Theme.textColor.hslLightness > 0.5
    readonly property int markHeight: Math.round(Kirigami.Units.gridUnit * 0.5)
    property string appName: "Desktop"

    TaskManager.TasksModel {
        id: tasks
    }

    function refresh() {
        var i = tasks.activeTask;
        var n = "";
        if (i && i.valid) {
            n = tasks.data(i, TaskManager.AbstractTasksModel.AppName);
        }
        var names = {"avyx-files": "Files", "avyx-store": "Store", "avyx-settings": "Settings", "avyx-installer": "Installer",
                     "org.avyx.files": "Files", "org.avyx.store": "Store", "org.avyx.settings": "Settings", "org.avyx.installer": "Installer",
                     "brave-browser": "Brave", "org.kde.dolphin": "Files", "org.kde.konsole": "Terminal"};
        appName = (n && n.length > 0) ? (names[n] !== undefined ? names[n] : n) : "Desktop";
    }

    Connections {
        target: tasks
        function onActiveTaskChanged() { root.refresh(); }
    }

    Component.onCompleted: refresh()

    fullRepresentation: RowLayout {
        spacing: Kirigami.Units.largeSpacing
        Layout.minimumWidth: implicitWidth
        Layout.preferredWidth: implicitWidth

        Image {
            Layout.alignment: Qt.AlignVCenter
            Layout.preferredHeight: root.markHeight
            Layout.preferredWidth: Math.round(root.markHeight * 420 / 63)
            source: root.lightText ? "file:///usr/share/avyx/branding/avyx-wordmark-white.png" : "file:///usr/share/avyx/branding/avyx-wordmark-dark.png"
            sourceSize.height: root.markHeight * 3
            fillMode: Image.PreserveAspectFit
            smooth: true
            mipmap: true
        }

        PlasmaComponents3.Label {
            Layout.alignment: Qt.AlignVCenter
            Layout.maximumWidth: Kirigami.Units.gridUnit * 14
            text: root.appName
            font.weight: Font.Bold
            elide: Text.ElideRight
        }
    }
}
