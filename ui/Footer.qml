import QtQuick

// The hints below the clips, or how long the pause still lasts.
Item {
    id: footer

    required property bool hasClips
    // In minutes, 0 if it lasts until the user resumes, below 0 if copies are saved.
    required property int pause

    signal pasteClicked
    signal previewClicked
    signal actionsClicked
    signal keepClicked
    signal resumeClicked

    height: 54
    width: Theme.panelWidth

    component Hint: Item {
        id: hint

        property string keyName
        property string label

        signal clicked

        Accessible.name: label
        Accessible.role: Accessible.Button
        Accessible.onPressAction: hint.clicked()
        height: 36
        width: (Theme.panelWidth - 28) / 3

        Rectangle {
            anchors.fill: parent
            color: Theme.hover
            radius: 18
            visible: mouse.containsMouse
        }
        Row {
            anchors.centerIn: parent
            spacing: 4

            Label {
                color: "#ffffff"
                size: 12
                text: hint.keyName
                visible: text
                weight: 600
            }
            Icon {
                anchors.verticalCenter: parent.verticalCenter
                color: "#ffffff"
                path: "M1 8h13M9 3.5 14 8l-5 4.5"
                size: 10
                stroke: 2.4
                visible: !hint.keyName
            }
            Label {
                color: Theme.second
                size: 12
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
        visible: footer.pause < 0 && footer.hasClips
        x: 10
        y: 10

        Hint {
            keyName: "Enter"
            label: "Paste"

            onClicked: footer.pasteClicked()
        }
        Hint {
            label: "Preview"

            onClicked: footer.previewClicked()
        }
        Hint {
            keyName: "Tab"
            label: "Actions"

            onClicked: footer.actionsClicked()
        }
    }
    Item {
        anchors.fill: parent
        visible: footer.pause >= 0

        Rectangle {
            color: Theme.pink
            height: 20
            radius: 3
            width: 6
            x: 18
            y: 17
        }
        Label {
            height: 16
            size: 12
            text: footer.pause > 0 ? `Paused, ${footer.pause} min left` : "Paused, not saving copies"
            weight: 500
            x: 32
            y: 19
        }
        Pill {
            back: Theme.quiet
            height: 32
            text: "Keep paused"
            visible: footer.pause > 0
            weight: 600
            width: 96
            x: 190
            y: 11

            onClicked: footer.keepClicked()
        }
        Pill {
            back: "#ffffff"
            backHover: Theme.fade(Theme.dark, 0.1)
            height: 32
            ink: Theme.dark
            text: "Resume"
            weight: 600
            width: 76
            x: 292
            y: 11

            onClicked: footer.resumeClicked()
        }
    }
}
