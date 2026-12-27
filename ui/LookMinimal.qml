import QtQuick

// Only the words.
Look {
    panel: Component {
        Rectangle {
            border.color: Theme.over(0.08)
            border.width: 1
            color: Theme.fade(Theme.glass, Theme.glassOpacity)
            radius: Theme.radius
        }
    }
    caption: Component {
        Item {
            id: caption

            Label {
                height: 22
                size: 15
                text: caption.parent?.title ?? ""
                weight: 500
                x: 30
                y: 18
            }
            Pill {
                Accessible.name: qsTr("Close")
                height: 28
                width: 28
                x: parent.width - 56
                y: 15

                onClicked: caption.parent.dismiss()

                Icon {
                    anchors.centerIn: parent
                    color: Theme.hint
                    path: "M3 3l10 10M13 3 3 13"
                    size: 11
                    stroke: 1.4
                }
            }
        }
    }
    track: Component {
        Item {}
    }
    // A short line below the word.
    thumb: Component {
        Item {
            Rectangle {
                color: Theme.main
                height: 2
                radius: 1
                width: 14
                x: (parent.width - width) / 2
                y: parent.height - 3
            }
        }
    }
    highlight: Component {
        Item {
            Rectangle {
                color: Theme.main
                height: 18
                radius: 1
                width: 2
                x: 2
                y: (parent.height - height) / 2
            }
        }
    }
    chip: Component {
        Item {}
    }
    back: Component {
        Rectangle {
            readonly property var host: parent

            color: host?.strong ? Theme.main : Theme.over(host?.hovered ? 0.14 : 0.07)
            opacity: host?.strong && host.hovered ? 0.88 : 1
            radius: 6
        }
    }
    toggle: Component {
        Item {
            id: toggle

            readonly property bool on: parent?.on ?? false

            Rectangle {
                border.color: toggle.on ? Theme.main : Theme.hint
                border.width: 1.5
                color: "transparent"
                height: 14
                radius: 7
                width: 26
                x: parent.width - width
                y: 6
            }
            Rectangle {
                color: toggle.on ? Theme.main : Theme.hint
                height: 8
                radius: 4
                width: 8
                x: parent.width - (toggle.on ? 11 : 23)
                y: 9

                Behavior on x {
                    NumberAnimation {
                        duration: Theme.time(140)
                    }
                }
            }
        }
    }
    card: Component {
        Item {}
    }
    hint: Component {
        Item {}
    }
}
