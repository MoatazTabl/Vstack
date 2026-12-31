import QtQuick
import Vstack

// What can be done with a clip, besides pasting it.
Item {
    id: actions

    required property var copy
    property int current: 0
    readonly property color accent: Theme.chosen(copy)
    // Passwords and keys don't go there.
    readonly property var shelve: Ui.shelf.items !== undefined && !copy?.secret ? ["shelve"] : []
    // Passwords and keys only after another question.
    readonly property var share: Ui.share.mode !== undefined ? ["sharecopy"] : []
    readonly property var names: {
        if (copy?.kind === "image")
            return ["path", "save", "open", ...shelve, ...share, "pin", "delete"];
        if (copy?.kind === "file")
            return ["special", "plain", "open", ...shelve, ...share, "pin", "delete"];
        return [...(copy?.kind === "link" ? ["open"] : []), ...(copy?.tracked ? ["clean"] : []),
            ...(copy?.secret ? [] : ["special"]), "plain", "edit",
            ...(copy?.secret ? ["show"] : ["text", "code"].includes(copy?.kind) ? ["hide"] : []),
            ...(copy?.secret ? [] : ["qr"]), ...shelve, ...share, "pin", "delete"];
    }
    readonly property var labels: ({
            open: copy?.kind === "link" ? qsTr("Open in the browser") : qsTr("Show in file manager"),
            clean: qsTr("Paste without tracking"),
            special: ({
                    text: qsTr("Paste in capitals"),
                    code: qsTr("Paste on one line"),
                    link: qsTr("Paste without https"),
                    color: qsTr("Paste as RGB"),
                    file: qsTr("Paste the name")
                })[copy?.kind] ?? "",
            path: qsTr("Paste as file path"),
            save: qsTr("Save as file"),
            plain: copy?.kind === "file" ? qsTr("Paste the path") : qsTr("Paste as plain text"),
            edit: qsTr("Edit before pasting"),
            qr: qsTr("Show QR code"),
            shelve: qsTr("Put on the shelf"),
            sharecopy: qsTr("Send to a device"),
            show: qsTr("Not a password"),
            hide: qsTr("It's a password"),
            pin: copy?.pinned ? qsTr("Unpin") : qsTr("Pin"),
            "delete": qsTr("Delete")
        })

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
        radius: Theme.round(18)
        visible: backMouse.containsMouse
        width: 36
        x: 8
        y: 4
    }
    Icon {
        path: "M10 3 5 8l5 5"
        points: true
        stroke: 1.7
        x: 18
        y: 14
    }
    MouseArea {
        id: backMouse

        Accessible.name: qsTr("Back")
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
        text: qsTr("Actions")
        weight: 600
        x: 46
        y: 13
    }
    Rectangle {
        color: Theme.over(0.09)
        height: 38
        radius: Theme.round(13)
        width: Theme.panelWidth - 24
        x: 12
        y: 46

        Label {
            anchors.fill: parent
            anchors.leftMargin: 14
            anchors.rightMargin: 14
            isCode: actions.copy?.kind === "code"
            text: actions.copy?.title ?? ""
            weight: 500
        }
    }
    Item {
        x: 8
        y: 92

        Rectangle {
            color: mark.isOwn ? "transparent" : actions.accent
            height: 38
            radius: Theme.round(12)
            width: Theme.clipWidth
            y: actions.current * 38

            Behavior on y {
                enabled: actions.visible

                NumberAnimation {
                    duration: Theme.time(240)
                    easing.bezierCurve: Theme.highlightCurve
                }
            }

            Part {
                id: mark

                readonly property color color: actions.accent

                anchors.fill: parent
                part: "highlight"
            }
        }
        Repeater {
            model: actions.names

            Item {
                id: action

                required property int index
                required property string modelData
                readonly property bool chosen: index === actions.current
                readonly property color ink: chosen ? Theme.chosenInk(actions.copy) : Theme.main

                Accessible.name: actions.labels[modelData]
                Accessible.role: Accessible.Button
                height: 38
                width: Theme.clipWidth
                y: index * 38

                Label {
                    anchors.fill: parent
                    anchors.leftMargin: 14
                    color: action.ink
                    size: 13
                    text: actions.labels[action.modelData]
                }
                Label {
                    anchors.fill: parent
                    anchors.rightMargin: 14
                    color: action.chosen ? action.ink : Theme.hint
                    horizontalAlignment: Theme.end
                    size: 11
                    text: ({
                            open: `${Ui.control}+O`,
                            special: action.index === 0 ? "Enter" : "",
                            path: "Enter",
                            save: "S",
                            plain: "Shift+Enter",
                            edit: `${Ui.control}+E`,
                            qr: "Q",
                            pin: "P",
                            "delete": "Del"
                        })[action.modelData] ?? ""
                }
                MouseArea {
                    anchors.fill: parent
                    hoverEnabled: true

                    onClicked: actions.picked(action.modelData)
                    onPositionChanged: actions.current = action.index
                }
            }
        }
    }
}
