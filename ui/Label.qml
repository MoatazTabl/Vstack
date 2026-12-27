import QtQuick

// One line of text, in the middle of its height.
Text {
    id: label

    // Not in something that isn't mirrored itself.
    property alias flips: flip.flips
    property int size: 13
    property int weight: 400
    // Code has its own font, in the same size in all designs.
    property bool isCode: false

    color: Theme.main
    elide: Text.ElideRight
    font.family: isCode ? Theme.mono : Theme.sans
    font.pixelSize: isCode ? size : Theme.px(size)
    font.weight: Theme.weight(weight)
    horizontalAlignment: Theme.rtl ? Text.AlignRight : undefined // or by the first letter
    textFormat: Text.PlainText
    verticalAlignment: Text.AlignVCenter

    transform: Flip {
        id: flip

        item: label
    }
}
