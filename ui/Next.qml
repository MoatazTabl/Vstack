import QtQuick
import Vstack

// What the next paste gives while several clips are pasted in order.
Rectangle {
    id: root

    // The clip, with its place and the count, or how many are done.
    property var next: ({})
    readonly property bool done: next.done !== undefined

    border.color: Theme.white(0.13)
    color: Theme.fade(Theme.glass, 0.95)
    height: 50
    radius: 25
    width: 300

    onNextChanged: gone.running = done

    Timer {
        id: gone

        interval: 1200

        onTriggered: Ui.showNext(null)
    }
    MouseArea {
        Accessible.name: "Back to the clips"
        Accessible.role: Accessible.Button
        anchors.fill: parent
        enabled: !root.done

        onClicked: Ui.nextClicked()
    }
    Label {
        anchors.fill: parent
        horizontalAlignment: Text.AlignHCenter
        text: `All ${root.next.done} pasted`
        visible: root.done
        weight: 600
    }
    Item {
        anchors.fill: parent
        visible: !root.done

        Rectangle {
            color: root.done ? "transparent" : Theme.solid(root.next)
            height: 24
            radius: 4
            width: 8
            x: 18
            y: 13
        }
        Label {
            color: Theme.second
            height: 14
            size: 11
            text: "Next to paste"
            x: 36
            y: 9
        }
        Label {
            font.family: root.next.kind === "code" ? Theme.mono : Theme.sans
            height: 16
            horizontalAlignment: Text.AlignLeft
            text: root.next.title ?? ""
            weight: 500
            width: 164
            x: 36
            y: 24
        }
        Label {
            height: 50
            horizontalAlignment: Text.AlignRight
            size: 12
            text: `${root.next.place} of ${root.next.count}`
            weight: 600
            width: 50
            x: 204
        }
        Pill {
            Accessible.name: "Stop pasting in order"
            height: 30
            width: 30
            x: 262
            y: 10

            onClicked: Ui.call({
                do: "unorder"
            })

            Icon {
                anchors.centerIn: parent
                color: Theme.second
                path: "M3 3l10 10M13 3 3 13"
                size: 11
                stroke: 2
            }
        }
    }
}
