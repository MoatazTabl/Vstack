import QtQuick

// One copy in the list.
Item {
    id: root

    required property var copy
    property bool chosen: false
    property bool previewed: false
    // Whether the mouse is on the icon, which adds it to the paste order.
    property bool adding: false
    readonly property color solid: Theme.solid(copy)
    readonly property color ink: chosen ? Theme.inkOn(solid) : "#ffffff"
    readonly property bool isColor: copy.kind === "color"

    Accessible.description: copy.details
    Accessible.name: copy.title
    Accessible.role: Accessible.ListItem
    Accessible.selected: chosen
    height: Theme.clipHeight
    width: Theme.clipWidth

    // The highlight of the chosen one is already there.
    Rectangle {
        anchors.fill: parent
        color: Theme.tint(root.copy)
        radius: 12
        visible: !root.chosen
    }
    Rectangle {
        border.color: Theme.fade(root.chosen ? root.ink : "#ffffff", 0.8)
        border.width: root.isColor ? 2 : 0
        color: root.chosen && !root.isColor ? Theme.fade(Theme.dark, 0.13) : root.solid
        height: 28
        radius: 9
        width: 28
        x: 6
        y: 6

        Icon {
            color: Theme.dark
            path: ({
                    code: "M5.5 4.5 2 8l3.5 3.5M10.5 4.5 14 8l-3.5 3.5",
                    link: "M6.5 9.5l3-3M7 4.5 8.5 3a3.18 3.18 0 0 1 4.5 4.5L11.5 9M9 11.5 7.5 13A3.18 3.18 0 0 1 3 8.5L4.5 7",
                    text: "M3 4h10M3 8h10M3 12h6"
                })[root.copy.kind] ?? ""
            visible: !root.isColor
            // Out of the way of the app.
            x: badge.visible ? 3.5 : 6
            y: badge.visible ? 3 : 6
        }
    }
    // Where it was copied.
    Image {
        id: badge

        height: 18
        source: root.copy.icon ? "image://app/" + encodeURIComponent(root.copy.icon) : ""
        sourceSize: Qt.size(Math.ceil(18 * Screen.devicePixelRatio), Math.ceil(18 * Screen.devicePixelRatio))
        visible: status === Image.Ready && implicitWidth > 1 && !order.visible
        width: 18
        x: 20
        y: 20
    }
    // The place in the paste order.
    Rectangle {
        id: order

        border.color: Theme.dark
        border.width: 2
        color: "#ffffff"
        height: 32
        radius: 16
        visible: root.copy.place > 0 || root.adding
        width: 32
        x: 4
        y: 4

        Label {
            anchors.fill: parent
            color: Theme.dark
            horizontalAlignment: Text.AlignHCenter
            size: 14
            text: root.copy.place || "+"
            weight: 600
        }
    }
    Label {
        color: root.ink
        font.family: root.copy.kind === "code" ? Theme.mono : Theme.sans
        height: 16
        // What matched the search has a line under it.
        text: !root.copy.styled ? root.copy.title : root.chosen ? root.copy.styled : root.copy.styled.split("<u>").join(`<font color="${Theme.code}"><u>`).split("</u>").join("</u></font>")
        textFormat: root.copy.styled ? Text.StyledText : Text.PlainText
        weight: 500
        width: 202
        x: 45
        y: 4.5
    }
    Label {
        color: !root.chosen ? "#d5dbe3" : root.ink === Theme.dark ? "#30363f" : root.ink
        height: 14
        // On the same side as the title.
        horizontalAlignment: root.copy.rtl ? Text.AlignRight : Text.AlignLeft
        size: 11
        text: root.copy.details
        width: 202
        x: 45
        y: 20.5
    }
    Icon {
        color: root.ink
        path: "M4.2 2.5h7.6a2.7 2.7 0 0 1 2.7 2.7v5.6a2.7 2.7 0 0 1-2.7 2.7H4.2a2.7 2.7 0 0 1-2.7-2.7V5.2a2.7 2.7 0 0 1 2.7-2.7zM9.5 2.5v11"
        size: 17
        stroke: 1.4
        x: 257.5
        y: 11.5
    }
    Rectangle {
        bottomRightRadius: 2.5
        color: root.ink
        height: 11.7
        topRightRadius: 2.5
        visible: root.previewed
        width: 5.3
        x: 267.6
        y: 14.2
    }
    Repeater {
        model: 3

        Rectangle {
            required property int index

            color: root.ink
            height: 2.8
            radius: 1.4
            width: 2.8
            x: 290.6 + 5 * index
            y: 18.6
        }
    }
}
