import QtQuick

// The soft shadow of a panel of the same size. It is see-through where the panel is.
BorderImage {
    anchors.bottomMargin: -92
    anchors.leftMargin: -60
    anchors.rightMargin: -60
    anchors.topMargin: -34
    border.bottom: 172
    border.left: 200
    border.right: 200
    border.top: 114
    source: visible ? "image://vstack/shadow/" + Theme.radius : ""
    visible: opacity > 0
}
