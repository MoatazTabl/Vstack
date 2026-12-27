import QtQuick

// Thick black lines and flat colours. What can be pressed stands above its shadow, and goes down.
Look {
    component Block: Item {
        id: block

        property color color
        property real depth: 3
        property bool pressed: false
        property real corner: 8

        Rectangle {
            color: Theme.main
            height: parent.height
            radius: block.corner
            width: parent.width
            x: block.depth
            y: block.depth
        }
        Rectangle {
            border.color: Theme.main
            border.width: 2
            color: block.color
            height: parent.height
            radius: block.corner
            width: parent.width
            x: block.pressed ? block.depth : 0
            y: x
        }
    }

    panel: Component {
        Item {
            Rectangle {
                color: Theme.light ? "#000000" : "#ffffff"
                height: parent.height
                opacity: parent.parent?.shadow ?? 1
                radius: Theme.radius
                width: parent.width
                x: 7
                y: 7
            }
            Rectangle {
                anchors.fill: parent
                border.color: Theme.main
                border.width: 3
                color: Theme.glass
                radius: Theme.radius
            }
        }
    }
    caption: Component {
        Item {
            id: caption

            Block {
                color: Theme.file
                height: 32
                rotation: Theme.rtl ? 2 : -2
                width: name.implicitWidth + 28
                x: 22
                y: 13

                Label {
                    id: name

                    color: Theme.inkOn(Theme.file)
                    height: 32
                    size: 18
                    text: caption.parent?.title ?? ""
                    weight: 800
                    x: 14
                }
            }
            Pill {
                Accessible.name: qsTr("Close")
                back: Theme.quiet
                height: 30
                width: 30
                x: parent.width - 56
                y: 13

                onClicked: caption.parent.dismiss()

                Icon {
                    anchors.centerIn: parent
                    path: "M3 3l10 10M13 3 3 13"
                    size: 13
                    stroke: 3
                }
            }
        }
    }
    field: Component {
        Item {
            id: field

            Rectangle {
                border.color: Theme.main
                border.width: 2
                color: Theme.light ? "#ffffff" : "#2b2845"
                height: 30
                radius: 8
                width: field.parent?.typed ? field.width - 20 : 190
                x: 10
                y: 8
            }
        }
    }
    track: Component {
        Item {}
    }
    thumb: Component {
        Block {
            color: Theme.code
            corner: 7
            depth: 2
        }
    }
    row: Component {
        Item {
            id: row

            Rectangle {
                border.color: Theme.main
                border.width: 2
                color: Qt.tint(Theme.glass, Theme.fade(Theme.solid(row.parent?.copy), row.parent?.copy?.kind === "text" ? 0.04 : 0.5))
                height: parent.height - 1
                radius: 8
                visible: !(row.parent?.chosen ?? false)
                width: parent.width - 3
            }
        }
    }
    highlight: Component {
        Item {
            Block {
                color: parent.parent?.color ?? "transparent"
                height: parent.height - 2
                width: parent.width - 3
            }
        }
    }
    chip: Component {
        Rectangle {
            border.color: Theme.main
            border.width: 2
            color: parent?.color ?? "transparent"
            radius: 14
        }
    }
    back: Component {
        Block {
            readonly property var host: parent

            color: host?.strong ? host.color : host?.hovered ? Theme.link : Theme.light ? "#ffffff" : "#2b2845"
            corner: Math.min(8, height / 2)
            depth: height > 30 ? 3 : 2
            pressed: host?.pressed ?? false
        }
    }
    toggle: Component {
        Item {
            id: toggle

            readonly property bool on: parent?.on ?? false

            Block {
                anchors.fill: parent
                color: toggle.on ? Theme.image : Theme.glass
                corner: 13
                depth: 2
            }
            Rectangle {
                border.color: Theme.main
                border.width: 2
                color: Theme.light ? "#ffffff" : Theme.glass
                height: 18
                radius: 9
                width: 18
                x: toggle.on ? parent.width - width - 4 : 4
                y: 4

                Behavior on x {
                    NumberAnimation {
                        duration: Theme.time(220)
                        easing.type: Easing.OutBack
                    }
                }
            }
        }
    }
    card: Component {
        Rectangle {
            border.color: Theme.main
            border.width: 2
            color: Theme.light ? "#ffffff" : "#26233f"
            radius: 14
        }
    }
    hint: Component {
        Rectangle {
            color: parent?.hovered ? Theme.code : "transparent"
            radius: 8
        }
    }
}
