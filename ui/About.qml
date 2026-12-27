import QtQuick

// What a row is about, with an icon like those of the clips.
Item {
    id: about

    property string path
    property color accent
    property string title
    property string more

    height: 52

    Rectangle {
        color: about.accent
        height: 32
        radius: Theme.round(10)
        width: 32
        x: 14
        y: 10

        Icon {
            anchors.centerIn: parent
            color: Theme.inkOn(about.accent)
            path: about.path
            stroke: 1.6
        }
    }
    Label {
        height: 17
        text: about.title
        weight: 600
        x: 58
        y: 9
    }
    Label {
        color: Theme.second
        height: 15
        size: 11
        text: about.more
        x: 58
        y: 27
    }
}
