import QtQuick

// A file or a text as a small sheet of paper.
Rectangle {
    id: thumb

    // Its `uri`, and whether that is a picture. Or nothing, for a text.
    property var file: null
    property bool secret: false

    border.color: Theme.over(0.2)
    border.width: 1
    clip: true
    color: Theme.glass
    height: 46
    radius: Theme.round(8)
    width: 40

    Picture {
        anchors.fill: parent
        anchors.margins: 1
        asynchronous: true
        fillMode: Image.PreserveAspectCrop
        source: thumb.file?.picture ? thumb.file.uri : ""
        sourceSize.height: 128
    }
    Icon {
        anchors.centerIn: parent
        color: Theme.second
        path: thumb.secret ? "M4 7h8v6.500H4zM5.500 7V5a2.500 2.500 0 0 1 5 0v2" : thumb.file ? "M4 1.500h5l3 3v10H4zM9 1.500v3h3" : "M3 4h10M3 8h10M3 12h6"
        size: 20
        stroke: 1.2
        visible: !thumb.file?.picture
    }
}
