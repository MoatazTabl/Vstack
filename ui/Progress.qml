import QtQuick

// How much of something was sent, how fast that goes, and how long the rest takes.
Item {
    id: root

    required property var transfer
    // Of the device, if there are several.
    property string name

    Accessible.name: [name, amount.text, speed.text, left.text].filter(text => text).join(", ")
    Accessible.role: Accessible.StaticText
    height: 20

    Label {
        id: amount

        height: parent.height
        size: 12
        text: (root.name ? root.name + "  " : "") + (root.transfer.text ?? "")
        width: parent.width - speed.width - left.width - 16
    }
    Label {
        id: speed

        color: Theme.second
        height: parent.height
        size: 12
        text: root.transfer.speed ?? ""
        width: implicitWidth
        x: left.x - width - (left.text ? 12 : 0)
    }
    Label {
        id: left

        color: Theme.second
        height: parent.height
        size: 12
        text: root.transfer.left ?? ""
        width: implicitWidth
        x: parent.width - width
    }
}
