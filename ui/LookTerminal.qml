import QtQuick

// A program in a terminal: lines and letters, nothing else.
Look {
    component Frame: Item {
        id: frame

        property string title

        Rectangle {
            anchors.fill: parent
            border.color: Theme.line
            border.width: 1
            color: "transparent"
        }
        Rectangle {
            color: Theme.glass
            height: 3
            visible: frame.title
            width: name.implicitWidth + 12
            x: 12
            y: -1
        }
        Label {
            id: name

            color: Theme.main
            height: 14
            size: 11
            text: frame.title
            x: 18
            y: -7
        }
    }

    panel: Component {
        Item {
            id: panel

            Rectangle {
                anchors.fill: parent
                color: Theme.fade(Theme.glass, Theme.glassOpacity)
                radius: Theme.radius
            }
            Image {
                anchors.fill: parent
                fillMode: Image.Tile
                opacity: Theme.light ? 0.03 : 0.045
                source: "image://vstack/lines/" + (Theme.light ? "dark" : "light")
            }
            // A glow in the middle, as on a tube.
            Rectangle {
                anchors.fill: parent
                radius: Theme.radius

                gradient: Gradient {
                    GradientStop {
                        color: "transparent"
                        position: 0
                    }
                    GradientStop {
                        color: Theme.fade(Theme.main, 0.06)
                        position: 0.5
                    }
                    GradientStop {
                        color: "transparent"
                        position: 1
                    }
                }
            }
            Rectangle {
                anchors.fill: parent
                border.color: Theme.edge
                border.width: 1
                color: "transparent"
                radius: Theme.radius
            }
        }
    }
    caption: Component {
        Item {
            id: caption

            Label {
                height: 22
                size: 14
                text: `~/${(caption.parent?.title ?? "").toLowerCase()} $`
                x: 20
                y: 18
            }
            // It waits for something.
            Rectangle {
                color: Theme.main
                height: 15
                width: 8
                x: 28 + Theme.px(14) * 0.6 * ((caption.parent?.title ?? "").length + 4)
                y: 21

                SequentialAnimation on opacity {
                    loops: Animation.Infinite
                    running: !Theme.calm && caption.visible

                    PropertyAction {
                        value: 1
                    }
                    PauseAnimation {
                        duration: 550
                    }
                    PropertyAction {
                        value: 0
                    }
                    PauseAnimation {
                        duration: 550
                    }
                }
            }
            Pill {
                Accessible.name: qsTr("Close")
                height: 28
                text: "[x]"
                width: 40
                x: parent.width - 54
                y: 15

                onClicked: caption.parent.dismiss()
            }
        }
    }
    field: Component {
        Item {
            Label {
                color: Theme.main
                flips: false
                height: 40
                size: 15
                text: Theme.rtl ? "<" : ">"
                x: 18
                y: 3
            }
            Rectangle {
                color: Theme.fade(Theme.main, 0.3)
                height: 1
                width: parent.width
                y: 42
            }
        }
    }
    track: Component {
        Item {}
    }
    thumb: Component {
        Rectangle {
            color: Theme.main
        }
    }
    highlight: Component {
        Rectangle {
            color: parent?.color ?? "transparent"
        }
    }
    chip: Component {
        Item {}
    }
    back: Component {
        Rectangle {
            readonly property var host: parent

            border.color: host?.strong ? Theme.main : Theme.line
            border.width: 1
            color: host?.strong ? (host.hovered ? Qt.lighter(host.color, 1.15) : host.color) : host?.hovered ? Theme.fade(Theme.main, 0.2) : "transparent"
        }
    }
    toggle: Component {
        Label {
            readonly property bool on: parent?.on ?? false

            color: on ? Theme.main : Theme.hint
            horizontalAlignment: Theme.end
            size: 14
            text: on ? "[x]" : "[ ]"
        }
    }
    card: Component {
        Frame {}
    }
    hint: Component {
        Item {
            Label {
                anchors.fill: parent
                color: Theme.hint
                flips: false
                size: 13
                text: Theme.rtl ? "]" : "["
            }
            Label {
                anchors.fill: parent
                color: Theme.hint
                flips: false
                horizontalAlignment: Theme.end
                size: 13
                text: Theme.rtl ? "[" : "]"
            }
        }
    }
}
