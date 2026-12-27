import QtQuick
import Vstack

// What the computer does now, and the programs that do it. See crates/monitor.
Item {
    id: root

    property bool monitors
    readonly property var now: Ui.monitor
    readonly property var rows: now.rows ?? []
    readonly property var one: now.chosen
    // The last looks, for the small graphs.
    property var past: []
    property int lastSample: -1
    readonly property real mostDisk: past.reduce((most, look) => Math.max(most, look.disk[0], look.disk[1]), 1000000)
    // What is explained below the tiles, or nothing.
    property string open
    readonly property var tiles: {
        const {processor, memory, disks, cards, battery} = now;
        if (!processor)
            return [];
        // The one of the system comes first.
        const disk = disks.find(({place}) => place === "/" || place.startsWith("C:")) ?? disks[0];
        const card = cards.find(({used}) => used !== null) ?? cards[0];
        const tiles = [
            {
                id: "processor",
                name: qsTr("Processor"),
                value: processor.text,
                more: [processor.speed, processor.heat].filter(text => text).join(" · "),
                colors: [Theme.code]
            },
            {
                id: "memory",
                name: qsTr("Memory"),
                value: memory.text,
                more: qsTr("%1 of %2").arg(memory.parts[0][1]).arg(memory.all),
                colors: [Theme.link]
            }
        ];
        if (disk)
            tiles.push({
                id: "disks",
                name: disks.length > 1 ? qsTr("Disks") : qsTr("Disk"),
                value: Math.round(disk.used * 100) + "%",
                more: disk.text,
                colors: [Theme.image, Theme.file]
            });
        if (card)
            tiles.push({
                id: "cards",
                name: qsTr("Graphics"),
                value: card.asleep ? qsTr("Asleep") : card.text ?? "–",
                more: [card.heat, card.memory].filter(text => text).join(" · ") || card.name,
                colors: [Theme.file]
            });
        if (battery)
            tiles.push({
                id: "battery",
                name: qsTr("Battery"),
                value: battery.text,
                more: [qsTr(battery.state ?? ""), battery.watts].filter(text => text).join(" · "),
                colors: [Theme.image]
            });
        return tiles;
    }

    // What the list shows
    property string mode: "apps"
    property string sort: "processor"
    property bool reversed: false
    property var closed: []
    property string chosen
    property bool perCore: false
    property bool paused: false
    property int every: 2000
    // Keeps the chosen row where it can be seen.
    property bool follows: false
    // What the details ask or offer: "force", "signals" or nothing.
    property string asks
    // Only known of whole apps
    readonly property bool showsNetwork: mode === "apps" && (now.hasNetwork ?? false)
    readonly property bool isMac: Qt.platform.os === "osx"
    readonly property var signals: [["HUP", 1], ["INT", 2], ["QUIT", 3], ["TERM", 15], ["STOP", isMac ? 17 : 19], ["CONT", isMac ? 19 : 18], ["USR1", isMac ? 30 : 10], ["USR2", isMac ? 31 : 12]]

    function look(): void {
        if (monitors)
            Ui.call({
                do: "view",
                mode: mode,
                sort: sort,
                reversed: reversed,
                search: search.text,
                closed: closed,
                chosen: chosen || null,
                per_core: perCore,
                paused: paused,
                every: every
            });
    }
    function choose(key: string): void {
        chosen = key;
        follows = false;
        asks = "";
        Ui.trouble = "";
        look();
    }
    function inspect(id: string): void {
        mode = "apps";
        paused = false;
        search.text = "";
        choose("app:" + id);
        follows = true;
        list.forceActiveFocus();
    }
    function act(what: var, programs: var): void {
        Ui.trouble = "";
        asks = "";
        Ui.call({
            do: "act",
            what: what,
            programs: programs
        });
    }
    function step(by: int): void {
        const index = rows.findIndex(({key}) => key === chosen);
        const next = rows[Math.max(0, Math.min(rows.length - 1, index + by))];
        if (next) {
            choose(next.key);
            list.positionViewAtIndex(rows.indexOf(next), ListView.Contain);
            list.place = list.contentY;
        }
    }

    onMonitorsChanged: {
        past = [];
        lastSample = -1;
        paused = false;
        Ui.monitor = {};
        Ui.trouble = "";
        look();
    }

    Connections {
        function onMonitorChanged(): void {
            const {processor, memory, disks, cards, battery} = Ui.monitor;
            if (!processor || Ui.monitor.sample === root.lastSample)
                return;
            root.lastSample = Ui.monitor.sample;
            const sum = index => disks.reduce((sum, disk) => sum + disk.bytes[index], 0);
            root.past = root.past.concat([
                {
                    processor: [processor.used],
                    memory: [memory.used],
                    disk: [sum(0), sum(1)],
                    cards: [(cards.find(({used}) => used !== null)?.used ?? 0) / 100],
                    battery: [battery?.used ?? 0]
                }
            ]).slice(-60);
        }

        target: Ui
    }

    Row {
        id: tileRow

        spacing: 8

        Repeater {
            model: root.tiles.length

            Pill {
                id: tile

                required property int index
                readonly property var about: root.tiles[index] ?? ({colors: []})
                readonly property bool isOpen: root.open === about.id

                Accessible.checked: isOpen
                Accessible.name: `${about.name}, ${about.value}`
                activeFocusOnTab: true
                back: Theme.over(isOpen ? 0.14 : 0.06)
                border.color: Theme.focus
                border.width: activeFocus ? 2 : 0
                height: 98
                radius: Theme.round(18)
                width: (root.width + tileRow.spacing) / root.tiles.length - tileRow.spacing

                Keys.onReturnPressed: clicked()
                Keys.onSpacePressed: clicked()
                onClicked: root.open = isOpen ? "" : about.id

                Label {
                    color: Theme.second
                    height: 15
                    size: 12
                    text: tile.about.name ?? ""
                    width: parent.width - 24
                    x: 12
                    y: 9
                }
                Label {
                    height: 22
                    size: 18
                    text: tile.about.value ?? ""
                    weight: 600
                    width: parent.width - 24
                    x: 12
                    y: 25
                }
                Bars {
                    colors: tile.about.colors
                    height: 20
                    values: tile.about.id === "disks" ? root.past.map(({disk}) => disk.map(bytes => bytes / root.mostDisk)) : root.past.map(look => look[tile.about.id] ?? [0])
                    width: parent.width - 24
                    x: 12
                    y: 51
                }
                Label {
                    color: Theme.second
                    height: 14
                    size: 11
                    text: tile.about.more ?? ""
                    width: parent.width - 20
                    x: 12
                    y: 77
                }
            }
        }
    }

    // A name with what it is, one below the other
    component Fact: Item {
        id: fact

        property string name
        property string value

        height: 34
        visible: value !== ""
        width: 96

        Label {
            color: Theme.second
            height: 14
            size: 11
            text: fact.name
            width: parent.width
        }
        Label {
            height: 17
            size: 12
            text: fact.value
            weight: 600
            width: parent.width - 6
            y: 15
        }
    }
    // More about one of the tiles
    Card {
        id: more

        clip: true
        height: 118
        visible: root.open !== "" && !!root.now.processor
        width: parent.width
        x: 0
        y: 106

        Item {
            anchors.fill: parent
            visible: root.open === "processor"

            Label {
                color: Theme.second
                height: 16
                size: 12
                text: [root.now.processor?.name, root.now.processor?.physical ? qsTr("%n cores", "", root.now.processor.physical) : ""].filter(text => text).join(" · ")
                width: 400
                x: 16
                y: 10
            }
            Button {
                Accessible.checked: root.perCore
                strong: root.perCore
                text: qsTr("Percent of one core")
                width: 140
                x: parent.width - width - 14
                y: 8

                onClicked: {
                    root.perCore = !root.perCore;
                    root.look();
                }
            }
            Row {
                id: cores

                readonly property var all: root.now.processor?.cores ?? []

                height: 32
                spacing: 4
                x: 16
                y: 40

                Repeater {
                    model: cores.all.length

                    Rectangle {
                        required property int index

                        Accessible.name: qsTr("Core %1").arg(index + 1) + ` ${Math.round((cores.all[index] ?? 0) * 100)}%`
                        Accessible.role: Accessible.StaticText
                        color: Theme.well
                        height: 32
                        radius: Theme.round(3)
                        width: Math.min(40, (root.width - 32 + cores.spacing) / cores.all.length - cores.spacing)

                        Rectangle {
                            anchors.bottom: parent.bottom
                            color: Theme.code
                            height: parent.height * Math.min(1, cores.all[parent.index] ?? 0)
                            radius: Theme.round(3)
                            width: parent.width
                        }
                    }
                }
            }
            Row {
                x: 16
                y: 79

                Fact {
                    name: qsTr("Fastest core")
                    value: root.now.processor?.speed ?? ""
                }
                Fact {
                    name: qsTr("Temperature")
                    value: root.now.processor?.heat ?? ""
                }
                Fact {
                    name: qsTr("Power")
                    value: root.now.processor?.watts ?? ""
                }
                Fact {
                    name: qsTr("Load, 1, 5 and 15 min")
                    value: root.now.processor?.load ?? ""
                    width: 150
                }
                Fact {
                    name: qsTr("Running for")
                    value: root.now.processor?.uptime ?? ""
                    width: 120
                }
            }
        }
        Column {
            visible: root.open === "memory"
            width: parent.width
            y: 8

            Repeater {
                model: (root.now.memory?.parts ?? []).concat(root.now.memory?.swap ? [root.now.memory.swap] : []).filter(part => part[1])

                Item {
                    id: part

                    required property var modelData

                    height: 20
                    width: parent.width

                    Label {
                        color: Theme.second
                        height: 20
                        size: 12
                        text: part.modelData[0]
                        x: 16
                    }
                    Rectangle {
                        color: Theme.well
                        height: 8
                        radius: Theme.round(4)
                        width: parent.width - 270
                        x: 100
                        y: 6

                        Rectangle {
                            color: Theme.link
                            height: 8
                            radius: Theme.round(4)
                            width: parent.width * Math.min(1, part.modelData[2])
                        }
                    }
                    Label {
                        height: 20
                        horizontalAlignment: Theme.end
                        size: 12
                        text: part.modelData[1]
                        width: 140
                        x: parent.width - 156
                    }
                }
            }
        }
        ListView {
            anchors.bottomMargin: 6
            anchors.fill: parent
            anchors.topMargin: 6
            boundsBehavior: Flickable.StopAtBounds
            clip: true
            model: root.now.disks?.length ?? 0
            visible: root.open === "disks"

            delegate: Item {
                id: disk

                required property int index
                readonly property var about: root.now.disks?.[index] ?? ({})

                height: 36
                width: ListView.view.width

                Label {
                    height: 18
                    size: 12
                    text: disk.about.place ?? ""
                    weight: 600
                    width: 190
                    x: 16
                }
                Label {
                    color: Theme.second
                    height: 14
                    size: 11
                    text: [disk.about.name, disk.about.kind].filter(text => text).join(" · ")
                    width: 190
                    x: 16
                    y: 17
                }
                Rectangle {
                    color: Theme.well
                    height: 8
                    radius: Theme.round(4)
                    width: 150
                    x: 214
                    y: 6

                    Rectangle {
                        color: disk.about.used > 0.9 ? Theme.file : Theme.image
                        height: 8
                        radius: Theme.round(4)
                        width: parent.width * (disk.about.used ?? 0)
                    }
                }
                Label {
                    color: Theme.second
                    height: 14
                    size: 11
                    text: disk.about.text ?? ""
                    width: 190
                    x: 214
                    y: 17
                }
                Label {
                    height: 36
                    horizontalAlignment: Theme.end
                    size: 12
                    text: qsTr("Read %1").arg(disk.about.read ?? "") + "   " + qsTr("Write %1").arg(disk.about.written ?? "")
                    width: parent.width - 420
                    x: 404
                }
            }
        }
        ListView {
            anchors.bottomMargin: 6
            anchors.fill: parent
            anchors.topMargin: 10
            boundsBehavior: Flickable.StopAtBounds
            clip: true
            model: root.now.cards?.length ?? 0
            visible: root.open === "cards"

            delegate: Item {
                id: card

                required property int index
                readonly property var about: root.now.cards?.[index] ?? ({})

                height: 54
                width: ListView.view.width

                Label {
                    height: 16
                    size: 12
                    text: (card.about.name ?? "") + (card.about.asleep ? " · " + qsTr("Asleep to save power") : card.about.partly ? " · " + qsTr("Only what your programs use") : "")
                    weight: 600
                    width: parent.width - 32
                    x: 16
                }
                Row {
                    x: 16
                    y: 18

                    Fact {
                        name: qsTr("Used")
                        value: card.about.text ?? ""
                    }
                    Fact {
                        name: qsTr("Memory")
                        value: card.about.memory ?? ""
                        width: 150
                    }
                    Fact {
                        name: qsTr("Temperature")
                        value: card.about.heat ?? ""
                    }
                    Fact {
                        name: qsTr("Power")
                        value: card.about.watts ?? ""
                    }
                    Fact {
                        name: qsTr("Speed")
                        value: card.about.speed ?? ""
                    }
                }
            }
        }
        Row {
            visible: root.open === "battery"
            x: 16
            y: 40

            Fact {
                name: qsTr("Charge")
                value: root.now.battery?.text ?? ""
            }
            Fact {
                name: qsTr("State")
                value: qsTr(root.now.battery?.state ?? "")
                width: 110
            }
            Fact {
                name: qsTr("Power")
                value: root.now.battery?.watts ?? ""
            }
            Fact {
                name: qsTr("Time left")
                value: root.now.battery?.time ?? ""
                width: 120
            }
            Fact {
                name: qsTr("Of its first capacity")
                value: root.now.battery?.health ?? ""
                width: 140
            }
        }
    }

    Item {
        id: tools

        height: 28
        width: parent.width
        y: more.visible ? 232 : 106

        Row {
            spacing: 6

            Repeater {
                model: [["apps", qsTr("Apps")], ["programs", qsTr("Programs")], ["tree", qsTr("Tree")]]

                Button {
                    required property var modelData

                    Accessible.checked: strong
                    Accessible.role: Accessible.PageTab
                    strong: root.mode === modelData[0]
                    text: modelData[1]
                    width: 80

                    onClicked: {
                        root.mode = modelData[0];
                        if (root.sort === "network")
                            root.sort = "processor";
                        list.place = 0;
                        root.choose("");
                    }
                }
            }
        }
        Row {
            anchors.right: parent.right
            spacing: 6

            Search {
                id: search

                hint: root.now.count ? qsTr("Search %n programs", "", root.now.count) : qsTr("Search")
                width: 170

                onTextChanged: {
                    list.place = 0;
                    root.look();
                }
            }
            Button {
                Accessible.name: qsTr("Look every %1").arg(text)
                text: root.every / 1000 + " s"
                width: 50

                onClicked: {
                    root.every = ({1000: 2000, 2000: 5000, 5000: 10000})[root.every] ?? 1000;
                    root.look();
                }
            }
            Button {
                strong: root.paused
                text: root.paused ? qsTr("Resume") : qsTr("Pause")
                width: 72

                onClicked: {
                    root.paused = !root.paused;
                    root.look();
                }
            }
        }
    }

    component Numbers: Row {
        id: numbers

        property var row: ({})

        anchors.right: parent.right
        anchors.rightMargin: 16

        Repeater {
            model: root.showsNetwork ? ["processor", "memory", "disk", "network"] : ["processor", "memory", "disk"]

            Label {
                required property string modelData

                color: root.sort === modelData ? Theme.main : Theme.second
                height: 32
                horizontalAlignment: Theme.end
                size: 12
                text: numbers.row[modelData] ?? ""
                width: 84
            }
        }
    }
    Card {
        id: programs

        clip: true
        height: parent.height - y - (details.visible ? details.height + 8 : 0)
        width: parent.width
        x: 0
        y: tools.y + 36

        SortHead {
            leads: true
            name: "name"
            reversed: root.reversed
            sort: root.sort
            text: root.mode === "apps" ? qsTr("App") : qsTr("Program")
            width: 120
            x: 16
            y: 6

            onPicked: (sort, reversed) => heads.pick(sort, reversed)
        }
        Row {
            id: heads

            function pick(sort: string, reversed: bool): void {
                root.sort = sort;
                root.reversed = reversed;
                list.place = 0;
                root.look();
            }

            anchors.right: parent.right
            anchors.rightMargin: 16
            y: 6

            Repeater {
                model: root.showsNetwork ? [["processor", qsTr("Processor")], ["memory", qsTr("Memory")], ["disk", qsTr("Disk")], ["network", qsTr("Network")]] : [["processor", qsTr("Processor")], ["memory", qsTr("Memory")], ["disk", qsTr("Disk")]]

                SortHead {
                    required property var modelData

                    name: modelData[0]
                    reversed: root.reversed
                    sort: root.sort
                    text: modelData[1]
                    width: 84

                    onPicked: (sort, reversed) => heads.pick(sort, reversed)
                }
            }
        }
        ListView {
            id: list

            // The rows change all the time, and that shouldn't take the user back to the first one.
            property real place: 0

            function stay(): void {
                const index = root.follows ? root.rows.findIndex(({key}) => key === root.chosen) : -1;
                if (index >= 0)
                    positionViewAtIndex(index, ListView.Center);
                else
                    contentY = Math.max(0, Math.min(place, contentHeight - height));
            }

            Accessible.name: qsTr("Programs")
            Accessible.role: Accessible.List
            activeFocusOnTab: true
            boundsBehavior: Flickable.StopAtBounds
            clip: true
            height: parent.height - y - 8
            model: root.rows.length
            width: parent.width - 12
            x: 6
            y: 32

            Keys.onDownPressed: root.step(1)
            Keys.onUpPressed: root.step(-1)
            onContentHeightChanged: stay()
            onMovementEnded: place = contentY

            Connections {
                function onRowsChanged(): void {
                    if (root.follows)
                        list.stay();
                }

                target: root
            }

            delegate: Rectangle {
                id: row

                required property int index
                readonly property var about: root.rows[index] ?? ({})
                readonly property int inset: Math.min(about.depth ?? 0, 12) * 14 + (root.mode === "tree" ? 16 : 0)

                Accessible.name: `${about.name}, ${about.processor}, ${about.memory}`
                Accessible.role: Accessible.ListItem
                border.color: Theme.focus
                border.width: list.activeFocus && about.key === root.chosen ? 2 : 0
                color: about.key === root.chosen ? Theme.over(0.14) : mouse.containsMouse ? Theme.hover : "transparent"
                height: 32
                radius: Theme.round(10)
                width: ListView.view.width

                MouseArea {
                    id: mouse

                    anchors.fill: parent
                    hoverEnabled: true

                    onClicked: {
                        list.forceActiveFocus();
                        root.choose(row.about.key === root.chosen ? "" : row.about.key);
                    }
                }
                Pill {
                    Accessible.name: row.about.closed ? qsTr("Show those below") : qsTr("Hide those below")
                    height: 20
                    text: row.about.closed ? "+" : "−"
                    visible: row.about.more ?? false
                    width: 20
                    x: row.inset - 12
                    y: 6

                    onClicked: {
                        const id = Number(row.about.key);
                        root.closed = row.about.closed ? root.closed.filter(one => one !== id) : root.closed.concat([id]);
                        root.look();
                    }
                }
                Picture {
                    asynchronous: true
                    height: 20
                    source: row.about.icon ? "image://app/" + encodeURIComponent(row.about.icon) : ""
                    sourceSize: Qt.size(20, 20)
                    width: 20
                    x: 10 + row.inset
                    y: 6
                }
                Label {
                    height: 32
                    text: (row.about.name ?? "") + (row.about.count > 1 ? `  (${row.about.count})` : "")
                    weight: 500
                    width: row.width - x - numbers.width - 14
                    x: 38 + row.inset
                }
                Numbers {
                    id: numbers

                    anchors.rightMargin: 10
                    row: row.about
                }
            }
        }
        Label {
            anchors.centerIn: parent
            color: Theme.second
            text: root.now.processor ? qsTr("Nothing found") : qsTr("Measuring…")
            visible: root.rows.length === 0
        }
    }

    // The chosen app or program
    Card {
        id: details

        height: 116
        visible: !!root.one && root.chosen !== ""
        width: parent.width
        x: 0
        y: parent.height - height

        Label {
            height: 18
            text: root.one?.name ?? ""
            weight: 600
            width: 220
            x: 16
            y: 9
        }
        Pill {
            Accessible.name: qsTr("Close the details")
            height: 24
            width: 24
            x: parent.width - width - 10
            y: 7

            onClicked: root.choose("")

            Icon {
                anchors.centerIn: parent
                path: "M3 3l10 10M13 3 3 13"
                size: 10
                stroke: 2
            }
        }
        Label {
            color: Theme.second
            height: 16
            size: 11
            text: {
                const one = root.one;
                if (!one)
                    return "";
                const count = one.count > 1 ? qsTr("%1 programs, the first is %2").arg(one.count).arg(one.id) : qsTr("Number %1").arg(one.id);
                const network = one.network ? `${qsTr("Network")} ↓ ${one.network[0]} ↑ ${one.network[1]}` : "";
                return [count, one.user, qsTr(one.state ?? ""), qsTr("for %1").arg(one.time), qsTr("Read %1").arg(one.read), qsTr("Write %1").arg(one.written), network].filter(text => text).join(" · ");
            }
            width: parent.width - 32
            x: 16
            y: 29
        }
        Text {
            id: command

            color: Ui.trouble ? Theme.fileInk : Theme.hint
            elide: Text.ElideRight
            font.family: Ui.trouble ? Theme.sans : Theme.mono
            font.pixelSize: Ui.trouble ? Theme.px(11) : 11
            height: 16
            text: qsTr(Ui.trouble) || (root.one?.command ?? "").replace(/\s+/g, " ")
            textFormat: Text.PlainText
            verticalAlignment: Text.AlignVCenter
            width: parent.width - 32
            x: 16
            y: 49

            transform: Flip {
                item: command
            }
        }
        Row {
            spacing: 6
            visible: root.asks === ""
            x: 14
            y: 76

            Button {
                text: qsTr("Quit")
                width: 60

                onClicked: root.act("quit", root.one.first)
            }
            Button {
                text: qsTr("Force quit")
                width: 86

                onClicked: root.asks = "force"
            }
            Button {
                text: qsTr("Send a signal")
                visible: Qt.platform.os !== "windows"
                width: 104

                onClicked: root.asks = "signals"
            }
            Button {
                Accessible.checked: root.follows
                strong: root.follows
                text: qsTr("Follow")
                width: 68

                onClicked: {
                    root.follows = !root.follows;
                    list.stay();
                }
            }
            Label {
                color: Theme.second
                height: 28
                leftPadding: 10
                size: 12
                text: qsTr("Priority")
                visible: priority.isKnown
            }
            Button {
                Accessible.name: qsTr("Less important")
                text: "−"
                visible: priority.isKnown
                width: 30

                // The other way around, as systems count it.
                onClicked: root.act({
                    priority: Math.min(19, root.one.priority + 5)
                }, root.one.all)
            }
            Label {
                id: priority

                readonly property bool isKnown: typeof root.one?.priority === "number"

                height: 28
                horizontalAlignment: Text.AlignHCenter
                size: 12
                text: root.one?.priority ?? ""
                visible: isKnown
                width: 26
            }
            Button {
                Accessible.name: qsTr("More important")
                text: "+"
                visible: priority.isKnown
                width: 30

                onClicked: root.act({
                    priority: Math.max(-20, root.one.priority - 5)
                }, root.one.all)
            }
        }
        Row {
            spacing: 6
            visible: root.asks === "force"
            x: 14
            y: 76

            Button {
                strong: true
                text: qsTr("Really force quit")
                width: 130

                onClicked: root.act("force", root.one.all)
            }
            Button {
                text: qsTr("Cancel")
                width: 70

                onClicked: root.asks = ""
            }
            Label {
                color: Theme.second
                height: 28
                leftPadding: 6
                size: 12
                text: qsTr("What isn't saved there is lost")
            }
        }
        Row {
            spacing: 5
            visible: root.asks === "signals"
            x: 14
            y: 76

            Repeater {
                model: root.signals

                Button {
                    required property var modelData

                    text: modelData[0]
                    width: 60

                    onClicked: root.act({
                        signal: modelData[1]
                    }, root.one.all)
                }
            }
            Button {
                text: qsTr("Cancel")
                width: 66

                onClicked: root.asks = ""
            }
        }
    }
}
