import QtQuick
import Vstack

// A panel with its shadow and its edge. KDE blurs what is behind it.
Item {
    id: glass

    property alias shadow: shadow.opacity

    BorderImage {
        id: shadow

        anchors.bottomMargin: -92
        anchors.fill: parent
        anchors.leftMargin: -60
        anchors.rightMargin: -60
        anchors.topMargin: -34
        border.bottom: 172
        border.left: 200
        border.right: 200
        border.top: 114
        source: "image://vstack/shadow"
        visible: opacity > 0
    }
    Rectangle {
        anchors.fill: parent
        border.color: Theme.white(0.13)
        border.width: 1
        color: Theme.fade(Theme.glass, Ui.blurs ? 0.84 : 1)
        radius: Theme.radius
    }
    // Light from above.
    Rectangle {
        color: Theme.white(0.08)
        height: 1
        width: parent.width - 2 * Theme.radius
        x: Theme.radius
    }
}
