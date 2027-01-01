import QtQuick
import Vstack

// A card in the corner of the screen: what someone wants to send, how that goes, and where it is then. It never takes
// the keys from the app in front.
Item {
    id: root

    readonly property var card: Ui.card
    readonly property string state: card.state ?? ""
    readonly property bool asks: state === "asks"
    readonly property bool isOver: state === "done" || state === "failed"
    readonly property string words: card.preview ?? ""
    readonly property var file: card.paths?.[0] ?? null
    // Where clicks are for us
    readonly property rect area: Qt.rect(panel.x, panel.y, panel.width, panel.height)

    function tell(what: string): void {
        Ui.call({
            do: what,
            id: card.id
        });
    }
    function answer(accept: bool): void {
        Ui.call({
            do: "shareanswer",
            id: card.id,
            accept: accept
        });
    }

    height: 300
    width: 420

    onAreaChanged: Ui.maskIncoming()

    // It stays while the mouse is on it.
    Timer {
        interval: root.state === "done" ? 9000 : 5000
        running: root.isOver && !inside.hovered

        onTriggered: root.tell("sharehide")
    }

    Item {
        id: panel

        height: 74 + (words.visible ? words.height + 8 : 0) + (root.asks || root.file && root.isOver ? 46 : root.state === "moves" ? 36 : 6)
        width: 344
        x: 60
        y: 16

        transform: Flip {
            item: panel
        }

        Behavior on height {
            NumberAnimation {
                duration: Theme.time(180)
                easing.bezierCurve: Theme.ease
            }
        }

        HoverHandler {
            id: inside
        }
        Shadow {
            anchors.fill: parent
            opacity: Theme.design.shadow ? 1 : 0
        }
        Rectangle {
            anchors.fill: parent
            border.color: Theme.over(0.13)
            border.width: 1
            color: Theme.fade(Theme.glass, 0.97)
            radius: Math.min(Theme.radius, 24)
        }
        Rectangle {
            id: face

            readonly property color tone: root.state === "done" ? Theme.image : root.state === "failed" ? Theme.file : Theme.link

            color: tone
            height: 42
            radius: Theme.round(21)
            visible: !(root.state === "done" && root.file?.picture)
            width: 42
            x: 16
            y: 16

            Icon {
                anchors.centerIn: parent
                color: Theme.inkOn(face.tone)
                path: root.state === "failed" ? "M4 4l8 8M12 4l-8 8" : "M8 2v8M5 7l3 3 3-3M2.500 11v3h11v-3"
                size: 19
                visible: root.state !== "done"
            }
            Tick {
                id: tick

                anchors.centerIn: parent
                scale: 1.2
                shown: root.state === "done" ? 1 : 0

                transform: Flip {
                    item: tick
                }
            }
        }
        Thumb {
            file: root.file
            visible: !face.visible
            x: 17
            y: 14
        }
        Label {
            height: 20
            text: root.card.title ?? ""
            weight: 600
            width: parent.width - 116
            x: 72
            y: 17
        }
        Label {
            color: Theme.second
            height: 18
            size: 12
            text: root.asks ? qsTr("From %1").arg(root.card.with) + (root.card.size ? " · " + root.card.size : "") : root.state === "moves" ? qsTr("From %1").arg(root.card.with) : root.card.text ?? ""
            width: parent.width - (root.state === "moves" ? 170 : 116)
            x: 72
            y: 38
        }
        Pill {
            Accessible.name: qsTr("Close")
            height: 28
            visible: root.isOver
            width: 28
            x: parent.width - 40
            y: 14

            onClicked: root.tell("sharehide")

            Icon {
                anchors.centerIn: parent
                path: "M3 3l10 10M13 3 3 13"
                size: 10
                stroke: 2
            }
        }
        Button {
            text: qsTr("Cancel")
            visible: root.state === "moves"
            width: 76
            x: parent.width - 92
            y: 23

            onClicked: root.tell("sharecancel")
        }
        Label {
            id: words

            color: Theme.main
            height: Math.min(implicitHeight, 84)
            maximumLineCount: 5
            size: 12
            text: root.words
            verticalAlignment: Text.AlignTop
            visible: root.asks && text !== ""
            width: parent.width - 32
            wrapMode: Text.Wrap
            x: 16
            y: 70
        }
        Rectangle {
            color: Theme.well
            height: 4
            radius: 2
            visible: root.state === "moves"
            width: parent.width - 32
            x: 16
            y: 72

            Rectangle {
                color: Theme.focus
                height: parent.height
                radius: 2
                width: parent.width * Math.min(1, root.card.part ?? 0)
            }
        }
        Progress {
            transfer: root.card
            visible: root.state === "moves"
            width: parent.width - 32
            x: 16
            y: 82
        }
        Row {
            // A text has no folder.
            readonly property bool saves: !root.words
            readonly property real half: (parent.width - 40 - (saves ? 48 : 0)) / 2

            id: answers

            spacing: 8
            visible: root.asks
            x: 16
            y: parent.height - 46

            Button {
                height: 32
                text: qsTr("Decline")
                width: answers.half

                onClicked: root.answer(false)
            }
            Button {
                Accessible.name: qsTr("Choose where to save files")
                height: 32
                visible: answers.saves
                width: 40

                onClicked: Ui.pickFolder(root.Window.window, root.card.id)

                Icon {
                    anchors.centerIn: parent
                    path: "M1.500 3.500h4.500l1.500 2h7v8h-13z"
                    size: 16
                }
            }
            Button {
                height: 32
                strong: true
                text: qsTr("Accept")
                width: answers.half

                onClicked: root.answer(true)
            }
        }
        Button {
            height: 32
            text: qsTr("Show in file manager")
            visible: root.isOver && root.file !== null
            width: parent.width - 32
            x: 16
            y: parent.height - 46

            onClicked: {
                root.tell("shareshow");
                root.tell("sharehide");
            }
        }
    }
}
