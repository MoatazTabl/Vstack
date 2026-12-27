import QtQuick

// A window with a panel like the popup, and room around it for its shadow.
Item {
    id: root

    property string title
    property int panelHeight
    default property alias content: panel.data
    // Where the panel is in the window
    readonly property rect area: Qt.rect(panel.x, panel.y, panel.width, panel.height)
    readonly property int radius: Theme.radius

    function dismiss(): void {
        Window.window.close();
    }

    height: panelHeight + 126
    width: 700

    Component.onCompleted: forceActiveFocus()
    Keys.onEscapePressed: dismiss()

    Glass {
        id: panel

        height: root.panelHeight
        width: 580
        x: 60
        y: 34

        // There is no frame, so the panel itself moves the window.
        MouseArea {
            anchors.fill: parent

            onPressed: root.Window.window.startSystemMove()
        }
        Label {
            height: 22
            size: 17
            text: root.title
            weight: 600
            x: 30
            y: 18
        }
        Pill {
            Accessible.name: qsTr("Close")
            back: Theme.over(0.08)
            height: 32
            width: 32
            x: panel.width - 62
            y: 13

            onClicked: root.dismiss()

            Icon {
                anchors.centerIn: parent
                path: "M3 3l10 10M13 3 3 13"
                size: 12
                stroke: 2
            }
        }
    }
}
