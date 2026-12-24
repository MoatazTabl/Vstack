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
            radius: 16
            visible: mouse.containsMouse
        }
        Row {
            anchors.centerIn: parent
            spacing: 4

            Label {
                color: "#ffffff"
                size: 11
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
        visible: footer.pause < 0 && footer.hasClips
        x: 8
        y: 6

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
            height: 18
            radius: 2.5
            width: 5
            x: 16
            y: 13
        }
        Label {
            height: 16
            size: 11
            text: footer.pause > 0 ? `Paused, ${footer.pause} min left` : "Paused, not saving copies"
            weight: 500
            x: 28
            y: 14
        }
        Pill {
            back: Theme.quiet
            height: 28
            size: 11
            text: "Keep paused"
            visible: footer.pause > 0
            weight: 600
            width: 86
            x: 160
            y: 8

            onClicked: footer.keepClicked()
        }
        Pill {
            back: "#ffffff"
            backHover: Theme.fade(Theme.dark, 0.1)
            height: 28
            ink: Theme.dark
            size: 11
            text: "Resume"
            weight: 600
            width: 68
            x: 250
            y: 8

            onClicked: footer.resumeClicked()
        }
    }
}
