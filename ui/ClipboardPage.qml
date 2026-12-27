import QtQuick
import Vstack

// What Vstack saved, in the window of the app. A click puts a copy on the clipboard.
Item {
    id: root

    // Minutes, 0 until the user resumes, below 0 if copies are saved.
    readonly property bool isPaused: Ui.paused >= 0
    // What was clicked just now.
    property string taken

    Label {
        height: 28
        text: root.isPaused ? qsTr("Paused: copies are not saved") : Ui.settings.count ?? ""
        weight: 600
        x: 8
    }
    Row {
        anchors.right: parent.right
        spacing: 8

        Label {
            color: Theme.second
            height: 28
            size: 12
            text: qsTr("Open anywhere with")
            visible: keys.shortcut !== 0
        }
        KeyCaps {
            id: keys

            shortcut: Ui.shortcut.key ?? 0
            size: 11
            y: 1
        }
        Button {
            strong: root.isPaused
            text: root.isPaused ? qsTr("Resume") : qsTr("Pause")
            width: 76

            onClicked: Ui.call({
                do: root.isPaused ? "resume" : "pause"
            })
        }
    }
    Card {
        clip: true
        height: parent.height - y
        width: parent.width
        x: 0
        y: 40

        ListView {
            id: list

            anchors.fill: parent
            anchors.margins: 8
            boundsBehavior: Flickable.StopAtBounds
            clip: true
            model: Ui.rows
            spacing: 4

            delegate: Item {
                id: row

                required property var copy

                height: Theme.clipHeight
                width: ListView.view.width

                Clip {
                    chosen: false
                    copy: row.copy
                    plain: true
                    width: parent.width
                }
                Rectangle {
                    anchors.fill: parent
                    color: Theme.hover
                    radius: Theme.round(12)
                    visible: mouse.containsMouse
                }
                Label {
                    anchors.right: parent.right
                    anchors.rightMargin: 14
                    color: Theme.imageInk
                    height: parent.height
                    size: 12
                    text: qsTr("On the clipboard")
                    visible: root.taken === row.copy.id
                    weight: 600
                }
                MouseArea {
                    id: mouse

                    anchors.fill: parent
                    hoverEnabled: true

                    onClicked: {
                        root.taken = row.copy.id;
                        forget.restart();
                        Ui.call({
                            do: "choose",
                            id: row.copy.id,
                            how: "rich"
                        });
                        list.positionViewAtBeginning(); // it is the first one now
                    }
                }
            }
        }
        Label {
            anchors.centerIn: parent
            color: Theme.second
            text: qsTr("What you copy appears here")
            visible: list.count === 0
        }
    }
    Timer {
        id: forget

        interval: 2000

        onTriggered: root.taken = ""
    }
}
