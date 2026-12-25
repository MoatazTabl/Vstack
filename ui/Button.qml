import QtQuick

// A round button that can also be reached with the keyboard.
Pill {
    property bool strong: false

    activeFocusOnTab: true
    back: strong ? "#ffffff" : Theme.quiet
    backHover: strong ? Theme.fade(Theme.dark, 0.1) : Theme.hover
    border.color: Theme.link
    border.width: activeFocus ? 2 : 0
    height: 28
    ink: strong ? Theme.dark : Theme.main
    weight: 600

    Keys.onReturnPressed: clicked()
    Keys.onSpacePressed: clicked()
}
