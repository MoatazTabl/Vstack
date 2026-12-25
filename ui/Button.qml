import QtQuick

// A round button that can also be reached with the keyboard.
Pill {
    property bool strong: false

    activeFocusOnTab: true
    back: strong ? Theme.strong : Theme.quiet
    backHover: strong ? Theme.strongHover : Theme.hover
    border.color: Theme.focus
    border.width: activeFocus ? 2 : 0
    height: 28
    ink: strong ? Theme.strongInk : Theme.main
    weight: 600

    Keys.onReturnPressed: clicked()
    Keys.onSpacePressed: clicked()
}
