import QtQuick
import Vstack

// The hints below the clips, or what matters more: the paste order, something to undo, an update, or the pause.
Item {
    id: footer

    required property bool hasClips
    // In minutes, 0 if it lasts until the user resumes, below 0 if copies are saved.
    required property int pause
    // How many clips are in the paste order.
    required property int ordered
    // How many clips can be brought back.
    required property int undoable
    // Whether a part of an older version is still running.
    required property bool outdated
    // The user wants to end that.
    property bool restarting: false
    readonly property string mode: ordered > 0 ? "order" : undoable > 0 ? "undo" : outdated ? "update" : pause >= 0 ? "pause" : hasClips ? "hints" : ""

    signal pasteClicked
    signal previewClicked
    signal actionsClicked
    signal keepClicked
    signal resumeClicked
    signal restartClicked
    signal undoClicked
    signal startClicked
    signal unorderClicked

    onOutdatedChanged: restarting = false

    height: Theme.footerHeight
    width: Theme.panelWidth

    component Hint: Item {
        id: hint

        property string keyName
        property string label

        signal clicked

        Accessible.name: label
        Accessible.role: Accessible.Button
        Accessible.onPressAction: hint.clicked()
        height: 32
        width: (Theme.panelWidth - 24) / 3

        Rectangle {
            anchors.fill: parent
            color: Theme.hover
            radius: Theme.round(16)
            visible: mouse.containsMouse && !own.isOwn
        }
        Part {
            id: own

            readonly property bool hovered: mouse.containsMouse

            anchors.fill: parent
            part: "hint"
        }
        Row {
            anchors.centerIn: parent
            spacing: 4

            Label {
                color: Theme.strong
                height: 16 // Arabic letters need more than Latin ones
                size: 11
                text: hint.keyName
                visible: text
                weight: 600
            }
            Icon {
                anchors.verticalCenter: parent.verticalCenter
                color: Theme.strong
                points: true
                path: "M1 8h13M9 3.5 14 8l-5 4.5"
                size: 10
                stroke: 2.4
                visible: !hint.keyName
            }
            Label {
                color: Theme.second
                height: 16
                size: 11
                text: hint.label
                weight: 500
            }
        }
        MouseArea {
            id: mouse

            anchors.fill: parent
            hoverEnabled: true

            onClicked: hint.clicked()
        }
    }

    Row {
        spacing: 4
        visible: footer.mode === "hints"
        x: 8
        y: 6

        Hint {
            keyName: "Enter"
            label: qsTr("Paste")

            onClicked: footer.pasteClicked()
        }
        Hint {
            label: qsTr("Preview")

            onClicked: footer.previewClicked()
        }
        Hint {
            keyName: "Tab"
            label: qsTr("Actions")

            onClicked: footer.actionsClicked()
        }
    }
    Item {
        anchors.fill: parent
        visible: footer.mode === "order"

        Pill {
            back: Theme.strong
            backHover: Theme.strongHover
            height: 32
            ink: Theme.strongInk
            text: qsTr("Paste %1 in order").arg(footer.ordered)
            weight: 600
            width: 236
            x: 8
            y: 6

            onClicked: footer.startClicked()
        }
        Pill {
            back: Theme.quiet
            height: 32
            text: qsTr("Clear")
            weight: 600
            width: 70
            x: 250
            y: 6

            onClicked: footer.unorderClicked()
        }
    }
    Item {
        anchors.fill: parent
        visible: footer.mode === "undo"

        Label {
            color: Theme.second
            height: 16
            size: 12
            text: qsTr("%n copies deleted", "", footer.undoable)
            x: 16
            y: 14
        }
        Label {
            color: Theme.hint
            height: 16
            horizontalAlignment: Theme.end
            size: 11
            text: `${Ui.control}+Z`
            width: 60
            x: 180
            y: 14
        }
        Pill {
            back: Theme.strong
            backHover: Theme.strongHover
            height: 28
            ink: Theme.strongInk
            size: 11
            text: qsTr("Undo")
            weight: 600
            width: 68
            x: 250
            y: 8

            onClicked: footer.undoClicked()
        }
    }
    Item {
        anchors.fill: parent
        visible: footer.mode === "update"

        Rectangle {
            color: Theme.file
            height: 18
            radius: Theme.round(2.5)
            width: 5
            x: 16
            y: 13
        }
        Label {
            height: 16
            size: 11
            text: footer.restarting ? qsTr("Restarting…") : qsTr("Vstack was updated")
            weight: 500
            x: 28
            y: 14
        }
        Pill {
            back: Theme.strong
            backHover: Theme.strongHover
            height: 28
            ink: Theme.strongInk
            size: 11
            text: qsTr("Restart")
            visible: !footer.restarting
            weight: 600
            width: 68
            x: 250
            y: 8

            onClicked: {
                footer.restarting = true;
                footer.restartClicked();
            }
        }
    }
    Item {
        anchors.fill: parent
        visible: footer.mode === "pause"

        Rectangle {
            color: Theme.file
            height: 18
            radius: Theme.round(2.5)
            width: 5
            x: 16
            y: 13
        }
        Label {
            height: 16
            size: 11
            text: footer.pause > 0 ? qsTr("Paused, %1 min left").arg(footer.pause) : qsTr("Paused, not saving copies")
            weight: 500
            x: 28
            y: 14
        }
        Pill {
            back: Theme.quiet
            height: 28
            size: 11
            text: qsTr("Keep paused")
            visible: footer.pause > 0
            weight: 600
            width: 86
            x: 160
            y: 8

            onClicked: footer.keepClicked()
        }
        Pill {
            back: Theme.strong
            backHover: Theme.strongHover
            height: 28
            ink: Theme.strongInk
            size: 11
            text: qsTr("Resume")
            weight: 600
            width: 68
            x: 250
            y: 8

            onClicked: footer.resumeClicked()
        }
    }
}
