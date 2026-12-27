import QtQuick

// A group of rows in a sheet.
Rectangle {
    color: own.isOwn ? "transparent" : Theme.over(0.06)
    radius: 18
    width: 548
    x: 16

    Part {
        id: own

        anchors.fill: parent
        part: "card"
    }
}
