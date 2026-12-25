import QtQuick
import Vstack

// How fast the network is used, by the whole computer and by each app.
Item {
    id: root

    property bool measures
    readonly property var now: Ui.traffic
    // The last minute, in bytes per second.
    property var past: []
    // Why there are no apps.
    readonly property string unknown: ({
            linux: "Linux doesn't tell which app it is. If the system was just updated, restart the computer",
            windows: "Windows only tells administrators which app it is"
        })[Qt.platform.os] ?? "This system doesn't tell which app it is"
    readonly property real most: past.reduce((most, one) => Math.max(most, one[0], one[1]), 1000)

    onMeasuresChanged: {
        past = [];
        Ui.traffic = {};
    }

    Connections {
        function onTrafficChanged(): void {
            if (Ui.traffic.down !== undefined)
                root.past = root.past.concat([[Ui.traffic.downBytes, Ui.traffic.upBytes]]).slice(-60);
        }

        target: Ui
    }

    component Speed: Item {
        property alias name: name.text
        property alias value: value.text
        property color accent

        height: 72
        width: 150

        Rectangle {
            color: parent.accent
            height: 8
            radius: 4
            width: 8
            x: 16
            y: 18
        }
        Label {
            id: name

            color: Theme.second
            height: 16
            size: 12
            x: 30
            y: 14
        }
        Label {
            id: value

            height: 26
            size: 20
            weight: 600
            x: 16
            y: 34
        }
    }
    Card {
        height: 84
        width: parent.width
        x: 0

        Speed {
            accent: Theme.link
            name: "Download"
            value: root.now.down ?? "…"
            y: 4
        }
        Speed {
            accent: Theme.file
            name: "Upload"
            value: root.now.up ?? "…"
            x: 150
            y: 4
        }
        Row {
            id: graph

            anchors.right: parent.right
            anchors.rightMargin: 16
            height: 56
            layoutDirection: Qt.RightToLeft
            spacing: 1
            y: 14

            Repeater {
                model: root.past.length

                Item {
                    required property int index
                    readonly property var one: root.past[root.past.length - 1 - index] ?? [0, 0]

                    height: graph.height
                    width: 5

                    Rectangle {
                        anchors.bottom: parent.bottom
                        color: Theme.link
                        height: Math.max(1, parent.height * parent.one[0] / root.most)
                        radius: 1
                        width: 2
                    }
                    Rectangle {
                        anchors.bottom: parent.bottom
                        color: Theme.file
                        height: Math.max(1, parent.height * parent.one[1] / root.most)
                        radius: 1
                        width: 2
                        x: 2
                    }
                }
            }
        }
    }

    component Numbers: Row {
        property string down
        property string up
        property string used

        anchors.right: parent.right
        anchors.rightMargin: 16
        height: 36

        Repeater {
            model: [parent.down, parent.up, parent.used]

            Label {
                required property string modelData

                color: Theme.second
                height: 36
                horizontalAlignment: Text.AlignRight
                size: 12
                text: modelData
                width: 100
            }
        }
    }
    Card {
        clip: true
        height: parent.height - y
        width: parent.width
        x: 0
        y: 96

        Label {
            color: Theme.hint
            height: 36
            size: 12
            text: "App"
            visible: !!root.now.apps
            x: 16
        }
        Numbers {
            down: "Download"
            up: "Upload"
            used: "Used since"
            visible: !!root.now.apps
        }
        ListView {
            boundsBehavior: Flickable.StopAtBounds
            clip: true
            height: parent.height - y - 8
            model: root.now.apps ?? []
            visible: !!root.now.apps
            width: parent.width
            y: 36

            delegate: AppRow {
                id: row

                required property var modelData

                app: modelData
                opacity: modelData.active ? 1 : 0.6
                width: ListView.view.width

                Numbers {
                    down: row.modelData.down
                    up: row.modelData.up
                    used: row.modelData.used
                }
            }
            footer: Item {
                height: 36
                width: ListView.view.width

                Label {
                    color: Theme.second
                    height: 36
                    text: "Other"
                    x: 46
                }
                Numbers {
                    down: root.now.other?.down ?? ""
                    up: root.now.other?.up ?? ""
                    used: ""
                }
            }
        }
        Label {
            anchors.centerIn: parent
            color: Theme.second
            text: root.now.down === undefined ? "Measuring…" : root.unknown
            visible: !root.now.apps
        }
    }
}
