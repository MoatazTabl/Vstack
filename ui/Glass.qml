import QtQuick
import Vstack

// A panel with its shadow and its edge. KDE blurs what is behind it.
Item {
    id: glass

    property alias shadow: shadow.opacity

    transform: Flip {
        item: glass
    }

    Shadow {
        id: shadow

        anchors.fill: parent
    }
    Rectangle {
        anchors.fill: parent
        border.color: Theme.over(0.13)
        border.width: 1
        color: Theme.fade(Theme.glass, Ui.blurs ? Theme.glassOpacity : 1)
        radius: Theme.radius
    }
    // Light from above.
    Rectangle {
        color: Theme.over(0.08)
        height: 1
        width: parent.width - 2 * Theme.radius
        x: Theme.radius
    }
}
