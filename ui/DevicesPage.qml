import QtQuick
import Vstack

Item {
    id: root

    property bool active
    property bool scanning
    property bool exporting
    property string chosen: ""
    property string seen: ""
    // The sections that show all they have.
    property var unfolded: ({})

    readonly property var kinds: [
        ["usb", "USB", "M8 2v12m0-12L6 4m2-2 2 2M8 9l-4-2V5m4 7 4-3V7"],
        ["pci", "PCIe", "M3 4h10v8H3zM6 1v3m4-3v3M6 12v3m4-3v3M6 7h4v2H6z"],
        ["storage", qsTr("Storage"), "M3 3h10v10H3zM3 10h10m-7 1.5h.1"],
        ["memory", qsTr("Memory"), "M2 4h12v7H2zM5 6v3m3-3v3m3-3v3M5 11v2m3-2v2m3-2v2"],
        ["network", qsTr("Network"), "M8 5v3M3 11V8h10v3M6 2h4v3H6zM1 11h4v3H1zm10 0h4v3h-4z"],
        ["display", qsTr("Displays"), "M2 3h12v8H2zM8 11v3m-3 0h6"],
        ["audio", qsTr("Audio"), "M3 6h3l3-3v10l-3-3H3zm8 0q3 2 0 4"],
        ["bluetooth", "Bluetooth", "M8 1v14l4-4L4 5m0 6 8-6z"]
    ]
    readonly property var all: Ui.devices.rows ?? []
    readonly property bool testing: ["write", "read"].includes(Ui.driveTest.phase)
    readonly property var events: Ui.devices.events ?? []
    readonly property var found: all.filter(device => {
        const words = search.text.trim().toLowerCase().split(/\s+/).filter(Boolean);
        const fields = [device.alias, device.name, kind(device)[1], device.kind, device.connection, device.upstream, device.via, device.details, device.note, device.id]
            .concat((device.facts ?? []).map(fact => fact[1])).filter(Boolean).join(" ").toLowerCase();
        return words.every(word => {
            if (word.startsWith("bus:"))
                return [device.kind, kind(device)[1].toLowerCase(), (device.connection ?? "").split(" ")[0].toLowerCase()].includes(word.slice(4));
            if (word === "is:issue")
                return !!device.note;
            if (word === "is:slow" || word === "is:health" || word === "is:driver")
                return device.issue === word.slice(3);
            const speed = /^speed:([<>])([\d.]+)([mg])?$/.exec(word);
            if (speed) {
                const now = /^([\d.]+) (Mbps|Gbps)/.exec(device.current ?? "");
                const limit = Number(speed[2]) * (speed[3] === "g" ? 1000 : 1);
                const rate = now ? Number(now[1]) * (now[2] === "Gbps" ? 1000 : 1) : NaN;
                return speed[1] === "<" ? rate < limit : rate > limit;
            }
            return fields.includes(word);
        });
    })
    // What is wrong, to show at the top: how many, what to call them, and what a click searches for.
    readonly property var problems: [
        [all.filter(device => device.issue === "slow").length, qsTr("Slow links"), "is:slow"],
        [all.filter(device => device.issue === "health").length, qsTr("Failing parts"), "is:health"],
        [all.filter(device => device.issue === "driver").length, qsTr("Driver problems"), "is:driver"],
        [events.filter(event => event.what === "dropout").length, qsTr("Dropouts"), ""]
    ].filter(problem => problem[0] > 0)
    // What the page shows from top to bottom.
    readonly property var items: {
        if (Ui.devices.rows === undefined)
            return [{text: qsTr("Scanning devices…")}];
        const searching = search.text.trim() !== "";
        const rows = devices => devices.map(device => ({device: device}));
        const plugged = found.filter(device => device.plugged).sort((a, b) => title(a).localeCompare(title(b)));
        const attention = found.filter(device => !!device.note && !device.plugged);
        const order = device => kinds.findIndex(entry => entry[0] === device.kind);
        const inside = found.filter(device => !device.plugged && !device.note).sort((a, b) => order(a) - order(b));
        const list = Ui.devices.notice ? [{text: Ui.devices.notice}] : [];
        list.push({head: qsTr("Plugged in")}, ...rows(plugged));
        if (!plugged.length)
            list.push({text: qsTr("Nothing found")});
        if (attention.length)
            list.push({head: qsTr("Needs attention")}, ...rows(attention));
        if (inside.length) {
            list.push({head: qsTr("Inside the computer"), fold: "inside", count: inside.length});
            if (unfolded.inside || searching) {
                let last = "";
                for (const device of inside) {
                    if (device.kind !== last)
                        list.push({sub: kind(device)[1]});
                    last = device.kind;
                    list.push({device: device});
                }
            }
        }
        if (searching)
            return list;
        const free = Ui.devices.free ?? [];
        if (free.length) {
            list.push({head: qsTr("Free ports and slots"), fold: "free", count: free.length});
            if (unfolded.free) {
                list.push(...free.map(entry => ({text: entry[0] + ": " + entry[1]})));
                list.push({sub: qsTr("The system lists these. Some may not be wired to a socket.")});
            }
        }
        list.push({head: qsTr("Recent"), fold: "log", count: events.length}, {log: true});
        list.push(...events.slice(0, unfolded.log ? 100 : 5).map(event => ({text: when(event)})));
        return list;
    }

    function kind(device: var): var {
        return kinds.find(entry => entry[0] === device?.kind) ?? ["", qsTr("Device"), "M3 3h10v10H3z"];
    }

    function title(device: var): string {
        return device?.alias || device?.name || kind(device)[1];
    }

    function key(device: var): string {
        return JSON.stringify([device.kind, device.connection, device.upstream, device.name]);
    }

    function when(event: var): string {
        const text = event.what === "connected" ? qsTr("%1 connected").arg(event.name)
            : event.what === "disconnected" ? qsTr("%1 disconnected").arg(event.name)
            : event.what === "dropout" ? qsTr("%1 reconnected after a dropout").arg(event.name)
            : qsTr("%1 changed from %2 to %3").arg(event.name).arg(event.from).arg(event.to);
        return Qt.formatDateTime(new Date(event.at * 1000), "d MMM hh:mm") + "  ·  " + text;
    }

    function unfold(section: string): void {
        const next = Object.assign({}, unfolded);
        next[section] = !next[section];
        unfolded = next;
    }

    // Only the model and the numbers of vendor and device leave the computer, never a serial number.
    function lookUp(device: var, site: string): void {
        const ids = /^([0-9a-f]{4}):([0-9a-f]{4})$/i.exec(device.id ?? "");
        const words = encodeURIComponent([device.name, ids ? device.id : ""].filter(Boolean).join(" "));
        if (site === "id")
            Qt.openUrlExternally("https://devicehunt.com/view/type/" + device.kind + "/vendor/" + ids[1].toUpperCase() + "/device/" + ids[2].toUpperCase());
        else
            Qt.openUrlExternally(site + words);
    }

    function scan(): void {
        if (scanning)
            return;
        scanning = true;
        Ui.call({do: "devices", scan: true, displays: Ui.displays()});
    }

    // Look again as soon as something is plugged in or out. While a scan runs, the next tick asks once more.
    function watch(): void {
        const now = Ui.call({do: "devicesstamp"}) ?? "";
        if (now !== seen && !scanning) {
            seen = now;
            scan();
        }
    }

    function save(format: string): void {
        Ui.call({do: "devicesreport", format: format, report: {rows: all, events: events}});
        exporting = false;
    }

    onActiveChanged: {
        if (active) {
            seen = Ui.call({do: "devicesstamp"}) ?? "";
            scan();
        } else {
            Ui.call({do: "devices", scan: false});
            Ui.devices = {};
            Ui.driveTest = {};
            seen = "";
            chosen = "";
            unfolded = {};
            scanning = false;
            exporting = false;
        }
    }
    Connections {
        target: Ui
        function onDevicesScanned(): void {
            root.scanning = false;
        }
    }
    // For speeds and health. It rests while a device is open, so what is being typed there stays.
    Timer {
        interval: 15000
        repeat: true
        running: root.active && !root.chosen
        onTriggered: root.scan()
    }
    Timer {
        interval: 1000
        repeat: true
        running: root.active
        onTriggered: root.watch()
    }
    Shortcut {
        sequence: "F5"
        enabled: root.active && root.visible
        onActivated: root.scan()
    }
    Item {
        id: tools
        width: parent.width
        height: 28

        Rectangle {
            id: dot
            y: 11
            width: 6
            height: 6
            radius: 3
            color: root.scanning ? Theme.codeInk : Theme.imageInk
        }
        Label {
            anchors.left: dot.right
            anchors.leftMargin: 7
            height: parent.height
            size: 11
            color: Theme.second
            text: root.scanning ? qsTr("Scanning devices…") : Ui.devices.partial ? qsTr("Some device information is unavailable")
                : qsTr("Live")
        }
        Row {
            anchors.right: parent.right
            spacing: 4
            Search {
                id: search
                hint: qsTr("Search devices")
                width: Math.min(220, root.width - 240)
            }
            Button {
                text: qsTr("Export")
                width: 66
                enabled: root.all.length > 0
                onClicked: root.exporting = !root.exporting
            }
        }
    }
    Row {
        id: formats
        y: tools.height + 6
        anchors.right: parent.right
        visible: root.exporting
        height: visible ? 28 : 0
        spacing: 6
        Repeater {
            model: [["json", "JSON"], ["csv", "CSV"], ["markdown", "Markdown"]]
            delegate: Button {
                required property var modelData
                width: 86
                text: modelData[1]
                onClicked: root.save(modelData[0])
            }
        }
    }

    Row {
        id: summary
        y: formats.y + formats.height
        height: visible ? 28 : 0
        visible: root.problems.length > 0
        spacing: 6
        Repeater {
            model: root.problems
            delegate: Button {
                required property var modelData
                text: modelData[1] + " · " + modelData[0]
                strong: modelData[2] !== "" && search.text === modelData[2]
                width: implicitWidth > 60 ? implicitWidth : modelData[1].length * 7 + 40
                onClicked: {
                    if (modelData[2] === "")
                        root.unfold("log");
                    else
                        search.text = strong ? "" : modelData[2];
                }
            }
        }
    }

    Flickable {
        id: view
        y: summary.y + summary.height + 4
        width: parent.width
        height: Math.max(0, parent.height - y)
        contentWidth: width
        contentHeight: lines.height
        clip: true
        boundsBehavior: Flickable.StopAtBounds

        function reveal(item: Item): void {
            contentY = Math.max(item.y + item.height - height, Math.min(contentY, item.y));
        }

        Column {
            id: lines
            width: parent.width
            spacing: 2

            Repeater {
                model: root.items
                delegate: Rectangle {
                    id: line
                    required property var modelData
                    readonly property var device: modelData.device
                    readonly property bool fold: modelData.fold !== undefined
                    readonly property bool open: !!device && root.chosen === root.key(device)
                    readonly property bool ejecting: !!device?.eject && (Ui.devices.ejecting ?? []).includes(device.eject)
                    readonly property string place: !device ? "" : [
                        device.port ? qsTr("USB port %1").arg(device.port) : "",
                        device.via ? qsTr("via %1").arg(device.via) : ""
                    ].filter(Boolean).join(" · ")
                    width: lines.width
                    height: body.height + (modelData.head ? 14 : 0)
                    radius: Theme.round(8)
                    color: device ? Theme.over(open ? 0.14 : 0.06) : "transparent"
                    border.color: activeFocus ? Theme.focus : "transparent"
                    activeFocusOnTab: !!device || fold
                    Accessible.role: device || fold ? Accessible.Button : modelData.head ? Accessible.Heading : Accessible.StaticText
                    Accessible.name: device ? [root.title(device), place, device.current, device.note].filter(Boolean).join(", ")
                        : modelData.head ?? modelData.sub ?? modelData.text ?? ""

                    function press(): void {
                        if (fold)
                            root.unfold(modelData.fold);
                        else if (device)
                            root.chosen = open ? "" : root.key(device);
                    }
                    Keys.onReturnPressed: press()
                    Keys.onSpacePressed: press()
                    onActiveFocusChanged: if (activeFocus) view.reveal(line)

                    MouseArea {
                        anchors.fill: parent
                        onClicked: line.press()
                    }
                    Column {
                        id: body
                        anchors.bottom: parent.bottom
                        width: parent.width

                        Item {
                            visible: !line.device && !line.modelData.log
                            width: parent.width
                            height: visible ? Math.max(28, words.contentHeight + 8) : 0

                            Label {
                                id: words
                                x: line.modelData.sub ? 10 : 2
                                width: parent.width - 100
                                height: parent.height
                                elide: Text.ElideNone
                                wrapMode: Text.Wrap
                                size: line.modelData.head ? 14 : 11
                                weight: line.modelData.head ? 700 : 500
                                color: line.modelData.head ? Theme.main : Theme.second
                                text: line.modelData.head ?? line.modelData.sub ?? line.modelData.text ?? ""
                            }
                            Label {
                                anchors.right: parent.right
                                anchors.rightMargin: 10
                                visible: line.fold
                                height: parent.height
                                size: 11
                                color: Theme.second
                                text: (root.unfolded[line.modelData.fold] ? qsTr("Hide") : qsTr("Show")) + " · " + (line.modelData.count ?? 0)
                            }
                        }
                        Loader {
                            active: !!line.modelData.log
                            visible: active
                            sourceComponent: Row {
                                spacing: 6
                                bottomPadding: 4
                                Button {
                                    width: 210
                                    text: qsTr("Watch while Vstack runs")
                                    strong: !!Ui.devices.watching
                                    Accessible.checkable: true
                                    Accessible.checked: strong
                                    onClicked: Ui.call({do: "devicewatch", on: !strong})
                                }
                                Button {
                                    width: 90
                                    text: qsTr("Clear")
                                    enabled: root.events.length > 0
                                    onClicked: Ui.call({do: "devicesclear"})
                                }
                            }
                        }
                        Item {
                            visible: !!line.device
                            width: parent.width
                            height: visible ? 36 : 0

                            Icon {
                                x: 11
                                y: 11
                                size: 14
                                color: line.device?.note ? Theme.codeInk : Theme.linkInk
                                path: root.kind(line.device)[2]
                            }
                            Label {
                                x: 34
                                width: parent.width - x - rate.width - (where.visible ? where.width + 14 : 0) - 24 - eject.width
                                height: parent.height
                                weight: 600
                                text: line.device ? root.title(line.device) : ""
                            }
                            Label {
                                id: where
                                anchors.right: rate.left
                                anchors.rightMargin: 14
                                visible: text !== ""
                                width: Math.min(implicitWidth, line.width * 0.3)
                                height: parent.height
                                size: 11
                                color: Theme.second
                                text: line.place
                            }
                            Label {
                                id: rate
                                anchors.right: eject.left
                                anchors.rightMargin: 10
                                width: Math.min(implicitWidth, line.width * 0.3)
                                height: parent.height
                                size: 11
                                color: line.device?.note ? Theme.codeInk : Theme.second
                                text: line.device?.current || line.device?.details || ""
                            }
                            Button {
                                id: eject
                                anchors.right: parent.right
                                anchors.rightMargin: visible ? 4 : 0
                                y: 4
                                visible: !!line.device?.eject
                                width: visible ? 86 : 0
                                enabled: !line.ejecting && !(root.testing && Ui.driveTest.id === line.device?.eject)
                                text: line.ejecting ? qsTr("Ejecting…") : qsTr("Eject")
                                Accessible.name: text + " " + (line.device ? root.title(line.device) : "")
                                onClicked: Ui.call({do: "deviceeject", id: line.device.eject})
                            }
                        }
                        Label {
                            x: 34
                            width: parent.width - 44
                            visible: !!line.device?.note
                            height: visible ? contentHeight + 8 : 0
                            elide: Text.ElideNone
                            wrapMode: Text.Wrap
                            size: 11
                            color: Theme.codeInk
                            text: line.device?.note ?? ""
                        }
                        Loader {
                            x: 34
                            width: parent.width - 44
                            active: line.open
                            visible: active
                            sourceComponent: DeviceDetails {
                                device: line.device
                                onLookUp: site => root.lookUp(line.device, site)
                            }
                        }
                    }
                }
            }
        }
    }
}
