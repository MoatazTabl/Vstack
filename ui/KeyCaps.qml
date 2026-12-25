import QtQuick
import Vstack

// The keys of a shortcut, the way they look on the keyboard.
Row {
    id: caps

    // The way Qt writes it.
    property int shortcut
    property int size: 12

    spacing: 5

    Repeater {
        model: caps.shortcut ? Ui.keyNames(caps.shortcut) : []

        Rectangle {
            required property string modelData

            border.color: Theme.white(0.2)
            border.width: 1
            color: Theme.white(0.1)
            height: caps.size + 14
            radius: 7
            width: Math.max(height, name.implicitWidth + caps.size + 4)

            Label {
                id: name

                anchors.centerIn: parent
                size: caps.size
                text: parent.modelData
                weight: 600
            }
        }
    }
}
