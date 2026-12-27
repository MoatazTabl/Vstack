import QtQuick

// The edges of something that stands out, or that is pressed in, as in old windows.
Item {
    id: bevel

    property bool sunken: false
    readonly property color high: Theme.light ? "#ffffff" : Qt.lighter(Theme.glass, 1.7)
    readonly property color low: Theme.light ? "#6f6f6f" : Qt.darker(Theme.glass, 1.9)

    anchors.fill: parent

    Rectangle {
        color: bevel.sunken ? bevel.low : bevel.high
        height: 2
        width: parent.width
    }
    Rectangle {
        color: bevel.sunken ? bevel.low : bevel.high
        height: parent.height
        width: 2
    }
    Rectangle {
        color: bevel.sunken ? bevel.high : bevel.low
        height: 2
        width: parent.width
        y: parent.height - 2
    }
    Rectangle {
        color: bevel.sunken ? bevel.high : bevel.low
        height: parent.height
        width: 2
        x: parent.width - 2
    }
}
