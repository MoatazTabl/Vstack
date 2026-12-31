import QtQuick
import Vstack

// Sends to devices with LocalSend, and receives from them. See crates/app/src/share.rs.
Item {
    id: root

    property bool active
    readonly property var share: Ui.share
    readonly property var basket: share.basket ?? null
    readonly property var devices: share.devices ?? []
    readonly property var transfers: share.transfers ?? []
    // Nothing was found for some seconds.
    property bool isLong: false
    readonly property bool isAlone: active && devices.length === 0

    function time(seconds: real): string {
        return new Date(seconds * 1000).toLocaleTimeString(Theme.locale, Locale.ShortFormat);
    }

    onActiveChanged: Ui.call({
        do: "share",
        visible: active
    })
    onIsAloneChanged: isLong = false
    Component.onDestruction: if (active)
        Ui.call({
            do: "share",
            visible: false
        })

    Timer {
        interval: 5000
        running: root.isAlone && !root.isLong

        onTriggered: root.isLong = true
    }

    // Files and texts can be dropped anywhere here.
    DropArea {
        id: drop

        anchors.fill: parent

        onDropped: event => {
            const paths = event.hasUrls ? event.urls.map(url => Ui.localPath(url)).filter(path => path) : [];
            const text = paths.length ? "" : event.hasUrls ? event.urls[0].toString() : event.hasText ? event.text : "";
            if (!paths.length && !text)
                return;
            event.accept(Qt.CopyAction);
            Ui.call({
                do: "shareadd",
                paths: paths,
                text: text
            });
        }
    }

    component Head: Label {
        color: Theme.second
        height: 24
        size: 12
        weight: 600
        x: 8
    }
    component Line: Rectangle {
        color: ownLine.isOwn ? "transparent" : Theme.over(0.06)
        radius: Theme.round(14)
        width: column.width

        Part {
            id: ownLine

            anchors.fill: parent
            part: "card"
        }
    }

    Flickable {
        id: view

        anchors.fill: parent
        boundsBehavior: Flickable.StopAtBounds
        clip: true
        contentHeight: column.height
        contentWidth: width

        Column {
            id: column

            spacing: 8
            width: view.width

            // What is asked, comes, goes, or has ended
            Repeater {
                model: root.transfers

                Line {
                    id: transfer

                    required property var modelData
                    readonly property string state: modelData.state
                    readonly property bool runs: ["asks", "waits", "moves"].includes(state)
                    readonly property string preview: state === "asks" ? modelData.preview ?? "" : ""

                    border.color: Theme.focus
                    border.width: state === "asks" ? 2 : 0
                    height: 56 + (preview ? words.height + 10 : 0)

                    Label {
                        height: 18
                        text: (transfer.modelData.incoming ? qsTr("%1 from %2") : qsTr("%1 to %2")).arg(transfer.modelData.title).arg(transfer.modelData.with)
                        weight: 600
                        width: parent.width - buttons.width - 34
                        x: 14
                        y: 10
                    }
                    Label {
                        color: transfer.state === "failed" ? Theme.strong : Theme.second
                        height: 16
                        size: 11
                        text: transfer.state === "asks" ? qsTr("Accept it?") : transfer.modelData.text
                        width: parent.width - buttons.width - 34
                        x: 14
                        y: 30
                    }
                    Label {
                        id: words

                        elide: Text.ElideRight
                        height: Math.min(implicitHeight, 90)
                        maximumLineCount: 5
                        size: 12
                        text: transfer.preview
                        visible: transfer.preview !== ""
                        width: parent.width - 28
                        wrapMode: Text.Wrap
                        x: 14
                        y: 54
                    }
                    Rectangle {
                        color: Theme.code
                        height: 3
                        radius: 1.5
                        visible: transfer.state === "moves"
                        width: (parent.width - 28) * Math.min(1, transfer.modelData.part)
                        x: 14
                        y: 50
                    }
                    Row {
                        id: buttons

                        spacing: 6
                        x: parent.width - width - 12
                        y: 14

                        Rectangle {
                            color: Theme.well
                            height: 28
                            radius: Theme.round(14)
                            visible: transfer.state === "pin"
                            width: 90

                            Input {
                                id: pin

                                Accessible.name: qsTr("PIN")
                                color: Theme.main
                                clip: true
                                font.family: Theme.sans
                                font.pixelSize: Theme.px(13)
                                height: parent.height
                                maximumLength: 30
                                width: parent.width - 20
                                x: 10

                                onAccepted: again.clicked()
                            }
                        }
                        Button {
                            id: again

                            strong: true
                            text: qsTr("Send")
                            visible: transfer.state === "pin"
                            width: 76

                            onClicked: Ui.call({
                                do: "sharepin",
                                id: transfer.modelData.id,
                                pin: pin.text
                            })
                        }
                        Button {
                            strong: true
                            text: qsTr("Accept")
                            visible: transfer.state === "asks"
                            width: 84

                            onClicked: Ui.call({
                                do: "shareanswer",
                                id: transfer.modelData.id,
                                accept: true
                            })
                        }
                        Button {
                            text: qsTr("Decline")
                            visible: transfer.state === "asks"
                            width: 84

                            onClicked: Ui.call({
                                do: "shareanswer",
                                id: transfer.modelData.id,
                                accept: false
                            })
                        }
                        Button {
                            text: qsTr("Show")
                            visible: transfer.modelData.canShow && !transfer.runs
                            width: 70

                            onClicked: Ui.call({
                                do: "shareshow",
                                id: transfer.modelData.id
                            })
                        }
                        Button {
                            text: transfer.runs ? qsTr("Cancel") : qsTr("Close")
                            visible: transfer.state !== "asks"
                            width: 76

                            onClicked: Ui.call({
                                do: "sharecancel",
                                id: transfer.modelData.id
                            })
                        }
                    }
                }
            }

            // What waits for a device
            Line {
                border.color: Theme.focus
                border.width: drop.containsDrag ? 2 : 0
                height: root.basket?.secret ? 96 : 60

                Icon {
                    color: Theme.second
                    path: "M8 10V2M5 5l3-3 3 3M2 9v5h12V9"
                    stroke: 1.6
                    x: 16
                    y: 22
                }
                Label {
                    height: 18
                    text: root.basket ? qsTr("Send: %1").arg(root.basket.title) : qsTr("Drop files or text here to send them")
                    weight: 600
                    width: parent.width - 150
                    x: 46
                    y: 12
                }
                Label {
                    color: Theme.second
                    height: 16
                    maximumLineCount: 1
                    size: 11
                    text: !root.basket ? qsTr("Or pick “Send to a device” for a copy or on the shelf") : root.basket.secret ? qsTr("This looks like a password") : root.basket.more.replace(/\s+/g, " ")
                    width: parent.width - 150
                    x: 46
                    y: 32
                }
                Button {
                    text: qsTr("Cancel")
                    visible: root.basket !== null
                    width: 76
                    x: parent.width - width - 12
                    y: 16

                    onClicked: Ui.call({
                        do: "shareempty"
                    })
                }
                Button {
                    strong: true
                    text: qsTr("Send it anyway")
                    visible: root.basket?.secret ?? false
                    width: 150
                    x: 46
                    y: 56

                    onClicked: Ui.call({
                        do: "shareallow"
                    })
                }
            }

            Head {
                text: qsTr("Devices nearby")
            }
            Repeater {
                model: root.devices

                Line {
                    id: device

                    required property var modelData
                    readonly property bool canSend: root.basket !== null && !root.basket.secret

                    height: 52

                    About {
                        accent: Theme.link
                        more: device.modelData.address + (device.modelData.encrypted ? "" : " · " + qsTr("Not encrypted"))
                        path: device.modelData.kind === "mobile" ? "M5 1.500h6v13H5zM7.500 12.500h1" : "M3 3h10v7H3zM8 10v3m-3 0h6"
                        title: device.modelData.name
                        width: parent.width - 100
                    }
                    Button {
                        Accessible.name: qsTr("Send to %1").arg(device.modelData.name)
                        enabled: device.canSend
                        opacity: device.canSend ? 1 : 0.4
                        strong: device.canSend
                        text: qsTr("Send")
                        width: 76
                        x: parent.width - width - 12
                        y: 12

                        onClicked: if (device.canSend)
                            Ui.call({
                                do: "sharesend",
                                to: device.modelData.fingerprint
                            })
                    }
                }
            }
            Label {
                height: root.isLong ? 54 : 30
                color: Theme.second
                size: 12
                text: root.isLong ? qsTr("No device found yet. Open LocalSend on the other device, in the same network. If this computer has a firewall, it has to allow port 53317 for TCP and UDP.") : qsTr("Looking for devices with LocalSend…")
                verticalAlignment: Text.AlignTop
                visible: root.isAlone && !root.share.trouble
                width: parent.width - 16
                wrapMode: Text.Wrap
                x: 8
            }
            Label {
                color: Theme.strong
                height: visible ? 36 : 0
                size: 12
                text: root.share.trouble ? qsTr("Sharing doesn't work now: %1").arg(root.share.trouble) : ""
                verticalAlignment: Text.AlignTop
                visible: text !== ""
                width: parent.width - 16
                wrapMode: Text.Wrap
                x: 8
            }

            Head {
                text: qsTr("Receive")
            }
            Line {
                height: 104

                Row {
                    spacing: 6
                    x: parent.width - width - 12
                    y: 12

                    Repeater {
                        model: [["off", qsTr("Off")], ["minutes", qsTr("10 minutes")], ["always", qsTr("Always")]]

                        Button {
                            required property var modelData

                            Accessible.checked: strong
                            Accessible.role: Accessible.RadioButton
                            strong: root.share.mode === modelData[0]
                            text: modelData[1]
                            width: 92

                            onClicked: Ui.call({
                                do: "sharemode",
                                mode: modelData[0]
                            })
                        }
                    }
                }
                Label {
                    height: 18
                    text: root.share.mode === "always" ? qsTr("Others can ask") : root.share.until ? qsTr("Others can ask until %1").arg(root.time(root.share.until)) : qsTr("Nobody can send to you")
                    weight: 600
                    width: parent.width - 330
                    x: 14
                    y: 10
                }
                Label {
                    color: Theme.second
                    height: 16
                    size: 11
                    text: qsTr("You accept each transfer first")
                    width: parent.width - 330
                    x: 14
                    y: 30
                }
                Label {
                    color: Theme.second
                    height: 28
                    size: 12
                    text: qsTr("Your name there")
                    width: 130
                    x: 14
                    y: 62
                }
                Rectangle {
                    border.color: Theme.focus
                    border.width: called.activeFocus ? 2 : 0
                    color: Theme.well
                    height: 28
                    radius: Theme.round(14)
                    width: 220
                    x: 150
                    y: 62

                    Input {
                        id: called

                        Accessible.name: qsTr("Your name there")
                        activeFocusOnTab: true
                        clip: true
                        color: Theme.main
                        font.family: Theme.sans
                        font.pixelSize: Theme.px(13)
                        height: parent.height
                        maximumLength: 40
                        text: root.share.wishedName ?? ""
                        width: parent.width - 24
                        x: 12

                        onEditingFinished: if (text.trim() !== (root.share.wishedName ?? ""))
                            Ui.call({
                                do: "sharename",
                                name: text
                            })
                    }
                    Label {
                        color: Theme.second
                        height: parent.height
                        text: root.share.name ?? ""
                        visible: called.text === ""
                        width: parent.width - 24
                        x: 12
                    }
                }
            }
            Label {
                color: Theme.second
                height: 36
                size: 12
                text: qsTr("Another app here, probably LocalSend, uses the port that is meant for this, so some devices may not find Vstack.")
                verticalAlignment: Text.AlignTop
                visible: root.share.usual === false
                width: parent.width - 16
                wrapMode: Text.Wrap
                x: 8
            }
        }
    }
}
