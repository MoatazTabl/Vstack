import QtQuick

// The last values as thin bars, with the newest at the right. Each value has as many parts as there are colours.
Row {
    id: root

    // Lists of numbers from 0 to 1
    property var values: []
    property var colors: [Theme.link]
    property int thin: 2

    layoutDirection: Qt.RightToLeft
    spacing: 1

    Repeater {
        model: Math.min(root.values.length, Math.floor(root.width / (root.thin * root.colors.length + 1)))

        Item {
            id: bar

            required property int index
            readonly property var one: root.values[root.values.length - 1 - index] ?? []

            height: root.height
            width: root.thin * root.colors.length

            Repeater {
                model: root.colors

                Rectangle {
                    required property int index
                    required property color modelData

                    anchors.bottom: parent.bottom
                    color: modelData
                    height: Math.max(1, root.height * Math.min(1, bar.one[index] ?? 0))
                    radius: Theme.round(1)
                    width: root.thin
                    x: index * root.thin
                }
            }
        }
    }
}
