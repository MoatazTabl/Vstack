import QtQuick

// One line of text, in the middle of its height.
Text {
    property int size: 13
    property int weight: 400

    color: Theme.main
    elide: Text.ElideRight
    font.family: Theme.sans
    font.pixelSize: size
    font.weight: weight
    textFormat: Text.PlainText
    verticalAlignment: Text.AlignVCenter
}
