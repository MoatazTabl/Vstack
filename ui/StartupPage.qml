import QtQuick
import Vstack

Item {
    id: root

    property bool active
    property bool services
    property bool history
    property bool busy
    property var pending: null
    readonly property int lower: width < 640 && !history ? 34 : 0
    signal back()
    readonly property var rows: (Ui.autostart.rows ?? []).filter(entry => {
        const words = search.text.trim().toLowerCase();
        return entry.login !== services && (entry.name.toLowerCase().includes(words) || entry.id.toLowerCase().includes(words));
    })

    function scan(action: var): void {
        busy = Ui.call({do: "autostart", scan: true, action: action})?.started ?? false;
        if (!busy && action === null && active)
            retry.restart();
    }
    onActiveChanged: {
        pending = null;
        if (active) {
            Ui.autostart = {};
            if (!history)
                scan(null);
        } else {
            retry.stop();
            Ui.call({do: "autostart", scan: false});
            Ui.autostart = {};
        }
    }

    Timer {
        id: retry
        interval: 500
        onTriggered: if (root.active) root.scan(null)
    }
    Connections {
        target: Ui
        function onAutostartChanged(): void {
            if (Ui.autostart.rows !== undefined)
                root.busy = false;
        }
    }

    Rectangle {
        anchors.fill: parent
        color: Theme.glass
    }
    Row {
        spacing: 6

        Button {
            text: qsTr("Back")
            width: 64
            onClicked: root.back()
        }
        Button {
            text: qsTr("Startup apps")
            width: 104
            strong: !root.services && !root.history
            onClicked: {
                root.pending = null;
                root.services = false;
                root.history = false;
                if (Ui.autostart.rows === undefined && !root.busy)
                    root.scan(null);
            }
        }
        Button {
            text: qsTr("Services")
            width: 80
            strong: root.services && !root.history
            onClicked: {
                root.pending = null;
                root.services = true;
                root.history = false;
                if (Ui.autostart.rows === undefined && !root.busy)
                    root.scan(null);
            }
        }
        Button {
            text: qsTr("Resource history")
            width: 124
            strong: root.history
            onClicked: {
                root.pending = null;
                root.history = true;
            }
        }
    }
    Row {
        anchors.right: parent.right
        spacing: 6
        visible: !root.history
        y: root.lower

        Search {
            id: search
            hint: qsTr("Search")
            width: 160
        }
        Button {
            text: qsTr("Refresh")
            width: 80
            enabled: !root.busy
            onClicked: root.scan(null)
        }
    }

    Label {
        id: status
        visible: !root.history
        width: parent.width
        height: 24
        y: 32 + root.lower
        color: Ui.autostart.error ? Theme.fileInk : Theme.second
        text: root.busy ? qsTr("Loading startup and services…") : Ui.autostart.error || (Ui.autostart.partial ? qsTr("Some entries are unavailable") : "")
    }

    Card {
        y: 60 + root.lower
        width: parent.width
        height: parent.height - y - (confirm.visible ? 44 : 0)
        clip: true
        visible: !root.history

        ListView {
            id: list

            anchors.fill: parent
            anchors.margins: 6
            model: root.rows
            clip: true
            activeFocusOnTab: true
            Accessible.name: root.services ? qsTr("Services") : qsTr("Startup apps")
            Accessible.role: Accessible.List
            boundsBehavior: Flickable.StopAtBounds

            delegate: Item {
                required property var modelData

                width: list.width
                height: 40
                Accessible.role: Accessible.ListItem
                Accessible.name: modelData.name
                Label {
                    x: 10
                    width: parent.width - 248
                    height: parent.height
                    text: modelData.name
                }
                Label {
                    x: parent.width - 232
                    width: 56
                    height: parent.height
                    size: 11
                    color: Theme.second
                    text: modelData.scope === "system" ? qsTr("System") : qsTr("User")
                }
                Button {
                    x: parent.width - 170
                    y: 6
                    width: 80
                    visible: modelData.running !== null
                    enabled: modelData.can_run && !root.busy
                    text: modelData.running ? qsTr("Stop") : qsTr("Start")
                    onClicked: root.pending = {entry: modelData, action: modelData.running ? "stop" : "start", label: text}
                }
                Button {
                    x: parent.width - 84
                    y: 6
                    width: 78
                    visible: modelData.enabled !== null
                    enabled: modelData.can_toggle && !root.busy
                    text: modelData.enabled ? qsTr("Disable") : qsTr("Enable")
                    onClicked: root.pending = {entry: modelData, action: modelData.enabled ? "disable" : "enable", label: text}
                }
            }
        }
        Label {
            anchors.centerIn: parent
            visible: !root.busy && root.rows.length === 0
            text: qsTr("Nothing found")
        }
    }

    ResourcesPage {
        active: root.active && root.history
        visible: root.history
        y: 36
        width: parent.width
        height: parent.height - y
    }

    Row {
        id: confirm
        anchors.bottom: parent.bottom
        visible: root.pending !== null
        spacing: 6

        Label {
            width: root.width - 174
            height: 28
            text: root.pending?.entry.name ?? ""
        }
        Button {
            strong: true
            width: 84
            text: root.pending?.label ?? ""
            onClicked: {
                const request = root.pending;
                root.pending = null;
                root.scan([request.entry.id, request.action]);
            }
        }
        Button {
            text: qsTr("Cancel")
            width: 72
            onClicked: root.pending = null
        }
    }
}
