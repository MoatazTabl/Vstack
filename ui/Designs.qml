pragma ComponentBehavior: Bound
import QtQuick

// The designs, each as a small popup in its own colours.
Grid {
    id: root

    property string current

    signal picked(string id)

    columns: 4
    padding: 12
    spacing: 8

    Repeater {
        model: Theme.designs

        Rectangle {
            id: tile

            required property var modelData
            readonly property bool isChosen: modelData.id === root.current
            readonly property var own: Theme.wantsLight ? modelData.light : modelData.dark
            readonly property color back: own?.glass ?? (Theme.wantsLight ? "#f3f5f8" : "#11151b")
            readonly property color ink: own?.main ?? (Theme.wantsLight ? "#15191f" : "#f3f5f7")
            readonly property var kinds: own ? [own.code, own.link, own.image] : Theme.wantsLight ? ["#f2cf3f", "#84bdea", "#8fd0a3"] : ["#f6dc6b", "#a9d0ee", "#b4dcc0"]
            readonly property color accent: modelData.chosen === "kind" ? kinds[0] : modelData.chosen === "quiet" ? Theme.fade(ink, 0.16) : own[modelData.accent]

            function pick(): void {
                if (!isChosen)
                    root.picked(modelData.id);
            }

            Accessible.checkable: true
            Accessible.checked: isChosen
            Accessible.name: qsTr(modelData.name)
            Accessible.onPressAction: pick()
            Accessible.role: Accessible.RadioButton
            activeFocusOnTab: true
            border.color: activeFocus ? Theme.focus : isChosen ? Theme.main : "transparent"
            border.width: 2
            color: mouse.containsMouse || isChosen ? Theme.hover : "transparent"
            height: 143
            radius: Theme.round(14)
            width: (548 - 24 - 3 * 8) / 4

            Keys.onReturnPressed: pick()
            Keys.onSpacePressed: pick()

            // What is behind a panel that is see-through.
            Rectangle {
                height: 96
                radius: 8
                width: tile.width - 20
                x: 10
                y: 10

                gradient: Gradient {
                    orientation: Gradient.Horizontal

                    GradientStop {
                        color: "#6b7fd7"
                        position: 0
                    }
                    GradientStop {
                        color: "#c77fb5"
                        position: 1
                    }
                }

                Rectangle {
                    color: "#000000"
                    height: 78
                    opacity: 0.8
                    visible: tile.modelData.shadow === "hard"
                    width: 82
                    x: 14
                    y: 14
                }
                Rectangle {
                    border.color: tile.modelData.edge > 1 || tile.modelData.line ? (tile.modelData.extra === "cut" ? tile.kinds[0] : tile.ink) : tile.modelData.extra === "gloss" ? "#b0ffffff" : Theme.fade(tile.ink, 0.2)
                    border.width: Math.max(1, Math.min(2, tile.modelData.edge))
                    color: Theme.fade(tile.back, tile.modelData.extra === "gloss" ? 0.55 : tile.modelData.solid ? 1 : 0.94)
                    height: 78
                    radius: tile.modelData.radius / 3
                    width: 82
                    x: 11
                    y: 9

                    Rectangle {
                        color: Theme.fade(tile.ink, 0.5)
                        height: 4
                        radius: 2 * tile.modelData.round
                        width: 34
                        x: 9
                        y: 9
                    }
                    Repeater {
                        model: 3

                        Rectangle {
                            id: line

                            required property int index

                            color: index === 0 ? tile.accent : tile.modelData.rows ? Theme.fade(tile.kinds[index], 0.24) : "transparent"
                            height: 15
                            radius: 5 * tile.modelData.round
                            width: 68
                            x: 7
                            y: 20 + 18 * index

                            Rectangle {
                                color: line.index === 0 && tile.modelData.chosen !== "quiet" ? Theme.fade(Theme.inkOn(tile.accent), 0.7) : tile.kinds[line.index]
                                height: 7
                                radius: 3 * tile.modelData.round
                                width: 7
                                x: 4
                                y: 4
                            }
                            Rectangle {
                                color: line.index === 0 && tile.modelData.chosen !== "quiet" ? Theme.inkOn(tile.accent) : tile.ink
                                height: 3
                                radius: 1.5 * tile.modelData.round
                                width: [40, 30, 36][line.index]
                                x: 16
                                y: 6
                            }
                        }
                    }
                }
            }
            Label {
                height: 18
                horizontalAlignment: Text.AlignHCenter
                size: 12
                text: qsTr(tile.modelData.name)
                weight: 600
                width: parent.width - 8
                x: 4
                y: 115
            }
            MouseArea {
                id: mouse

                anchors.fill: parent
                hoverEnabled: true

                onClicked: tile.pick()
            }
        }
    }
}
