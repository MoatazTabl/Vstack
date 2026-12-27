import QtQuick

// One line of text, in the middle of its height.
Text {
    id: label

    // Not in something that isn't mirrored itself.
    property alias flips: flip.flips
    property int size: 13
    property int weight: 400

    color: Theme.main
    elide: Text.ElideRight
    font.family: Theme.sans
    font.pixelSize: size
    font.weight: weight
    horizontalAlignment: Theme.rtl ? Text.AlignRight : undefined // or by the first letter
    textFormat: Text.PlainText
    verticalAlignment: Text.AlignVCenter

    transform: Flip {
        id: flip

        item: label
    }
}
