import QtQuick

// One copy in the list.
Item {
    id: root

    required property var copy
    property bool chosen: false
    property bool previewed: false
    // Whether the mouse is on the icon, which adds it to the paste order.
    property bool adding: false
    // Only the copy itself, without the buttons after it.
    property bool plain: false
    readonly property real textWidth: plain ? width - 45 - 130 : 202
    readonly property color solid: Theme.solid(copy)
    readonly property color ink: chosen ? Theme.chosenInk(copy) : Theme.strong
    // Whether the icon is on a field in its colour.
    readonly property bool hasChip: Theme.design.chips || isColor
    readonly property bool isColor: copy.kind === "color"
    // The two at the end. They can be clicked either way.
    readonly property bool hasButtons: chosen || !Theme.design.calmRows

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
        radius: Theme.round(12)
        visible: !root.chosen && !row.isOwn
    }
    Part {
        id: row

        readonly property var copy: root.copy
        readonly property bool chosen: root.chosen

        anchors.fill: parent
        part: "row"
    }
    Part {
        id: chip

        readonly property color color: root.chosen && Theme.design.chosen === "accent" && !root.isColor ? Theme.fade(root.ink, 0.13) : root.solid

        height: 28
        part: "chip"
        visible: !root.isColor || Theme.design.chips
        width: 28
        x: 6
        y: 6
    }
    Rectangle {
        border.color: Theme.fade(root.chosen ? root.ink : Theme.strong, 0.8)
        border.width: root.isColor && !(chip.isOwn && chip.visible) ? 2 : 0
        color: chip.isOwn && (Theme.design.chips || !root.isColor) ? "transparent" : root.chosen && !root.isColor && Theme.design.chosen !== "quiet" ? Theme.fade(root.ink, 0.13) : root.hasChip ? root.solid : "transparent"
        height: 28
        radius: Theme.round(9)
        width: 28
        x: 6
        y: 6

        Icon {
            color: root.chosen && Theme.design.chosen !== "quiet" ? root.ink : root.hasChip ? Theme.inkOn(root.solid) : Theme.solidInk(root.copy)
            path: root.copy.secret ? "M7.500 5.500a2.750 2.750 0 1 1-5.500 0a2.750 2.750 0 0 1 5.500 0zM6.700 7.450 13.500 14.250M10.500 11.250 12.500 9.250" : ({
                    code: "M5.5 4.5 2 8l3.5 3.5M10.5 4.5 14 8l-3.5 3.5",
                    image: "M2.5 3.5h11v9h-11zM2.5 10.5 6 7.5l2.5 2.200 2-1.700 3 2.500",
                    file: "M4 2h5l3.500 3.500V14H4zM9 2v3.500h3.500",
                    link: "M6.5 9.5l3-3M7 4.5 8.5 3a3.18 3.18 0 0 1 4.5 4.5L11.5 9M9 11.5 7.5 13A3.18 3.18 0 0 1 3 8.5L4.5 7",
                    text: "M3 4h10M3 8h10M3 12h6"
                })[root.copy.kind] ?? ""
            visible: !root.isColor && !fileIcon.visible
            // Out of the way of the app.
            x: badge.visible ? 3.5 : 6
            y: badge.visible ? 3 : 6
        }
        // The icon of this kind of file.
        Picture {
            id: fileIcon

            height: 20
            source: root.copy.file ? "image://app/" + encodeURIComponent(root.copy.file) : ""
            sourceSize: Qt.size(Math.ceil(20 * Screen.devicePixelRatio), Math.ceil(20 * Screen.devicePixelRatio))
            visible: status === Image.Ready && implicitWidth > 1
            width: 20
            x: badge.visible ? 1.5 : 4
            y: badge.visible ? 1.5 : 4
        }
    }
    // The picture itself, once it is read. It has round corners already.
    Picture {
        asynchronous: true
        height: 28
        source: root.copy.picture ? "image://picture/" + encodeURIComponent("thumb/" + root.copy.picture) : ""
        sourceSize: Qt.size(Math.ceil(28 * Screen.devicePixelRatio), Math.ceil(28 * Screen.devicePixelRatio))
        visible: status === Image.Ready
        width: 28
        x: 6
        y: 6
    }
    // Where it was copied.
    Picture {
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
        radius: Theme.round(16)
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
        font.strikeout: root.copy.gone === true
        isCode: root.copy.kind === "code"
        height: 16
        // What matched the search has a line under it.
        text: !root.copy.styled ? root.copy.title : root.chosen ? root.copy.styled : root.copy.styled.split("<u>").join(`<font color="${Theme.codeInk}"><u>`).split("</u>").join("</u></font>")
        textFormat: root.copy.styled ? Text.StyledText : Text.PlainText
        weight: 500
        width: root.textWidth
        x: 45
        y: 4.5
    }
    Label {
        color: !root.chosen || Theme.design.chosen === "quiet" ? (Theme.light || Theme.pack ? Theme.second : "#d5dbe3") : root.ink === Theme.dark ? "#30363f" : root.ink
        height: 14
        // On the same side as the title.
        horizontalAlignment: Theme.rtl ? Text.AlignRight : root.copy.rtl === true ? Text.AlignRight : Text.AlignLeft
        size: 11
        text: root.copy.details
        width: root.textWidth
        x: 45
        y: 20.5
    }
    Icon {
        color: root.ink
        visible: !root.plain && root.hasButtons
        points: true
        path: "M4.2 2.5h7.6a2.7 2.7 0 0 1 2.7 2.7v5.6a2.7 2.7 0 0 1-2.7 2.7H4.2a2.7 2.7 0 0 1-2.7-2.7V5.2a2.7 2.7 0 0 1 2.7-2.7zM9.5 2.5v11"
        size: 17
        stroke: 1.4
        x: 257.5
        y: 11.5
    }
    Rectangle {
        bottomRightRadius: Theme.round(2.5)
        color: root.ink
        height: 11.7
        topRightRadius: Theme.round(2.5)
        visible: root.previewed && !root.plain && root.hasButtons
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
            radius: Theme.round(1.4)
            visible: !root.plain && root.hasButtons
            width: 2.8
            x: 290.6 + 5 * index
            y: 18.6
        }
    }
}
