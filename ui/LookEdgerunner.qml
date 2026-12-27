import QtQuick

// The display of a machine: cut plates, small print, and warning colours.
Look {
    component Small: Label {
        color: Theme.linkInk
        font.letterSpacing: 1.2
        height: 10
        size: 8
        weight: 600
    }
    // Black and yellow, as around something dangerous.
    component Stripes: Item {
        id: stripes

        property color color: Theme.codeInk

        clip: true
        height: 5

        Repeater {
            model: Math.ceil(stripes.width / 8) + 1

            Rectangle {
                required property int index

                color: stripes.color
                height: 14
                rotation: 40
                width: 4
                x: 8 * index
                y: -4
            }
        }
    }

    panel: Component {
        Item {
            id: panel

            Cut {
                anchors.fill: parent
                color: Theme.glass
                edge: Theme.edge
                first: 14
                last: 20
                stroke: 2
            }
            // A second line, a bit further in, only at two corners.
            Rectangle {
                color: Theme.linkInk
                height: 2
                width: 46
                x: parent.width - 52
                y: 5
            }
            Rectangle {
                color: Theme.linkInk
                height: 26
                width: 2
                x: parent.width - 7
                y: 5
            }
            Rectangle {
                color: Theme.fileInk
                height: 30
                width: 4
                y: 60
            }
            Stripes {
                width: 60
                x: 20
                y: parent.height - 7
            }
            Small {
                text: "VSTACK//LOCAL"
                x: 88
                y: parent.height - 11
            }
            // It switches on.
            Rectangle {
                id: sweep

                color: Theme.linkInk
                height: 2
                opacity: 0
                width: parent.width
            }
            ParallelAnimation {
                running: panel.visible && !Theme.calm

                NumberAnimation {
                    duration: 260
                    from: 0
                    property: "y"
                    target: sweep
                    to: panel.height - 22
                }
                NumberAnimation {
                    duration: 260
                    from: 0.8
                    property: "opacity"
                    target: sweep
                    to: 0
                }
            }
        }
    }
    caption: Component {
        Item {
            id: caption

            readonly property string title: caption.parent?.title ?? ""

            // Printed three times, not quite on the same place.
            Repeater {
                model: [[Theme.linkInk, -1.5], [Theme.fileInk, 1.5], [Theme.main, 0]]

                Label {
                    required property var modelData

                    color: modelData[0]
                    font.capitalization: Font.AllUppercase
                    font.letterSpacing: Theme.rtl ? 0 : 2
                    height: 24
                    size: 19
                    text: caption.title
                    weight: 700
                    x: 30 + modelData[1]
                    y: 17
                }
            }
            Pill {
                Accessible.name: qsTr("Close")
                back: Theme.quiet
                height: 28
                width: 38
                x: parent.width - 66
                y: 16

                onClicked: caption.parent.dismiss()

                Icon {
                    anchors.centerIn: parent
                    color: Theme.fileInk
                    path: "M3 3l10 10M13 3 3 13"
                    size: 12
                    stroke: 2.4
                }
            }
        }
    }
    field: Component {
        Item {
            id: field

            Cut {
                color: Theme.fade(Theme.linkInk, 0.1)
                edge: Theme.fade(Theme.linkInk, 0.55)
                height: 28
                last: 8
                width: field.parent?.typed ? field.width - 20 : 190
                x: 10
                y: 9
            }
        }
    }
    track: Component {
        Rectangle {
            color: "transparent"

            Rectangle {
                color: Theme.fade(Theme.linkInk, 0.5)
                height: 1
                width: parent.width
                y: parent.height - 1
            }
        }
    }
    thumb: Component {
        Cut {
            color: Theme.code
            last: 0
            lean: 7
        }
    }
    row: Component {
        Item {
            id: row

            Cut {
                anchors.fill: parent
                color: Theme.fade(Theme.main, 0.06)
                visible: !(row.parent?.chosen ?? false)
            }
            Rectangle {
                color: Theme.solidInk(row.parent?.copy)
                height: parent.height
                visible: !(row.parent?.chosen ?? false)
                width: 2
            }
        }
    }
    highlight: Component {
        Item {
            Cut {
                anchors.fill: parent
                color: parent.parent?.color ?? "transparent"
                last: 12
            }
            Rectangle {
                color: Theme.fileInk
                height: parent.height
                width: 4
            }
        }
    }
    chip: Component {
        Cut {
            color: parent?.color ?? "transparent"
            last: 8
        }
    }
    back: Component {
        Cut {
            readonly property var host: parent

            color: host?.strong ? (host.hovered ? Qt.lighter(host.color, 1.2) : host.color) : Theme.fade(Theme.linkInk, host?.hovered ? 0.28 : 0.1)
            edge: host?.strong ? "transparent" : Theme.fade(Theme.linkInk, 0.7)
            last: Math.min(10, height / 3)
        }
    }
    toggle: Component {
        Item {
            id: toggle

            readonly property bool on: parent?.on ?? false

            Cut {
                color: toggle.on ? Theme.fade(Theme.codeInk, 0.25) : "transparent"
                edge: toggle.on ? Theme.codeInk : Theme.hint
                height: 20
                last: 0
                lean: 8
                width: parent.width
                y: 3
            }
            Cut {
                color: toggle.on ? Theme.codeInk : Theme.hint
                height: 12
                last: 0
                lean: 5
                width: 18
                x: toggle.on ? toggle.width - width - 6 : 6
                y: 7

                Behavior on x {
                    NumberAnimation {
                        duration: Theme.time(110)
                    }
                }
            }
        }
    }
    card: Component {
        Cut {
            color: Theme.fade(Theme.linkInk, 0.05)
            edge: Theme.fade(Theme.linkInk, 0.45)
            last: 14
        }
    }
    hint: Component {
        Cut {
            color: Theme.fade(Theme.linkInk, parent?.hovered ? 0.25 : 0)
            last: 6
        }
    }
}
