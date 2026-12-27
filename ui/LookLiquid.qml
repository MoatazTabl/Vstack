import QtQuick
import Vstack

// Clear glass that bends what is behind it, with controls of glass that float on it.
Look {
    panel: Component {
        Lens {
            // What this shows is made easy to read by the glass itself. A blur of the system only gets darker by its colour.
            readonly property real clear: Ui.system === "GNOME" ? (Theme.seeThrough ? 1 : 0) : hasBehind ? 1 : 0

            at: parent?.at ?? null
            bend: 26
            bezel: 26
            radius: Theme.radius
            shine: Theme.light ? 1 : 0.8
            tint: Theme.fade(Theme.glass, Theme.glassAim * 0.45 * clear + Theme.glassOpacity * (1 - clear))
        }
    }
    caption: Component {
        Item {
            id: caption

            Label {
                height: 24
                horizontalAlignment: Text.AlignHCenter
                size: 16
                text: caption.parent?.title ?? ""
                weight: 600
                width: parent.width
                y: 17
            }
            Pill {
                Accessible.name: qsTr("Close")
                back: Theme.quiet
                height: 32
                width: 32
                x: parent.width - 48
                y: 13

                onClicked: caption.parent.dismiss()

                Icon {
                    anchors.centerIn: parent
                    path: "M3 3l10 10M13 3 3 13"
                    size: 12
                    stroke: 2
                }
            }
        }
    }
    field: Component {
        Item {
            Lens {
                height: 34
                shine: 0.4
                tint: Theme.light ? "#59ffffff" : "#1affffff"
                width: parent.width - 16
                x: 8
                y: 6
            }
        }
    }
    // Only the text of a copy is on this. It can have many colours.
    well: Component {
        Rectangle {
            color: parent?.sunk ? (Theme.light ? "#9effffff" : "#73000000") : "transparent"
            radius: 20
        }
    }
    track: Component {
        Rectangle {
            border.color: Theme.light ? "#14000000" : "#12ffffff"
            border.width: 1
            color: Theme.light ? "#14000000" : "#2e000000"
            radius: height / 2
        }
    }
    thumb: Component {
        Lens {
            bezel: 9
            shine: Theme.light ? 1 : 0.75
            tint: Theme.light ? "#d9ffffff" : "#4dffffff"
        }
    }
    highlight: Component {
        Lens {
            bezel: 12
            radius: 16
            shine: Theme.light ? 1 : 0.7
            tint: Theme.light ? "#24304a70" : "#38ffffff"
        }
    }
    // Like the icon of an app.
    chip: Component {
        Rectangle {
            readonly property color own: parent?.color ?? "transparent"

            border.color: "#4dffffff"
            border.width: 1
            radius: 8

            gradient: Gradient {
                GradientStop {
                    color: Qt.lighter(own, 1.18)
                    position: 0
                }
                GradientStop {
                    color: Qt.darker(own, 1.14)
                    position: 1
                }
            }
        }
    }
    back: Component {
        Lens {
            readonly property var host: parent
            readonly property bool isStrong: host?.strong ?? false

            bezel: 10
            scale: host?.pressed ? 0.95 : 1
            shine: isStrong ? 0.55 : Theme.light ? 1 : 0.6
            tint: isStrong ? Theme.fade(host.color, host.hovered ? 1 : 0.92) : Theme.light ? (host?.hovered ? "#d9ffffff" : "#8cffffff") : (host?.hovered ? "#40ffffff" : "#24ffffff")

            Behavior on scale {
                NumberAnimation {
                    duration: Theme.time(140)
                    easing.type: Easing.OutBack
                }
            }
        }
    }
    toggle: Component {
        Item {
            id: toggle

            readonly property bool on: parent?.on ?? false

            Rectangle {
                anchors.fill: parent
                color: toggle.on ? "#30d158" : Theme.light ? "#29000000" : "#33ffffff"
                radius: height / 2

                Behavior on color {
                    ColorAnimation {
                        duration: Theme.time(200)
                    }
                }
            }
            Rectangle {
                color: "#ffffff"
                height: 22
                radius: 11
                width: 26
                x: toggle.on ? toggle.width - width - 2 : 2
                y: 2

                Behavior on x {
                    NumberAnimation {
                        duration: Theme.time(300)
                        easing.type: Easing.OutBack
                    }
                }
            }
        }
    }
    card: Component {
        Rectangle {
            border.color: Theme.light ? "#80ffffff" : "#1affffff"
            border.width: 1
            color: Theme.light ? "#4dffffff" : "#14ffffff"
            radius: 20
        }
    }
    hint: Component {
        Lens {
            bezel: 9
            shine: 0.4
            tint: Theme.light ? (parent?.hovered ? "#b3ffffff" : "#59ffffff") : (parent?.hovered ? "#33ffffff" : "#17ffffff")
        }
    }
}
