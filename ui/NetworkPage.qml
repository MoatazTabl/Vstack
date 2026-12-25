import QtQuick
import Vstack

// How fast the network is, a speed test, and how much each app uses now or used in the last days.
Item {
    id: root

    property bool measures
    readonly property var now: Ui.traffic
    readonly property var test: Ui.speedTest
    // The last minute, in bytes per second.
    property var past: []
    // Why there are no apps.
    readonly property string unknown: ({
            linux: "Linux doesn't tell which app it is. If the system was just updated, restart the computer",
            windows: "Windows only tells administrators which app it is"
        })[Qt.platform.os] ?? "This system doesn't tell which app it is"
    readonly property real most: past.reduce((most, one) => Math.max(most, one[0], one[1]), 1000)
    // How many days are shown, or 0 for the speed of now.
    property int days: 0
    readonly property bool isUsage: days > 0
    readonly property var shown: isUsage ? (Ui.usage.days === days ? Ui.usage : ({})) : now
    property bool clearing: false

    function show(days: int): void {
        root.days = days;
        clearing = false;
        list.place = 0;
        list.contentY = 0;
        if (days > 0)
            Ui.call({
                do: "usage",
                days: days
            });
    }

    onMeasuresChanged: {
        past = [];
        Ui.traffic = {};
        if (measures)
            show(days);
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

    component Result: Item {
        id: result

        property string name
        property string value

        height: 64
        width: 122

        Label {
            color: Theme.second
            height: 16
            size: 11
            text: result.name
            width: parent.width
            y: 13
        }
        Label {
            height: 20
            size: 15
            text: result.value || (root.test.running ? "…" : "–")
            weight: 600
            width: parent.width
            y: 31
        }
    }
    // The speed test
    Card {
        height: 64
        width: parent.width
        x: 0
        y: 94

        Row {
            id: results

            readonly property bool isEmpty: !root.test.running && !root.test.latency

            visible: !isEmpty && !root.test.trouble
            x: 16

            Result {
                name: "Latency"
                value: root.test.latency ?? ""
                width: 82
            }
            Result {
                name: "Jitter"
                value: root.test.jitter ?? ""
                width: 82
            }
            Result {
                name: "Download"
                value: root.test.down ?? ""
            }
            Result {
                name: "Upload"
                value: root.test.up ?? ""
            }
        }
        Label {
            color: Theme.second
            height: 64
            size: 12
            text: root.test.trouble ? "The test failed: " + root.test.trouble : "Takes about 20 seconds, and loads as much as it can. Cloudflare sees your IP address"
            visible: !results.visible
            width: parent.width - 140
            wrapMode: Text.Wrap
            x: 16
        }
        Label {
            anchors.right: button.right
            color: Theme.hint
            height: 14
            horizontalAlignment: Text.AlignRight
            size: 10
            text: root.test.at ? new Date(root.test.at * 1000).toLocaleString(Qt.locale(), "d MMM, hh:mm") : ""
            visible: results.visible && !root.test.running
            y: 45
        }
        Button {
            id: button

            anchors.right: parent.right
            anchors.rightMargin: 14
            text: root.test.running ? "Stop" : "Test speed"
            width: 100
            y: root.test.at && !root.test.running ? 12 : 18

            onClicked: Ui.call({
                do: "test",
                start: !root.test.running
            })
        }
    }

    // Now, or the last days
    Row {
        spacing: 6
        y: 168

        Repeater {
            model: [[0, "Now"], [1, "Today"], [7, "7 days"], [30, "30 days"]]

            Button {
                required property var modelData

                Accessible.checked: strong
                Accessible.role: Accessible.PageTab
                strong: root.days === modelData[0]
                text: modelData[1]
                width: 74

                onClicked: root.show(modelData[0])
            }
        }
    }
    // Asks once more, because nothing brings it back.
    Button {
        anchors.right: parent.right
        text: root.clearing ? "Really delete" : "Delete saved use"
        visible: root.isUsage
        width: 130
        y: 168

        onClicked: {
            if (!root.clearing)
                return root.clearing = true;
            Ui.call({
                do: "forget"
            });
            root.show(root.days);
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
        y: 206

        Label {
            color: Theme.hint
            height: 36
            size: 12
            text: "App"
            visible: list.visible
            x: 16
        }
        Numbers {
            down: "Download"
            up: "Upload"
            used: root.isUsage ? "Together" : "Used since"
            visible: list.visible
        }
        ListView {
            id: list

            // Every second there are new rows, and they shouldn't take the user back to the first one.
            property real place: 0

            boundsBehavior: Flickable.StopAtBounds
            clip: true
            height: parent.height - y - 8
            model: root.shown.apps ?? []
            visible: !!root.shown.apps
            width: parent.width
            y: 36

            onModelChanged: contentY = Math.max(0, Math.min(place, contentHeight - height))
            onMovementEnded: place = contentY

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
            footer: Column {
                width: ListView.view.width

                Repeater {
                    model: root.isUsage ? [["Other", root.shown.other], ["Whole computer", root.shown.all]] : [["Other", root.shown.other]]

                    Item {
                        id: sum

                        required property var modelData

                        height: 36
                        width: parent.width

                        Label {
                            color: Theme.second
                            height: 36
                            text: sum.modelData[0]
                            weight: sum.modelData[0] === "Other" ? 400 : 600
                            x: 46
                        }
                        Numbers {
                            down: sum.modelData[1]?.down ?? ""
                            up: sum.modelData[1]?.up ?? ""
                            used: sum.modelData[1]?.used ?? ""
                        }
                    }
                }
            }
        }
        Label {
            anchors.centerIn: parent
            anchors.verticalCenterOffset: ask.visible ? -20 : 0
            color: Theme.second
            text: root.isUsage || root.now.down === undefined ? "Measuring…" : root.unknown
            visible: !list.visible
        }
        // Then Windows asks, and Vstack starts a small helper. See crates/traffic.
        Button {
            id: ask

            anchors.horizontalCenter: parent.horizontalCenter
            strong: true
            text: "Show apps"
            visible: !list.visible && Qt.platform.os === "windows" && root.now.down !== undefined
            width: 110
            y: parent.height / 2 + 6

            onClicked: Ui.call({
                do: "networkapps"
            })
        }
    }
}
