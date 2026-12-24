import QtQuick

// One copy in the list.
Item {
    id: root

    required property var copy
    property bool chosen: false
    property bool previewed: false
    readonly property color solid: Theme.solid(copy)
    readonly property color ink: chosen ? Theme.inkOn(solid) : "#ffffff"
    readonly property bool isColor: copy.kind === "color"

    Accessible.description: copy.details
    Accessible.name: copy.title
    Accessible.role: Accessible.ListItem
    Accessible.selected: chosen
    height: 46
    width: 364

    // The highlight of the chosen one is already there.
    Rectangle {
        anchors.fill: parent
        color: Theme.tint(root.copy)
        radius: 14
        visible: !root.chosen
    }
    Rectangle {
        border.color: Theme.fade(root.chosen ? root.ink : "#ffffff", 0.8)
        border.width: root.isColor ? 2 : 0
        color: root.chosen && !root.isColor ? Theme.fade(Theme.dark, 0.13) : root.solid
        height: 32
        radius: 10
        width: 32
        x: 7
        y: 7

        Icon {
            anchors.centerIn: parent
            color: Theme.dark
            path: ({
                    code: "M5.5 4.5 2 8l3.5 3.5M10.5 4.5 14 8l-3.5 3.5",
                    link: "M6.5 9.5l3-3M7 4.5 8.5 3a3.18 3.18 0 0 1 4.5 4.5L11.5 9M9 11.5 7.5 13A3.18 3.18 0 0 1 3 8.5L4.5 7",
                    text: "M3 4h10M3 8h10M3 12h6"
                })[root.copy.kind] ?? ""
            visible: !root.isColor
        }
    }
    Label {
        color: root.ink
        font.family: root.copy.kind === "code" ? Theme.mono : Theme.sans
        height: 16
        text: root.copy.title
        weight: 500
        width: 235
        x: 51
        y: 8
    }
    Label {
        color: !root.chosen ? "#d5dbe3" : root.ink === Theme.dark ? "#30363f" : root.ink
        height: 14
        // On the same side as the title.
        horizontalAlignment: root.copy.rtl ? Text.AlignRight : Text.AlignLeft
        size: 11
        text: root.copy.details
        width: 235
        x: 51
        y: 24.5
    }
    Icon {
        color: root.ink
        path: "M4.2 2.5h7.6a2.7 2.7 0 0 1 2.7 2.7v5.6a2.7 2.7 0 0 1-2.7 2.7H4.2a2.7 2.7 0 0 1-2.7-2.7V5.2a2.7 2.7 0 0 1 2.7-2.7zM9.5 2.5v11"
        size: 17
        stroke: 1.4
        x: 297.5
        y: 14.5
    }
    Rectangle {
        bottomRightRadius: 2.5
        color: root.ink
        height: 11.7
        topRightRadius: 2.5
        visible: root.previewed
        width: 5.3
        x: 307.6
        y: 17.2
    }
    Repeater {
        model: 3

        Rectangle {
            required property int index

            color: root.ink
            height: 2.8
            radius: 1.4
            width: 2.8
            x: 338.6 + 5 * index
            y: 21.6
        }
    }
}
