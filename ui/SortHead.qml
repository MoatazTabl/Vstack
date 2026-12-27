import QtQuick

// The name of a column. A click sorts by it, and another one turns that around.
Pill {
    id: root

    property string name
    // What it is sorted by now
    property string sort
    property bool reversed
    property bool leads: false

    signal picked(string sort, bool reversed)

    Accessible.name: qsTr("Sort by %1").arg(text)
    activeFocusOnTab: true
    border.color: Theme.focus
    border.width: activeFocus ? 2 : 0
    height: 24
    ink: "transparent"

    Keys.onReturnPressed: clicked()
    Keys.onSpacePressed: clicked()
    onClicked: picked(name, sort === name && !reversed)

    Label {
        anchors.fill: parent
        color: root.sort === root.name ? Theme.main : Theme.hint
        horizontalAlignment: root.leads ? Theme.start : Theme.end
        size: 12
        text: root.text + (root.sort !== root.name ? "" : root.reversed ? " ↑" : " ↓")
        weight: root.sort === root.name ? 600 : 400
    }
}
