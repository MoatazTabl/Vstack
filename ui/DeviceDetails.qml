import QtQuick
import Vstack

// What is shown under a device that is opened: why it is as fast as it is, a speed test for drives, and the rest.
Column {
    id: root

    property var device
    property bool more: !device?.diagnosis && !device?.eject
    readonly property var diagnosis: device?.diagnosis ?? null
    readonly property var test: device?.eject && Ui.driveTest.id === device.eject ? Ui.driveTest : null
    readonly property bool running: ["write", "read"].includes(Ui.driveTest.phase)
    readonly property bool known: ["usb", "pci", "storage", "memory", "display"].includes(device?.kind)

    signal lookUp(string site)

    spacing: 8
    bottomPadding: 10

    component Line: Label {
        width: parent.width
        height: contentHeight
        elide: Text.ElideNone
        wrapMode: Text.Wrap
        size: 11
        color: Theme.second
    }

    Line {
        visible: !!root.diagnosis
        size: 13
        weight: 700
        color: root.diagnosis?.good ? Theme.imageInk : Theme.codeInk
        text: root.diagnosis?.verdict ?? ""
    }
    // From the device to the computer, each with a bar as long as it is fast.
    Column {
        width: parent.width
        spacing: 3
        Repeater {
            model: root.diagnosis?.chain ?? []
            delegate: Item {
                id: step
                required property var modelData
                readonly property real fastest: Math.max(1, ...(root.diagnosis?.chain ?? []).map(entry => entry.mbps))
                width: parent.width
                height: 18

                Label {
                    width: 90
                    height: parent.height
                    size: 11
                    color: Theme.second
                    text: step.modelData.label
                }
                Label {
                    x: 94
                    width: 66
                    height: parent.height
                    size: 11
                    weight: 700
                    text: step.modelData.value
                }
                Rectangle {
                    x: 164
                    y: 6
                    width: 120
                    height: 6
                    radius: 3
                    color: Theme.over(0.14)
                    Rectangle {
                        width: Math.max(3, parent.width * step.modelData.mbps / step.fastest)
                        height: parent.height
                        radius: 3
                        color: step.modelData.mbps < (root.diagnosis?.chain[0].mbps ?? 0) ? Theme.codeInk : Theme.linkInk
                    }
                }
                Label {
                    x: 294
                    width: Math.max(0, parent.width - x)
                    height: parent.height
                    size: 11
                    color: Theme.second
                    text: step.modelData.detail
                }
            }
        }
    }
    Line {
        visible: (root.diagnosis?.ceiling ?? 0) >= 1
        text: qsTr("This link carries at most about %1 MB/s of files.").arg(root.diagnosis?.ceiling ?? 0)
    }
    Repeater {
        model: root.diagnosis?.checks ?? []
        delegate: Line {
            required property var modelData
            color: modelData.bad ? Theme.codeInk : Theme.second
            text: modelData.label + ": " + modelData.value
        }
    }

    // The speed that the drive really has.
    Column {
        width: parent.width
        spacing: 6
        visible: !!root.device?.eject

        Line {
            size: 13
            weight: 700
            color: Theme.main
            text: qsTr("Speed test")
        }
        Line {
            text: qsTr("Writes a temporary file, reads it back and deletes it. The full test writes up to 32 GB, enough to fill most write caches. Keep this page open.")
        }
        Flow {
            width: parent.width
            spacing: 4
            Button {
                width: 120
                visible: !root.running
                text: qsTr("Test 1 GB")
                onClicked: Ui.call({do: "drivetest", id: root.device.eject, full: false})
            }
            Button {
                width: 120
                visible: !root.running
                text: qsTr("Full test")
                onClicked: Ui.call({do: "drivetest", id: root.device.eject, full: true})
            }
            Button {
                width: 90
                visible: root.running
                text: qsTr("Stop")
                onClicked: Ui.call({do: "driveteststop"})
            }
        }
        Line {
            visible: !!root.test && root.running
            color: Theme.main
            text: !root.test ? "" : (root.test.phase === "write" ? qsTr("Writing") : qsTr("Reading"))
                + " · " + (root.test.done / 1e9).toFixed(1) + " / " + (root.test.total / 1e9).toFixed(1) + " GB · "
                + ((root.test.phase === "write" ? root.test.write : root.test.read).slice(-1)[0] ?? 0) + " MB/s"
        }
        Repeater {
            model: [[qsTr("Writing"), root.test?.write ?? [], Theme.linkInk], [qsTr("Reading"), root.test?.read ?? [], Theme.imageInk]]
            // The speed from the first gigabyte to the last: a full cache is a step down.
            delegate: Column {
                id: graph
                required property var modelData
                readonly property var speeds: modelData[1]
                readonly property real peak: Math.max(1, ...speeds)
                width: parent.width
                visible: speeds.length > 0
                spacing: 2

                Label {
                    height: 16
                    width: parent.width
                    size: 11
                    color: Theme.second
                    text: graph.modelData[0] + " · " + qsTr("up to %1 MB/s").arg(graph.peak)
                }
                Row {
                    height: 44
                    Repeater {
                        model: graph.speeds
                        delegate: Item {
                            required property var modelData
                            width: Math.min(8, graph.width / Math.max(1, graph.speeds.length))
                            height: 44
                            Rectangle {
                                anchors.bottom: parent.bottom
                                width: Math.max(1, parent.width - 1)
                                height: Math.max(1, 44 * modelData / graph.peak)
                                color: graph.modelData[2]
                            }
                        }
                    }
                }
            }
        }
        Repeater {
            model: root.test?.findings ?? []
            delegate: Line {
                required property string modelData
                size: 12
                weight: 600
                color: Theme.main
                text: modelData
            }
        }
    }

    Button {
        width: 90
        visible: !!root.diagnosis || !!root.device?.eject
        text: root.more ? qsTr("Less") : qsTr("More")
        onClicked: root.more = !root.more
    }
    Column {
        width: parent.width
        spacing: 6
        visible: root.more

        Line {
            wrapMode: Text.WrapAnywhere
            text: !root.device ? "" : [
                [qsTr("Name"), root.device.alias ? root.device.name : ""],
                [qsTr("Connection"), root.device.connection],
                [qsTr("Upstream"), root.device.upstream],
                [qsTr("Current rate"), root.device.current],
                [qsTr("Rated maximum"), root.device.maximum]
            ].concat(root.device.facts ?? [], [[qsTr("Details"), root.device.details]])
                .filter(pair => !!pair[1]).map(pair => pair[0] + ": " + pair[1]).join("\n")
        }
        Flow {
            width: parent.width
            spacing: 4
            visible: root.known
            Repeater {
                model: [
                    ["Google", "https://www.google.com/search?q="],
                    ["DuckDuckGo", "https://duckduckgo.com/?q="],
                    ["Bing", "https://www.bing.com/search?q="]
                ].concat(["usb", "pci"].includes(root.device?.kind) && /^[0-9a-f]{4}:[0-9a-f]{4}$/i.test(root.device?.id)
                    ? [[qsTr("Device ID"), "id"]] : [])
                delegate: Button {
                    required property var modelData
                    width: modelData[0].length * 7 + 30
                    text: modelData[0]
                    onClicked: root.lookUp(modelData[1])
                }
            }
        }
        Search {
            width: Math.min(260, parent.width)
            hint: qsTr("Give it a name, then press Enter")
            Component.onCompleted: text = root.device?.alias ?? ""
            onAccepted: Ui.call({do: "devicename", key: root.device.key, name: text})
        }
    }
}
