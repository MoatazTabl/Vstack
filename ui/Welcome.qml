import QtQuick
import Vstack

// What the first start shows: how to open Vstack, its most important keys, and what happens to the copies.
Sheet {
    id: root

    panelHeight: 506 + (tray.visible ? 34 : 0)
    title: qsTr("Welcome to Vstack")

    Component.onDestruction: Ui.stopRecording()

    component Hint: Row {
        id: hint

        property string keyName
        property string label

        spacing: 8

        Rectangle {
            border.color: Theme.over(0.2)
            border.width: 1
            color: Theme.over(0.1)
            height: 24
            radius: Theme.round(7)
            width: 92

            Label {
                anchors.centerIn: parent
                size: 11
                text: hint.keyName
                weight: 600
            }
        }
        Label {
            color: Theme.second
            height: 24
            size: 12
            text: hint.label
            width: 150
        }
    }

    Label {
        color: Theme.second
        height: 20
        text: qsTr("Copy as usual. Everything is kept here, so you can paste it again later.")
        x: 30
        y: 46
    }
    Card {
        id: opening

        height: 72
        y: 80

        ShortcutRow {
            width: parent.width
            y: 10
        }
    }
    ShortcutNote {
        id: note

        idle: qsTr("Press it now to try it. Press it again to close the list.")
        y: opening.y + opening.height

        onForced: root.forceActiveFocus()
    }
    Card {
        id: hints

        height: 124
        y: note.y + note.height

        Grid {
            columnSpacing: 14
            columns: 2
            rowSpacing: 10
            x: 14
            y: 16

            Hint {
                keyName: "Enter"
                label: qsTr("Paste")
            }
            Hint {
                keyName: qsTr("Any letter")
                label: qsTr("Search")
            }
            Hint {
                keyName: "Shift+Enter"
                label: qsTr("Paste without formatting")
            }
            Hint {
                keyName: "Tab"
                label: qsTr("More actions")
            }
            Hint {
                keyName: `${Ui.control}+P`
                label: qsTr("Pin, so it always stays")
            }
            Hint {
                keyName: "Right"
                label: qsTr("Preview")
            }
        }
    }
    Card {
        id: privacy

        height: 72
        y: hints.y + hints.height + 12

        Secrets {
            width: parent.width
            y: 10
        }
    }
    Label {
        color: Theme.second
        height: 44
        size: 12
        text: qsTr("Your copies stay on this computer, but they are not encrypted. In the settings you can exclude apps whose copies should never be saved.")
        width: 520
        wrapMode: Text.Wrap
        x: 30
        y: privacy.y + privacy.height
    }
    Item {
        id: tray

        height: 34
        visible: Ui.welcome.tray === false
        width: 580
        y: privacy.y + privacy.height + 44

        Rectangle {
            color: Theme.file
            height: 16
            radius: Theme.round(2.5)
            width: 5
            x: 30
            y: 8
        }
        Label {
            height: 32
            size: 12
            text: qsTr("Your panels have no system tray, so there is no icon. The settings also open from the list, with the button beside the search.")
            width: 506
            wrapMode: Text.Wrap
            x: 44
        }
    }
    Button {
        height: 32
        text: qsTr("Settings")
        width: 90
        x: 358
        y: root.panelHeight - 46

        onClicked: Ui.call({
            do: "settings",
            token: ""
        })
    }
    Button {
        height: 32
        strong: true
        text: qsTr("Done")
        width: 90
        x: 460
        y: root.panelHeight - 46

        onClicked: root.dismiss()
    }
}
