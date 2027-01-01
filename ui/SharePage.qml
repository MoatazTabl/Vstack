import QtQuick
import Vstack

// Who is near, who can see us, and what was sent and received last. See crates/app/src/share.rs.
Item {
    id: root

    property bool active
    readonly property var share: Ui.share
    readonly property var old: (share.transfers ?? []).filter(transfer => transfer.incoming || !transfer.now)
    readonly property bool isOpen: share.mode === "minutes" || share.mode === "always"

    function see(visible: bool): void {
        Ui.call({
            do: "share",
            place: "page",
            visible: visible
        });
    }

    onActiveChanged: see(active)
    Component.onCompleted: if (active)
        see(true)
    Component.onDestruction: if (active)
        see(false)

    Connections {
        function onFilesPicked(device: string, paths: var): void {
            Ui.call({
                do: "sharesend",
                to: device,
                paths: paths
            });
        }

        target: Ui
    }

    // The devices
    Rectangle {
        id: stage

        color: ownStage.isOwn ? "transparent" : Theme.over(0.06)
        height: parent.height - 120 - (recent.visible ? recent.height + 8 : 0)
        radius: Theme.round(18)
        width: parent.width

        Part {
            id: ownStage

            anchors.fill: parent
            part: "card"
        }
        Nearby {
            anchors.fill: parent
            anchors.bottomMargin: 34
            anchors.margins: 12
            tip: qsTr("Choose files")
            visible: root.active

            onPicked: device => {
                if (!Ui.pickFiles(root.Window.window, device))
                    Ui.call({
                        do: "sharepick",
                        to: device
                    });
            }
        }
        Label {
            color: Theme.second
            height: 20
            horizontalAlignment: Text.AlignHCenter
            size: 12
            text: !root.isOpen ? qsTr("Drop files on a device, or click it to choose some") : root.share.usual === false ? qsTr("Close the LocalSend app on this computer, or others may not find Vstack") : qsTr("If others can't find you, allow port 53317 in your firewall")
            visible: root.isOpen || (root.share.devices ?? []).length > 0
            width: parent.width - 40
            x: 20
            y: parent.height - 30
        }
    }

    // What went and came last
    Column {
        id: recent

        spacing: 0
        visible: root.old.length > 0
        width: parent.width
        y: stage.height + 8

        Repeater {
            model: root.old.slice(0, 2)

            Item {
                id: row

                required property var modelData
                readonly property bool failed: modelData.state === "failed"

                height: 32
                width: recent.width

                Icon {
                    color: row.failed ? Theme.fileInk : Theme.second
                    path: row.failed ? "M4 4l8 8M12 4l-8 8" : row.modelData.incoming ? "M8 2.500v10M4 8.500l4 4 4-4" : "M8 13.500v-10M4 7.500l4-4 4 4"
                    size: 13
                    stroke: 1.7
                    x: 14
                    y: 9
                }
                Label {
                    id: what

                    height: parent.height
                    size: 12
                    text: (row.modelData.incoming ? qsTr("%1 from %2") : qsTr("%1 to %2")).arg(row.modelData.title).arg(row.modelData.with)
                    weight: 600
                    width: Math.min(implicitWidth, 300)
                    x: 38
                }
                Label {
                    color: Theme.second
                    height: parent.height
                    size: 12
                    text: [row.modelData.text, row.modelData.state === "moves" ? row.modelData.speed : row.modelData.state === "done" ? row.modelData.size : "", row.modelData.left].filter(text => text).join(" · ")
                    width: parent.width - x - 90
                    x: what.x + what.width + 10
                }
                Button {
                    height: 24
                    size: 11
                    text: qsTr("Show")
                    visible: row.modelData.incoming && row.modelData.paths.length > 0
                    width: 62
                    x: parent.width - 74
                    y: 4

                    onClicked: Ui.call({
                        do: "shareshow",
                        id: row.modelData.id
                    })
                }
            }
        }
    }

    // Who can send to us, and as whom they see us
    Rectangle {
        color: ownMe.isOwn ? "transparent" : Theme.over(0.06)
        height: 112
        radius: Theme.round(18)
        width: parent.width
        y: parent.height - height

        Part {
            id: ownMe

            anchors.fill: parent
            part: "card"
        }
        Rectangle {
            color: root.isOpen ? Theme.image : Theme.quiet
            height: 42
            radius: Theme.round(21)
            width: 42
            x: 16
            y: 17

            Behavior on color {
                ColorAnimation {
                    duration: Theme.time(200)
                }
            }

            Icon {
                anchors.centerIn: parent
                color: root.isOpen ? Theme.inkOn(Theme.image) : Theme.main
                path: "M8 2v8M5 7l3 3 3-3M2.500 11v3h11v-3"
                size: 19
            }
        }
        Input {
            id: called

            Accessible.name: qsTr("Your name for others")
            activeFocusOnTab: true
            clip: true
            color: Theme.main
            font.family: Theme.sans
            font.pixelSize: Theme.px(13)
            font.weight: Theme.weight(600)
            height: 22
            maximumLength: 40
            text: root.share.wishedName || (root.share.name ?? "")
            width: Math.min(270, Math.max(40, contentWidth + 4))
            x: 72
            y: 17

            transform: Flip {
                item: called
            }

            Keys.onReturnPressed: root.Window.window.contentItem.forceActiveFocus()
            onEditingFinished: {
                const wanted = text.trim() === root.share.name && !root.share.wishedName ? "" : text;
                if (wanted.trim() !== (root.share.wishedName ?? ""))
                    Ui.call({
                        do: "sharename",
                        name: wanted
                    });
            }
        }
        Rectangle {
            color: called.activeFocus ? Theme.focus : Theme.over(0.25)
            height: 1
            width: called.width
            x: called.x
            y: 39
        }
        Icon {
            color: Theme.second
            path: "M10.500 3l2.500 2.500L6 12.500l-3 .500.500-3z"
            size: 12
            x: called.x + called.width + 6
            y: 22
        }
        Label {
            color: Theme.second
            height: 18
            size: 12
            text: root.share.mode === "always" ? qsTr("Others can send to you. You accept first") : root.share.mode === "minutes" && root.share.until ? qsTr("Others can send to you until %1").arg(new Date(root.share.until * 1000).toLocaleTimeString(Theme.locale, Locale.ShortFormat)) : qsTr("Nobody can send to you")
            width: parent.width - 72 - choice.width - 24
            x: 72
            y: 42
        }
        Rectangle {
            color: Theme.over(0.1)
            height: 1
            width: parent.width - 32
            x: 16
            y: 74
        }
        Icon {
            color: Theme.second
            path: "M1.500 3.500h4.500l1.500 2h7v8h-13z"
            size: 15
            x: 30
            y: 86
        }
        Label {
            color: root.share.noFolder ? Theme.fileInk : Theme.main
            elide: Text.ElideMiddle
            height: 20
            size: 12
            text: (root.share.noFolder ? qsTr("%1 is missing, so files go to Downloads") : qsTr("Files go to %1")).arg("\u2066" + (root.share.folder ?? "") + "\u2069") // a path, also in Arabic
            width: own.x - x - 12
            x: 72
            y: 83
        }
        Row {
            id: own

            spacing: 6
            x: parent.width - width - 14
            y: 81

            Button {
                height: 24
                size: 11
                text: qsTr("Use Downloads")
                visible: root.share.ownFolder ?? false
                width: 112

                onClicked: Ui.call({
                    do: "sharefolder",
                    id: 0,
                    path: ""
                })
            }
            Button {
                Accessible.description: qsTr("Choose where to save files")
                height: 24
                size: 11
                text: qsTr("Change")
                width: 76

                onClicked: Ui.pickFolder(root.Window.window, 0)
            }
        }
        Rectangle {
            id: choice

            readonly property var modes: [["off", qsTr("Off")], ["minutes", qsTr("10 minutes")], ["always", qsTr("Always")]]
            readonly property int current: modes.findIndex(([mode]) => mode === root.share.mode)

            color: Theme.well
            height: 34
            radius: Theme.round(17)
            width: 276
            x: parent.width - width - 14
            y: 21

            Rectangle {
                color: Theme.strong
                height: 28
                radius: Theme.round(14)
                visible: choice.current >= 0
                width: 90
                x: 3 + Math.max(0, choice.current) * 90
                y: 3

                Behavior on x {
                    NumberAnimation {
                        duration: Theme.time(240)
                        easing.bezierCurve: Theme.highlightCurve
                    }
                }
            }
            Repeater {
                model: choice.modes

                Pill {
                    required property int index
                    required property var modelData

                    Accessible.checkable: true
                    Accessible.checked: index === choice.current
                    Accessible.role: Accessible.RadioButton
                    activeFocusOnTab: true
                    backHover: index === choice.current ? "transparent" : Theme.hover
                    border.color: Theme.focus
                    border.width: activeFocus ? 2 : 0
                    height: 28
                    ink: index === choice.current ? Theme.strongInk : Theme.main
                    text: modelData[1]
                    weight: 600
                    width: 90
                    x: 3 + index * 90
                    y: 3

                    Keys.onReturnPressed: clicked()
                    Keys.onSpacePressed: clicked()
                    onClicked: Ui.call({
                        do: "sharemode",
                        mode: modelData[0]
                    })
                }
            }
        }
    }
}
