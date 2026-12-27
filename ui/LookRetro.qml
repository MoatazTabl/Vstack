import QtQuick

// A program from the nineties: grey faces, edges of two lines, a blue bar with the title, and white lists.
Look {
    id: look

    component Bar: Rectangle {
        id: bar

        property string title
        property bool hasButtons: true

        signal dismissed

        height: 20

        gradient: Gradient {
            orientation: Gradient.Horizontal

            GradientStop {
                color: Theme.light ? "#000080" : "#1b2b6b"
                position: 0
            }
            GradientStop {
                color: Theme.light ? "#1084d0" : "#4a76c9"
                position: 1
            }
        }

        // Three sheets, one on the other
        Repeater {
            model: ["#ffcc33", "#7fb2ff", "#ffffff"]

            Rectangle {
                required property int index
                required property string modelData

                border.color: "#000000"
                border.width: 1
                color: modelData
                height: 7
                width: 9
                x: 5 + 2 * index
                y: 4 + 2 * index
            }
        }
        Label {
            color: "#ffffff"
            height: parent.height
            size: 12
            text: bar.title
            weight: 700
            width: parent.width - 60
            x: 23
        }
        Item {
            height: 16
            width: 18
            x: parent.width - 20
            y: 2

            Rectangle {
                anchors.fill: parent
                color: Theme.glass
            }
            Bevel {
                sunken: cross.pressed
            }
            Repeater {
                model: 7

                Rectangle {
                    required property int index

                    color: Theme.main
                    height: 1
                    width: 2
                    x: 5 + index
                    y: 5 + index
                }
            }
            Repeater {
                model: 7

                Rectangle {
                    required property int index

                    color: Theme.main
                    height: 1
                    width: 2
                    x: 11 - index
                    y: 5 + index
                }
            }
            MouseArea {
                id: cross

                Accessible.name: qsTr("Close")
                Accessible.role: Accessible.Button
                anchors.fill: parent

                onClicked: bar.dismissed()
            }
        }
    }
    // Lines that look carved in.
    component Etched: Item {
        Rectangle {
            border.color: Theme.light ? "#ffffff" : Qt.lighter(Theme.glass, 1.5)
            border.width: 1
            color: "transparent"
            height: parent.height - 1
            width: parent.width - 1
            x: 1
            y: 1
        }
        Rectangle {
            border.color: Theme.light ? "#808080" : Qt.darker(Theme.glass, 1.6)
            border.width: 1
            color: "transparent"
            height: parent.height - 1
            width: parent.width - 1
        }
    }

    readonly property color paper: Theme.light ? "#ffffff" : "#1c1e27"

    panel: Component {
        Item {
            Rectangle {
                anchors.fill: parent
                border.color: "#000000"
                border.width: 1
                color: Theme.glass
            }
            Bevel {
                anchors.margins: 1
            }
        }
    }
    caption: Component {
        Item {
            id: caption

            Bar {
                title: caption.parent?.title ?? ""
                width: parent.width - 8
                x: 4
                y: 4

                onDismissed: caption.parent.dismiss()
            }
        }
    }
    field: Component {
        Item {
            id: field

            Rectangle {
                color: look.paper
                height: 24
                width: field.parent?.typed ? field.width - 16 : 190
                x: 8
                y: 27

                Bevel {
                    sunken: true
                }
            }
        }
    }
    well: Component {
        Rectangle {
            color: look.paper

            Bevel {
                sunken: true
            }
        }
    }
    track: Component {
        Item {
            Rectangle {
                color: Theme.light ? "#ffffff" : Qt.lighter(Theme.glass, 1.7)
                height: 1
                width: parent.width
                y: parent.height - 1
            }
        }
    }
    // A sheet that sticks out at the top.
    thumb: Component {
        Item {
            Rectangle {
                color: Theme.glass
                height: parent.height + 3
                width: parent.width + 4
                x: -2
                y: -2

                Bevel {}
                Rectangle {
                    color: Theme.glass
                    height: 3
                    width: parent.width - 4
                    x: 2
                    y: parent.height - 2
                }
            }
        }
    }
    highlight: Component {
        Rectangle {
            color: parent?.color ?? "transparent"

            // The dots around what has the focus.
            Image {
                fillMode: Image.Tile
                height: 1
                source: "image://vstack/dots"
                width: parent.width - 4
                x: 2
                y: 2
            }
            Image {
                fillMode: Image.Tile
                height: 1
                source: "image://vstack/dots"
                width: parent.width - 4
                x: 2
                y: parent.height - 3
            }
        }
    }
    chip: Component {
        Item {
            readonly property color own: parent?.color ?? "transparent"

            Rectangle {
                border.color: "#000000"
                border.width: 1
                color: parent.own
                height: 24
                width: 24
                x: 2
                y: 2

                Rectangle {
                    color: "#66ffffff"
                    height: 1
                    width: 21
                    x: 1
                    y: 1
                }
                Rectangle {
                    color: "#66ffffff"
                    height: 21
                    width: 1
                    x: 1
                    y: 1
                }
            }
        }
    }
    back: Component {
        Item {
            id: button

            readonly property bool isStrong: parent?.strong ?? false

            // The one that Enter presses has a black edge.
            Rectangle {
                anchors.fill: parent
                border.color: "#000000"
                border.width: button.isStrong ? 1 : 0
                color: Theme.glass
            }
            Bevel {
                anchors.margins: button.isStrong ? 1 : 0
                sunken: button.parent?.pressed ?? false
            }
        }
    }
    toggle: Component {
        Item {
            id: toggle

            Rectangle {
                color: look.paper
                height: 20
                width: 20
                x: parent.width - width
                y: 3

                Bevel {
                    sunken: true
                }
                Icon {
                    path: "M3.500 8 6.500 11.500 12.500 4.500"
                    size: 16
                    stroke: 2.6
                    visible: toggle.parent?.on ?? false
                    x: 2
                    y: 2
                }
            }
        }
    }
    card: Component {
        Etched {}
    }
    hint: Component {
        Item {
            Bevel {
                anchors.fill: parent
                anchors.topMargin: 5
                sunken: true
            }
        }
    }
}
