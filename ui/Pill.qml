import QtQuick

// A round button.
Rectangle {
    id: pill

    property string text
    property int size: 12
    property int weight: 500
    property color ink: Theme.main
    property color back: "transparent"
    property color backHover: Theme.hover
    readonly property alias hovered: mouse.containsMouse

    signal clicked

    Accessible.name: text
    Accessible.role: Accessible.Button
    Accessible.onPressAction: pill.clicked()
    color: back
    radius: Theme.round(height / 2)

    Rectangle {
        anchors.fill: parent
        color: pill.backHover
        radius: pill.radius
        visible: mouse.containsMouse
    }
    Label {
        anchors.fill: parent
        color: pill.ink
        horizontalAlignment: Text.AlignHCenter
        size: pill.size
        text: pill.text
        weight: pill.weight
    }
    MouseArea {
        id: mouse

        anchors.fill: parent
        hoverEnabled: true

        onClicked: pill.clicked()
    }
}
