import QtQuick

// Where the user types what to look for.
Rectangle {
    id: root

    property alias text: input.text
    property string hint: qsTr("Search")
    signal accepted()

    border.color: Theme.focus
    border.width: input.activeFocus ? 2 : 0
    color: Theme.quiet
    height: 28
    radius: Theme.round(14)

    Label {
        color: Theme.hint
        height: parent.height
        size: 12
        text: root.hint
        visible: !input.text
        x: 12
    }
    Input {
        id: input

        Accessible.name: root.hint
        Accessible.role: Accessible.EditableText
        activeFocusOnTab: true
        clip: true
        color: Theme.main
        font.family: Theme.sans
        font.pixelSize: Theme.px(12)
        height: parent.height
        selectByMouse: true
        selectedTextColor: Theme.dark
        selectionColor: Theme.link
        horizontalAlignment: Theme.rtl ? Text.AlignRight : undefined
        width: parent.width - 24
        x: 12

        onAccepted: root.accepted()

        transform: Flip {
            item: input
        }

        // The second time it closes the window, as everywhere.
        Keys.onEscapePressed: event => {
            event.accepted = text !== "";
            clear();
        }
    }
}
