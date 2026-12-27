import QtQuick

// For languages that are written from the right, each panel is mirrored: see Glass.qml. This turns an item in it back,
// so its place is mirrored, but not what is in it.
Scale {
    required property Item item
    property bool flips: true

    origin.x: item.width / 2
    xScale: flips && Theme.rtl ? -1 : 1
}
