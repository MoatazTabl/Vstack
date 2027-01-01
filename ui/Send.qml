import QtQuick
import Vstack

// Sends a copy, or what is on the shelf, to a device that is near. One click, and it closes itself once that is done.
Sheet {
    id: root

    readonly property var load: Ui.share.basket ?? null
    readonly property bool secret: load?.secret ?? false

    panelHeight: 384
    panelWidth: 420
    title: qsTr("Send to a device")

    Component.onCompleted: Ui.call({
        do: "share",
        place: "window",
        visible: true
    })
    Component.onDestruction: Ui.call({
        do: "share",
        place: "window",
        visible: false
    })

    Timer {
        interval: 1600
        running: Ui.share.sent ?? false

        onTriggered: root.dismiss()
    }
    // The module was turned off.
    Connections {
        function onShareChanged(): void {
            if (Ui.share.mode === undefined)
                root.dismiss();
        }

        target: Ui
    }

    // What is sent
    Card {
        height: 76
        width: 388
        y: 60

        Repeater {
            model: root.load?.files && root.load.paths.length > 1 ? 2 : 0

            Thumb {
                required property int index

                file: root.load.paths[index + 1] ?? null
                rotation: index ? -9 : 9
                visible: index + 1 < (root.load?.paths.length ?? 0)
                x: index ? 15 : 27
                y: 15
            }
        }
        Thumb {
            file: root.load?.files ? root.load.paths[0] : null
            secret: root.secret
            x: 21
            y: 15
        }
        Label {
            height: 56
            maximumLineCount: 3
            size: 12
            text: (root.load?.more ?? "").trim()
            visible: !root.secret && !root.load?.files
            width: parent.width - 98
            wrapMode: Text.Wrap
            x: 82
            y: 10
        }
        Label {
            height: 20
            text: root.secret ? qsTr("This looks like a password") : root.load?.title ?? ""
            visible: root.secret || (root.load?.files ?? false)
            weight: 600
            width: parent.width - 96
            x: 82
            y: root.secret ? 10 : more.text ? 18 : 28
        }
        Label {
            id: more

            color: Theme.second
            height: 18
            maximumLineCount: 1
            size: 12
            text: root.load?.files ? root.load.more : ""
            width: parent.width - 96
            x: 82
            y: 39
        }
        Button {
            strong: true
            text: qsTr("Send it anyway")
            visible: root.secret
            width: 130
            x: 82
            y: 36

            onClicked: Ui.call({
                do: "shareallow"
            })
        }
    }
    Nearby {
        height: 222
        ready: !root.secret
        tip: qsTr("Send")
        width: 388
        x: 16
        y: 146

        onPicked: device => Ui.call({
            do: "sharesend",
            to: device
        })
    }
}
