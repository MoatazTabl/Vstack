import QtQuick
import Vstack

// The devices that are near, as round buttons. Each shows how sending to it goes.
Item {
    id: root

    readonly property var share: Ui.share
    readonly property var devices: share.devices ?? []
    readonly property var transfers: (share.transfers ?? []).filter(transfer => !transfer.incoming && transfer.now)
    // A device that wants a PIN.
    readonly property var moving: transfers.filter(transfer => transfer.state === "moves").slice(0, 3)
    readonly property var locked: transfers.find(transfer => transfer.state === "pin") ?? null
    // What a click on a device does, while nothing is sent to it.
    property string tip
    property bool ready: true
    // Nothing was found for some seconds.
    property bool isLong: false
    readonly property bool isAlone: visible && devices.length === 0 && !share.trouble

    signal picked(string device)

    function percent(transfer: var): string {
        return Math.floor(Math.min(1, transfer.part) * 100) + "%";
    }

    onIsAloneChanged: isLong = false

    Timer {
        interval: 6000
        running: root.isAlone && !root.isLong

        onTriggered: root.isLong = true
    }

    // Looking for them
    Item {
        anchors.horizontalCenter: parent.horizontalCenter
        height: 130
        visible: root.isAlone
        width: 130
        y: Math.max(0, (parent.height - 210) / 2)

        Repeater {
            model: 3

            Rectangle {
                id: wave

                required property int index
                property real part: (index + 1) / 3

                anchors.centerIn: parent
                border.color: Theme.fade(Theme.main, 0.34 * (1 - part))
                border.width: 1.5
                color: "transparent"
                height: 48 + 82 * part
                radius: height / 2
                width: height

                NumberAnimation on part {
                    duration: 3000
                    from: wave.index / 3
                    loops: Animation.Infinite
                    running: root.isAlone && !Theme.calm
                    to: wave.index / 3 + 1
                }
                // Each begins again in the middle once it is outside.
                onPartChanged: if (part > 1)
                    part -= 1
            }
        }
        Rectangle {
            anchors.centerIn: parent
            color: Theme.link
            height: 48
            radius: Theme.round(24)
            width: 48

            Icon {
                anchors.centerIn: parent
                color: Theme.inkOn(Theme.link)
                path: "M3 3.500h10v7H3zM1.500 13h13"
                size: 20
            }
        }
    }
    Column {
        anchors.horizontalCenter: parent.horizontalCenter
        spacing: 4
        visible: root.isAlone || !!root.share.trouble
        width: Math.min(parent.width - 40, 400)
        y: root.share.trouble ? parent.height / 2 - 30 : Math.max(0, (parent.height - 210) / 2) + 140

        Label {
            horizontalAlignment: Text.AlignHCenter
            text: root.share.trouble ? qsTr("Sharing doesn't work now") : qsTr("Looking for devices…")
            weight: 600
            width: parent.width
        }
        Label {
            color: Theme.second
            horizontalAlignment: Text.AlignHCenter
            size: 12
            text: root.share.trouble || (root.isLong ? qsTr("Nothing yet. Is it in the same network, and is LocalSend open there?") : qsTr("Open LocalSend on your phone or other computer"))
            width: parent.width
            wrapMode: Text.Wrap
        }
    }

    Flickable {
        anchors.fill: parent
        anchors.bottomMargin: below.height ? below.height + 8 : 0
        boundsBehavior: Flickable.StopAtBounds
        clip: true
        contentHeight: Math.max(height, grid.height)
        opacity: root.ready ? 1 : 0.35
        visible: root.devices.length > 0

        Grid {
            id: grid

            anchors.horizontalCenter: parent.horizontalCenter
            columns: Math.max(1, Math.min(root.devices.length, Math.floor(root.width / 124)))
            spacing: 4
            y: Math.max(0, (parent.height - height) / 2)

            Repeater {
                model: root.devices

                Item {
                    id: device

                    required property int index
                    required property var modelData
                    // The newest one.
                    readonly property var transfer: root.transfers.find(transfer => transfer.to === modelData.fingerprint) ?? null
                    readonly property string state: transfer?.state ?? ""
                    readonly property bool runs: state === "waits" || state === "moves"
                    readonly property bool hovered: mouse.containsMouse || drop.containsDrag
                    readonly property string more: runs && mouse.containsMouse ? qsTr("Click to cancel") : state === "moves" ? percent(transfer) : state === "done" ? qsTr("Sent") : state ? transfer.text : modelData.encrypted ? "" : qsTr("Not encrypted")

                    function act(): void {
                        if (runs)
                            Ui.call({
                                do: "sharecancel",
                                id: transfer.id
                            });
                        else if (root.ready)
                            root.picked(modelData.fingerprint);
                    }

                    Accessible.description: more || root.tip
                    Accessible.name: modelData.name
                    Accessible.onPressAction: act()
                    Accessible.role: Accessible.Button
                    activeFocusOnTab: true
                    height: 126
                    width: 120

                    Component.onCompleted: if (index === 0 && root.Window.window?.active)
                        forceActiveFocus()
                    Keys.onReturnPressed: act()
                    Keys.onSpacePressed: act()
                    Keys.onRightPressed: nextItemInFocusChain(!Theme.rtl).forceActiveFocus()
                    Keys.onLeftPressed: nextItemInFocusChain(Theme.rtl).forceActiveFocus()

                    DropArea {
                        id: drop

                        anchors.fill: parent
                        enabled: root.ready && !device.runs

                        onDropped: event => {
                            const paths = event.hasUrls ? event.urls.map(url => Ui.localPath(url)).filter(path => path) : [];
                            const text = paths.length ? "" : event.hasUrls ? event.urls[0].toString() : event.hasText ? event.text : "";
                            if (!paths.length && !text)
                                return;
                            event.accept(Qt.CopyAction);
                            Ui.call({
                                do: "sharesend",
                                to: device.modelData.fingerprint,
                                paths: paths,
                                text: text
                            });
                        }
                    }
                    Rectangle {
                        id: face

                        readonly property color tone: device.state === "done" ? Theme.image : device.state === "failed" ? Theme.file : device.state === "pin" ? Theme.code : Theme.link

                        anchors.horizontalCenter: parent.horizontalCenter
                        color: tone
                        height: 64
                        radius: Theme.round(32)
                        scale: mouse.pressed ? 0.94 : device.hovered ? 1.07 : 1
                        width: 64
                        y: 8

                        Behavior on color {
                            ColorAnimation {
                                duration: Theme.time(200)
                            }
                        }
                        Behavior on scale {
                            NumberAnimation {
                                duration: Theme.time(220)
                                easing.bezierCurve: Theme.highlightCurve
                            }
                        }

                        Icon {
                            anchors.centerIn: parent
                            color: Theme.inkOn(face.tone)
                            path: device.state === "failed" ? "M13 8A5 5 0 1 1 11.300 4.300M11.500 1.500v3h-3" : device.state === "pin" ? "M4 7h8v6.500H4zM5.500 7V5a2.500 2.500 0 0 1 5 0v2" : device.modelData.kind === "mobile" ? "M4.500 1.500h7v13h-7zM7 12.500h2" : "M3 3.500h10v7H3zM1.500 13h13"
                            size: 26
                            stroke: 1.3
                            visible: device.state !== "done"
                        }
                        Tick {
                            id: tick

                            anchors.centerIn: parent
                            scale: 1.6
                            shown: device.state === "done" ? 1 : 0

                            transform: Flip {
                                item: tick
                            }

                            Behavior on shown {
                                NumberAnimation {
                                    duration: Theme.time(300)
                                }
                            }
                        }
                    }
                    Rectangle {
                        anchors.centerIn: face
                        border.color: Theme.strong
                        border.width: 2
                        color: "transparent"
                        height: 76
                        radius: Theme.round(38)
                        visible: device.activeFocus && !device.runs
                        width: 76
                    }
                    Ring {
                        anchors.centerIn: face
                        height: 78
                        part: device.state === "moves" ? device.transfer.part : -1
                        visible: device.runs
                        width: 78
                    }
                    Label {
                        height: 18
                        horizontalAlignment: Text.AlignHCenter
                        size: 12
                        text: device.modelData.name
                        weight: 600
                        width: parent.width
                        y: 82
                    }
                    Label {
                        color: Theme.second
                        horizontalAlignment: Text.AlignHCenter
                        maximumLineCount: 2
                        size: 11
                        text: device.more
                        verticalAlignment: Text.AlignTop
                        width: parent.width
                        wrapMode: Text.Wrap
                        y: 99
                    }
                    MouseArea {
                        id: mouse

                        anchors.fill: parent
                        cursorShape: root.ready || device.runs ? Qt.PointingHandCursor : Qt.ArrowCursor
                        hoverEnabled: true

                        onClicked: device.act()
                    }
                }
            }
        }
    }

    Column {
        id: below

        anchors.horizontalCenter: parent.horizontalCenter
        spacing: 8
        width: Math.min(parent.width - 16, 400)
        y: parent.height - height

        // How much was sent, how fast, and how long the rest takes
        Rectangle {
            color: Theme.over(0.08)
            height: rows.height + 16
            radius: Theme.round(16)
            visible: root.moving.length > 0
            width: parent.width

            Column {
                id: rows

                width: parent.width - 32
                x: 16
                y: 8

                Repeater {
                    model: root.moving

                    Progress {
                        required property var modelData

                        name: root.moving.length > 1 ? modelData.with : ""
                        transfer: modelData
                        width: rows.width
                    }
                }
            }
        }
        // The PIN that is set on the other device
        Rectangle {
            id: pin

            function send(): void {
                if (typed.text && root.locked)
                    Ui.call({
                        do: "sharepin",
                        id: root.locked.id,
                        pin: typed.text
                    });
                typed.clear();
            }

            color: Theme.over(0.08)
            height: 48
            radius: Theme.round(16)
            visible: root.locked !== null
            width: parent.width

            onVisibleChanged: if (visible)
                typed.forceActiveFocus()

            Label {
                height: parent.height
                text: qsTr("PIN of %1").arg(root.locked?.with ?? "")
                width: parent.width - 220
                x: 16
            }
            Rectangle {
                border.color: Theme.focus
                border.width: typed.activeFocus ? 2 : 0
                color: Theme.well
                height: 30
                radius: Theme.round(15)
                width: 110
                x: parent.width - 200
                y: 9

                Input {
                    id: typed

                    Accessible.name: qsTr("PIN")
                    clip: true
                    color: Theme.main
                    font.family: Theme.sans
                    font.pixelSize: Theme.px(13)
                    height: parent.height
                    maximumLength: 30
                    width: parent.width - 24
                    x: 12

                    transform: Flip {
                        item: typed
                    }

                    onAccepted: pin.send()
                }
            }
            Button {
                strong: true
                text: qsTr("Send")
                width: 72
                x: parent.width - 82
                y: 10

                onClicked: pin.send()
            }
        }
    }
}
