import QtQuick
import QtQuick.Shapes

// A newspaper: printed rules between the columns, and a marker for what matters.
Look {
    component Rule: Rectangle {
        color: Theme.fade(Theme.main, 0.55)
        height: 1
    }

    panel: Component {
        Item {
            Rectangle {
                anchors.fill: parent
                color: Theme.glass
                radius: Theme.radius
            }
            Image {
                anchors.fill: parent
                fillMode: Image.Tile
                opacity: Theme.light ? 0.5 : 0.35
                source: "image://vstack/grain"
            }
            Rectangle {
                anchors.fill: parent
                anchors.margins: 5
                border.color: Theme.fade(Theme.main, 0.4)
                border.width: 1
                color: "transparent"
            }
        }
    }
    caption: Component {
        Item {
            id: caption

            Rule {
                height: 2
                width: parent.width - 32
                x: 16
                y: 14
            }
            Label {
                font.italic: !Theme.rtl
                height: 30
                horizontalAlignment: Text.AlignHCenter
                size: 21
                text: caption.parent?.title ?? ""
                weight: 700
                width: parent.width
                y: 18
            }
            Rule {
                width: parent.width - 32
                x: 16
                y: 51
            }
            Pill {
                Accessible.name: qsTr("Close")
                height: 28
                width: 28
                x: parent.width - 48
                y: 19

                onClicked: caption.parent.dismiss()

                Icon {
                    anchors.centerIn: parent
                    path: "M3 3l10 10M13 3 3 13"
                    size: 12
                    stroke: 1.4
                }
            }
        }
    }
    field: Component {
        Item {
            Rule {
                height: 2
                width: parent.width - 24
                x: 12
                y: 40
            }
            Rule {
                width: parent.width - 24
                x: 12
                y: 44
            }
        }
    }
    track: Component {
        Item {
            Rule {
                color: Theme.fade(Theme.main, 0.3)
                width: parent.width
                y: parent.height
            }
        }
    }
    thumb: Component {
        Item {
            Rectangle {
                color: Theme.main
                height: 3
                width: parent.width - 12
                x: 6
                y: parent.height - 2
            }
        }
    }
    row: Component {
        Item {
            Rule {
                color: Theme.fade(Theme.main, 0.22)
                width: parent.width - 12
                x: 6
                y: parent.height + 1.5
            }
        }
    }
    // Drawn by hand.
    highlight: Component {
        Shape {
            id: marker

            preferredRendererType: Shape.CurveRenderer

            ShapePath {
                fillColor: Theme.fade(Theme.code, Theme.light ? 0.42 : 0.34)
                strokeWidth: -1

                PathSvg {
                    path: `M4 7C${marker.width * 0.3} 1 ${marker.width * 0.7} 6 ${marker.width - 3} 2L${marker.width - 1} ${marker.height - 6}C${marker.width * 0.7} ${marker.height - 1} ${marker.width * 0.3} ${marker.height - 6} 2 ${marker.height - 2}Z`
                }
            }
        }
    }
    chip: Component {
        Item {}
    }
    back: Component {
        Rectangle {
            readonly property var host: parent

            border.color: Theme.main
            border.width: 1
            color: host?.strong ? (host.hovered ? Theme.fade(Theme.main, 0.86) : Theme.main) : Theme.fade(Theme.main, host?.hovered ? 0.1 : 0)
            radius: 2
        }
    }
    toggle: Component {
        Item {
            id: toggle

            readonly property bool on: parent?.on ?? false

            Rectangle {
                border.color: Theme.main
                border.width: 1
                color: "transparent"
                height: 18
                width: 18
                x: parent.width - width
                y: 4
            }
            // A cross in ink
            Icon {
                color: Theme.fileInk
                path: "M2 3.500C5 6 10 10 14 13.500M13.500 2C10 5.500 6 10 2.500 14.500"
                size: 20
                stroke: 2.2
                visible: toggle.on
                x: parent.width - 19
                y: 3
            }
        }
    }
    card: Component {
        Item {
            Rule {
                width: parent.width
            }
            Rule {
                width: parent.width
                y: parent.height - 1
            }
        }
    }
    hint: Component {
        Rectangle {
            color: Theme.fade(Theme.main, parent?.hovered ? 0.1 : 0)
        }
    }
}
