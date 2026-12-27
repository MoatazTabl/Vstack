pragma ComponentBehavior: Bound
import QtQuick

// The packs of colours, each drawn in its own.
Flickable {
    id: root

    property string current
    readonly property int columns: 4
    readonly property int gap: 8
    readonly property real part: (width - 2 * 12 - (columns - 1) * gap) / columns

    signal picked(string id)

    boundsBehavior: Flickable.StopAtBounds
    clip: true
    contentHeight: grid.height + 24

    Grid {
        id: grid

        columns: root.columns
        spacing: root.gap
        x: 12
        y: 12

        Repeater {
            model: Theme.packs

            Rectangle {
                id: tile

                required property var modelData
                readonly property var colors: modelData.shown
                readonly property bool isChosen: modelData.id === root.current

                function pick(): void {
                    if (!isChosen)
                        root.picked(modelData.id);
                }

                Accessible.checkable: true
                Accessible.checked: isChosen
                Accessible.name: modelData.name
                Accessible.onPressAction: pick()
                Accessible.role: Accessible.RadioButton
                activeFocusOnTab: true
                border.color: activeFocus ? Theme.focus : isChosen ? Theme.main : Theme.over(0.16)
                border.width: activeFocus || isChosen ? 2 : 1
                color: colors[0]
                height: 66
                radius: Theme.round(14)
                width: root.part

                Keys.onReturnPressed: pick()
                Keys.onSpacePressed: pick()
                // The one with the focus is always in view.
                onActiveFocusChanged: if (activeFocus)
                    root.contentY = Math.max(0, Math.min(root.contentHeight - root.height, Math.max(y + height + 24 - root.height, Math.min(root.contentY, y))))

                Label {
                    color: tile.colors[1]
                    height: 16
                    size: 12
                    text: tile.modelData.name
                    weight: 600
                    width: parent.width - 24
                    x: 12
                    y: 11
                }
                Row {
                    spacing: 5
                    x: 12
                    y: 38

                    Repeater {
                        model: tile.colors.slice(2)

                        Rectangle {
                            required property string modelData

                            color: modelData
                            height: 14
                            radius: Theme.round(7)
                            width: 14
                        }
                    }
                }
                Icon {
                    color: tile.colors[1]
                    path: "M3 8.500 6.500 12 13 4.500"
                    size: 14
                    stroke: 2
                    visible: tile.isChosen
                    x: parent.width - 26
                    y: 38
                }
                MouseArea {
                    anchors.fill: parent

                    onClicked: tile.pick()
                }
            }
        }
    }
}
