import QtQuick

// On or off.
About {
    id: toggle

    property bool on

    signal flipped(bool on)

    function flip(): void {
        flipped(!on);
    }

    Accessible.checkable: true
    Accessible.checked: on
    Accessible.description: more
    Accessible.name: title
    Accessible.onPressAction: flip()
    Accessible.onToggleAction: flip()
    Accessible.role: Accessible.CheckBox
    activeFocusOnTab: true
    width: parent.width

    Keys.onReturnPressed: flip()
    Keys.onSpacePressed: flip()

    Rectangle {
        border.color: Theme.focus
        border.width: toggle.activeFocus ? 2 : 0
        color: toggle.on ? Theme.code : Theme.quiet
        height: 26
        radius: 13
        width: 44
        x: toggle.width - width - 14
        y: 13

        Behavior on color {
            ColorAnimation {
                duration: Theme.time(160)
            }
        }

        Rectangle {
            color: toggle.on ? Theme.dark : Theme.main
            height: 18
            radius: 9
            width: 18
            x: toggle.on ? 22 : 4
            y: 4

            Behavior on x {
                NumberAnimation {
                    duration: Theme.time(240)
                    easing.bezierCurve: Theme.highlightCurve
                }
            }
        }
    }
    MouseArea {
        anchors.fill: parent

        onClicked: toggle.flip()
    }
}
