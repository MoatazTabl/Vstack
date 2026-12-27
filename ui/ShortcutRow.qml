import QtQuick
import Vstack

// The shortcut that opens the popup, and a button to change it. ShortcutNote.qml tells what became of that.
About {
    id: root

    accent: Theme.link
    more: qsTr("Opens your copies beside the pointer")
    path: "M1.500 4h13v8.500h-13zM4.500 7h.010M8 7h.010M11.500 7h.010M5.500 10h5"
    title: qsTr("Shortcut")

    KeyCaps {
        anchors.right: change.left
        anchors.rightMargin: 12
        shortcut: Ui.shortcut.key ?? 0
        visible: !Ui.recording
        y: 13
    }
    Label {
        anchors.right: change.left
        anchors.rightMargin: 12
        color: Theme.linkInk
        height: 28
        size: 12
        text: qsTr("Press the new keys…")
        visible: Ui.recording
        weight: 500
        y: 12
    }
    Button {
        id: change

        text: Ui.recording ? qsTr("Cancel") : qsTr("Change")
        width: 74
        x: root.width - width - 14
        y: 12

        onClicked: Ui.recording ? Ui.stopRecording() : Ui.record(Window.window)
    }
}
