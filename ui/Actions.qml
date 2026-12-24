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
        height: 36
        radius: 18
        visible: backMouse.containsMouse
        width: 36
        x: 8
        y: 4
    }
    Icon {
        path: "M10 3 5 8l5 5"
        stroke: 1.7
        x: 18
        y: 14
    }
    MouseArea {
        id: backMouse

        Accessible.name: "Back"
        Accessible.role: Accessible.Button
        height: 36
        hoverEnabled: true
        width: 36
        x: 8
        y: 4

        onClicked: actions.back()
    }
    Label {
        height: 18
        size: 14
        text: "Actions"
        weight: 600
        x: 46
        y: 13
    }
    Rectangle {
        color: Theme.white(0.09)
        height: 38
        radius: 13
        width: Theme.panelWidth - 24
        x: 12
        y: 46

        Label {
            anchors.fill: parent
            anchors.leftMargin: 14
            anchors.rightMargin: 14
            font.family: actions.copy?.kind === "code" ? Theme.mono : Theme.sans
            text: actions.copy?.title ?? ""
            weight: 500
        }
    }
    Item {
        x: 8
        y: 92

        Rectangle {
            color: actions.accent
            height: 38
            radius: 12
            width: Theme.clipWidth
            y: actions.current * 38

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
                height: 38
                width: Theme.clipWidth
                y: index * 38

                Label {
                    anchors.fill: parent
                    anchors.leftMargin: 14
                    color: action.ink
                    size: 13
                    text: actions.labels[action.index]
                }
                Label {
                    anchors.fill: parent
                    anchors.rightMargin: 14
                    color: action.chosen ? action.ink : Theme.hint
                    horizontalAlignment: Text.AlignRight
                    size: 11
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
