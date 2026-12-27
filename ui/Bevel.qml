import QtQuick

// The edges of something that stands out, or that is pressed in, as in old windows: two lines on each side.
Item {
    id: bevel

    property bool sunken: false
    readonly property color white: Theme.light ? "#ffffff" : Qt.lighter(Theme.glass, 1.9)
    readonly property color pale: Theme.light ? "#dfdfdf" : Qt.lighter(Theme.glass, 1.3)
    readonly property color gray: Theme.light ? "#808080" : Qt.darker(Theme.glass, 1.6)
    readonly property color black: "#000000"

    component Corner: Item {
        id: corner

        property color first
        property color last

        Rectangle {
            color: corner.last
            height: parent.height
            width: 1
            x: parent.width - 1
        }
        Rectangle {
            color: corner.last
            height: 1
            width: parent.width
            y: parent.height - 1
        }
        Rectangle {
            color: corner.first
            height: 1
            width: parent.width - 1
        }
        Rectangle {
            color: corner.first
            height: parent.height - 1
            width: 1
        }
    }

    anchors.fill: parent

    Corner {
        anchors.fill: parent
        first: bevel.sunken ? bevel.gray : bevel.white
        last: bevel.sunken ? bevel.white : bevel.black
    }
    Corner {
        anchors.fill: parent
        anchors.margins: 1
        first: bevel.sunken ? bevel.black : bevel.pale
        last: bevel.sunken ? bevel.pale : bevel.gray
    }
}
