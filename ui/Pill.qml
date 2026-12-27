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
    // Only the words: something else is behind them.
    property bool bare: false
    readonly property alias hovered: mouse.containsMouse
    // What it does matters most.
    readonly property bool stands: back.a > 0.5

    signal clicked

    Accessible.name: text
    Accessible.role: Accessible.Button
    Accessible.onPressAction: pill.clicked()
    color: own.isOwn ? "transparent" : back
    radius: Theme.round(height / 2)

    Part {
        id: own

        readonly property color color: pill.back
        readonly property bool strong: pill.stands
        readonly property bool hovered: mouse.containsMouse
        readonly property bool pressed: mouse.pressed

        active: pill.back.a > 0 && !pill.bare
        anchors.fill: parent
        part: "back"
    }
    Rectangle {
        anchors.fill: parent
        color: pill.backHover
        radius: pill.radius
        visible: mouse.containsMouse && !own.item
    }
    Label {
        anchors.fill: parent
        color: own.item && pill.stands ? Theme.inkOnBack(pill.back, pill.ink) : pill.ink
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
