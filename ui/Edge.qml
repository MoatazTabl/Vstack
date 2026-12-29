import QtQuick
import Vstack

// At the right edge of a screen: what is dragged there and rests a moment opens the shelf.
Rectangle {
    id: edge

    property string screenName

    color: "#01000000" // Windows lets the mouse through what is fully clear
    width: 3

    DropArea {
        anchors.fill: parent

        onEntered: rest.restart()
        onExited: rest.stop()
    }
    Timer {
        id: rest

        interval: 250

        onTriggered: Ui.openShelfOn(edge.screenName)
    }
}
