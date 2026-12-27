import QtQuick

// An app with its icon.
Item {
    id: root

    property var app
    property int reserved: 160

    height: 36

    Picture {
        asynchronous: true
        height: 22
        source: root.app?.icon ? "image://app/" + encodeURIComponent(root.app.icon) : ""
        sourceSize: Qt.size(22, 22)
        width: 22
        x: 14
        y: 7
    }
    Label {
        height: 36
        text: root.app?.name ?? ""
        weight: 500
        width: root.width - root.reserved
        x: 46
    }
}
