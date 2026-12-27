import QtQuick
import Vstack

// A panel with its shadow and its edge. The system blurs what is behind it.
Item {
    id: glass

    property real shadow: 1
    // How much higher it is than its content, for a bar with the title.
    property int hat: 0
    // Where it is on the screen, if that is known.
    property var at: null

    transform: Flip {
        item: glass
    }

    Shadow {
        anchors.fill: parent
        opacity: Theme.design.shadow ? glass.shadow : 0
    }
    // On Windows the popup uses the same blurred picture as Liquid glass.
    Loader {
        anchors.fill: parent
        active: Ui.system === "Windows" && glass.at !== null && Ui.behind && Theme.seeThrough && !Theme.bend
        sourceComponent: GlassPane {
            hasBehind: true
            place: glass.at
            radius: Theme.radius
            light: Theme.light
            tint: "transparent"
        }
    }
    Rectangle {
        anchors.fill: parent
        border.color: Theme.over(0.13)
        border.width: 1
        color: Theme.fade(Theme.glass, Theme.glassOpacity)
        radius: Theme.radius
        visible: !own.isOwn
    }
    // Light from above.
    Rectangle {
        color: Theme.over(0.08)
        height: 1
        visible: !own.isOwn
        width: parent.width - 2 * Theme.radius
        x: Theme.radius
    }
    Part {
        id: own

        readonly property var at: glass.at
        readonly property real shadow: glass.shadow

        anchors.fill: parent
        anchors.topMargin: -glass.hat
        part: "panel"
    }
}
