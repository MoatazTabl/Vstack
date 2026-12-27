import QtQuick

// A round button that can also be reached with the keyboard.
Pill {
    property bool strong: false

    activeFocusOnTab: true
    back: strong ? Theme.strong : Theme.quiet
    backHover: strong ? Theme.strongHover : Theme.hover
    // Those without a back are parts of something else, such as tabs.
    readonly property bool stands: back.a > 0

    border.color: activeFocus ? Theme.focus : Theme.line
    border.width: activeFocus ? 2 : stands ? Theme.design.line : 0
    height: 28
    ink: strong ? Theme.strongInk : Theme.main
    weight: 600

    Loader {
        active: Theme.design.extra === "bevel" && parent.stands
        anchors.fill: parent

        sourceComponent: Bevel {}
    }

    Keys.onReturnPressed: clicked()
    Keys.onSpacePressed: clicked()
}
