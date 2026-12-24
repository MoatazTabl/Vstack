import QtQuick

// What can be done with a clip, besides pasting it.
Item {
    id: actions

    required property var copy
    property int current: 0
    readonly property color accent: Theme.solid(copy)
    readonly property var names: ["special", "plain", "pin", "delete"]
    readonly property var labels: [({
                text: "Paste in capitals",
                code: "Paste on one line",
                link: "Paste without https",
                color: "Paste as RGB"
            })[copy?.kind] ?? "", "Paste as plain text", copy?.pinned ? "Unpin" : "Pin", "Delete"]

    signal back
    signal picked(string name)

    // The list is still below it.
    MouseArea {
        anchors.fill: parent
        hoverEnabled: true
    }
    Rectangle {
        color: Theme.hover
        height: 44
        radius: 22
        visible: backMouse.containsMouse
        width: 44
        x: 8
        y: 5
    }
    Icon {
        path: "M10 3 5 8l5 5"
        stroke: 1.7
        x: 22
        y: 19
    }
    MouseArea {
        id: backMouse

        Accessible.name: "Back"
        Accessible.role: Accessible.Button
        height: 44
        hoverEnabled: true
        width: 44
        x: 8
        y: 5

        onClicked: actions.back()
    }
    Label {
        height: 18
        size: 15
        text: "Actions"
        weight: 600
        x: 52
        y: 18
    }
    Rectangle {
        color: Theme.white(0.09)
        height: 46
        radius: 16
        width: Theme.panelWidth - 28
        x: 14
        y: 56

        Label {
            anchors.fill: parent
            anchors.leftMargin: 16
            anchors.rightMargin: 16
            font.family: actions.copy?.kind === "code" ? Theme.mono : Theme.sans
            text: actions.copy?.title ?? ""
            weight: 500
        }
    }
    Item {
        x: 8
        y: 112

        Rectangle {
            color: actions.accent
            height: 44
            radius: 14
            width: 364
            y: actions.current * 44

            Behavior on y {
                enabled: actions.visible

                NumberAnimation {
                    duration: Theme.time(240)
                    easing.bezierCurve: Theme.highlightCurve
                }
            }
        }
        Repeater {
            model: 4

            Item {
                id: action

                required property int index
                readonly property bool chosen: index === actions.current
                readonly property color ink: chosen ? Theme.inkOn(actions.accent) : Theme.main

                Accessible.name: actions.labels[index]
                Accessible.role: Accessible.Button
                height: 44
                width: 364
                y: index * 44

                Label {
                    anchors.fill: parent
                    anchors.leftMargin: 14
                    color: action.ink
                    size: 14
                    text: actions.labels[action.index]
                }
                Label {
                    anchors.fill: parent
                    anchors.rightMargin: 14
                    color: action.chosen ? action.ink : Theme.hint
                    horizontalAlignment: Text.AlignRight
                    size: 12
                    text: ["Enter", "Shift+Enter", "P", "Del"][action.index]
                }
                MouseArea {
                    anchors.fill: parent
                    hoverEnabled: true

                    onClicked: actions.picked(actions.names[action.index])
                    onPositionChanged: actions.current = action.index
                }
            }
        }
    }
}
