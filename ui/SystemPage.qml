import QtQuick
import Vstack

// What the computer does now, and the programs that do it. See crates/monitor.
Item {
    id: root

    property bool monitors
    property bool manages: false
    readonly property var now: Ui.monitor
    readonly property bool finding: lookup !== null
    readonly property bool showsPorts: finding ? lookup?.query?.port !== undefined : mode !== "tree"
    property var lookup: null
    property int request: 0
    readonly property bool current: (now.lookup?.number ?? 0) === (lookup?.number ?? 0)
    readonly property var rows: current ? now.rows ?? [] : []
    readonly property var one: current && now.chosen?.key === chosen ? now.chosen : null
    readonly property bool docked: width >= 620 && height - tools.y > 235
    readonly property bool compactTable: programs.width < 535
    readonly property int portWidth: compactTable ? 74 : 128
    readonly property int metricWidth: compactTable ? 66 : 84
    readonly property var metrics: {
        const columns = [["processor", compactTable ? qsTr("CPU") : qsTr("Processor")], ["memory", qsTr("Memory")]];
        if (!compactTable || sort === "disk")
            columns.push(["disk", qsTr("Disk")]);
        if (showsNetwork && (!compactTable || sort === "network"))
            columns.push(["network", qsTr("Network")]);
        return columns;
    }
    property string inspector: "overview"
    property var reviewed: null
    property var processPast: []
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
    // An action awaiting confirmation or a signal choice.
    property string asks
    // Only known of whole apps
    readonly property bool showsNetwork: !finding && mode === "apps" && (now.hasNetwork ?? false)
    readonly property bool isMac: Qt.platform.os === "osx"
    readonly property var signals: [["HUP", 1], ["INT", 2], ["QUIT", 3], ["TERM", 15], ["STOP", isMac ? 17 : 19], ["CONT", isMac ? 19 : 18], ["USR1", isMac ? 30 : 10], ["USR2", isMac ? 31 : 12]]

    function look(): void {
        if (monitors)
            Ui.call({
                do: "view",
                mode: mode,
                lookup: lookup,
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
        if (chosen !== key) {
            inspector = "overview";
            processPast = [];
        }
        chosen = key;
        follows = false;
        asks = "";
        reviewed = null;
        Ui.trouble = "";
        look();
    }
    function inspect(id: string): void {
        lookup = null;
        mode = "apps";
        paused = false;
        search.text = "";
        choose("app:" + id);
        follows = true;
        list.forceActiveFocus();
    }
    function find(query: var): void {
        lookup = {number: ++request, query: query};
        list.place = 0;
        choose("");
    }
    function act(what: var, programs: var): void {
        Ui.trouble = "";
        asks = "";
        reviewed = null;
        Ui.call({
            do: "act",
            what: what,
            programs: programs
        });
    }
    function showParent(id: int): void {
        lookup = null;
        mode = "programs";
        search.text = "pid:" + id;
        choose(String(id));
        inspector = "tree";
        follows = true;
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
        if (!monitors)
            manages = false;
        past = [];
        processPast = [];
        reviewed = null;
        inspector = "overview";
        lastSample = -1;
        paused = false;
        lookup = null;
        chosen = "";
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
            const selected = root.one;
            if (selected && !root.paused) {
                const latest = root.processPast[root.processPast.length - 1];
                const previous = latest?.started === selected.started ? root.processPast : [];
                root.processPast = previous.concat([{
                    started: selected.started,
                    cpu: selected.cpu / 100,
                    ram: selected.memory
                }]).slice(-60);
            }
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

        enabled: !root.manages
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

        enabled: !root.manages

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

        enabled: !root.manages
        height: 28
        width: parent.width
        y: more.visible ? 232 : 106

        Row {
            spacing: 6
            visible: !root.finding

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
            Button {
                text: qsTr("Manage")
                visible: !search.validPort
                width: 88
                onClicked: root.manages = true
            }
        }
        Row {
            anchors.right: parent.right
            spacing: 6
            visible: !root.finding

            Button {
                visible: search.validPort
                text: qsTr("Port %1").arg(search.port)
                width: 96
                onClicked: root.find({port: search.port})
            }
            Search {
                id: search

                readonly property var portMatch: /^(?:port:\s*)?([0-9]{1,5})$/i.exec(text.trim())
                readonly property int port: portMatch ? Number(portMatch[1]) : 0
                readonly property bool validPort: port > 0 && port <= 65535
                hint: root.now.count ? qsTr("Search %n programs", "", root.now.count) : qsTr("Search")
                width: validPort ? 138 : 170

                onAccepted: if (validPort) root.find({port: port})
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
        Row {
            anchors.right: parent.right
            spacing: 6
            visible: root.finding

            Button {
                text: qsTr("Refresh")
                enabled: root.current
                width: 80
                onClicked: if (root.lookup) root.find(root.lookup.query)
            }
            Button {
                text: qsTr("Back")
                width: 72
                onClicked: {
                    root.lookup = null;
                    root.choose("");
                }
            }
        }

        Label {
            visible: root.finding
            height: parent.height
            width: parent.width - 172
            color: Theme.second
            text: {
                if (!root.lookup)
                    return "";
                const query = root.lookup.query;
                const target = query.path ?? qsTr("Port %1").arg(query.port);
                return root.current && root.now.lookup?.partial ? qsTr("Some programs may be missing") + " · " + target : target;
            }
        }
    }

    component Numbers: Row {
        id: numbers

        property var row: ({})

        anchors.right: parent.right
        anchors.rightMargin: 16

        Label {
            height: 32
            horizontalAlignment: Theme.end
            size: 12
            text: numbers.row.ports ?? ""
            visible: root.showsPorts
            width: root.portWidth
        }
        Repeater {
            model: root.metrics

            Label {
                required property var modelData

                color: root.sort === modelData[0] ? Theme.main : Theme.second
                height: 32
                horizontalAlignment: Theme.end
                size: 12
                text: numbers.row[modelData[0]] ?? ""
                width: root.metricWidth
            }
        }
    }
    Card {
        id: programs

        enabled: !root.manages
        clip: true
        height: parent.height - y - (details.visible && !root.docked ? details.height + 8 : 0)
        width: parent.width - (details.visible && root.docked ? details.width + 8 : 0)
        x: 0
        y: tools.y + 36

        SortHead {
            leads: true
            name: "name"
            reversed: root.reversed
            sort: root.sort
            text: root.mode === "apps" && !root.finding ? qsTr("App") : qsTr("Program")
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

            Label {
                height: 20
                horizontalAlignment: Theme.end
                size: 12
                text: qsTr("Port")
                visible: root.showsPorts
                width: root.portWidth
            }
            Repeater {
                model: root.metrics

                SortHead {
                    required property var modelData

                    name: modelData[0]
                    reversed: root.reversed
                    sort: root.sort
                    text: modelData[1]
                    width: root.metricWidth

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
                readonly property int inset: Math.min(about.depth ?? 0, root.compactTable ? 4 : 12) * (root.compactTable ? 10 : 14) + (root.mode === "tree" && !root.finding ? 16 : 0)

                Accessible.name: [about.name, about.usage ? about.key : "", about.usage, about.ports, about.processor, about.memory].filter(Boolean).join(", ")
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
                    fillMode: Image.PreserveAspectFit
                    height: 24
                    source: "image://app/program/" + encodeURIComponent(row.about.icon ?? "")
                    sourceSize: Qt.size(32, 32)
                    width: 24
                    x: 10 + row.inset
                    y: 4
                }
                Label {
                    height: row.about.usage ? 17 : 32
                    text: (row.about.name ?? "") + (row.about.count > 1 ? `  (${row.about.count})` : "")
                    weight: 500
                    width: Math.max(0, row.width - x - numbers.width - 14)
                    x: 42 + row.inset
                }
                Label {
                    visible: !!row.about.usage
                    text: row.about.usage ?? ""
                    color: Theme.second
                    size: 10
                    height: 13
                    width: Math.max(0, row.width - x - numbers.width - 14)
                    x: 42 + row.inset
                    y: 17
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
            text: !root.current ? qsTr("Searching…") : root.now.lookup?.error || (root.now.processor ? qsTr("Nothing found") : qsTr("Measuring…"))
            visible: root.rows.length === 0
        }
    }

    DropArea {
        id: drop
        parent: root.parent
        anchors.fill: parent
        visible: root.monitors && !root.manages
        enabled: visible
        z: 1
        onEntered: drag => {
            drag.accepted = drag.hasUrls && drag.urls.length === 1 && !!Ui.localPath(drag.urls[0]);
        }
        onDropped: event => {
            if (!event.hasUrls || event.urls.length !== 1)
                return;
            const path = Ui.localPath(event.urls[0]);
            if (path) {
                event.accept(Qt.CopyAction);
                root.find({path: path});
            }
        }
        Rectangle {
            anchors.fill: parent
            visible: drop.containsDrag
            color: Theme.quiet
            border.color: Theme.focus
            border.width: 2
            radius: Theme.round(14)
            Label {
                anchors.centerIn: parent
                text: qsTr("Drop a file or folder here")
            }
        }
    }

    StartupPage {
        anchors.fill: parent
        active: root.monitors && root.manages
        visible: active
        z: 2
        onBack: root.manages = false
    }

    component ProcessMetric: Item {
        id: metric

        property string caption
        property string value
        property color ink
        property var samples: []

        height: 60

        Label {
            text: metric.caption
            size: 11
            color: Theme.second
            height: 15
            width: parent.width
        }
        Label {
            text: metric.value
            size: 17
            weight: 600
            y: 15
            height: 23
            width: parent.width
        }
        Bars {
            colors: [metric.ink]
            values: metric.samples
            thin: 1
            y: 40
            height: 16
            width: parent.width
        }
    }

    component ProcessLink: Pill {
        id: link

        property var info

        activeFocusOnTab: true
        Accessible.name: (info?.name ?? "") + " · " + (info?.id ?? "")
        back: Theme.over(0.06)
        border.color: Theme.focus
        border.width: activeFocus ? 2 : 0
        height: 42
        radius: Theme.round(6)

        onClicked: root.showParent(info.id)
        Keys.onReturnPressed: clicked()
        Keys.onSpacePressed: clicked()

        Label {
            text: (link.info?.name ?? "") + "  ·  " + (link.info?.id ?? "")
            width: parent.width - 16
            x: 8
            height: 20
            weight: 600
            size: 12
        }
        Label {
            text: link.info?.command ?? ""
            width: parent.width - 16
            x: 8
            y: 19
            height: 18
            size: 10
            isCode: true
            color: Theme.second
        }
    }

    component DetailLine: Label {
        size: 12
        height: 20
        color: Theme.second
    }

    component SelectableValue: TextEdit {
        readOnly: true
        selectByMouse: true
        activeFocusOnTab: true
        textFormat: TextEdit.PlainText
        wrapMode: TextEdit.WrapAnywhere
        color: Theme.main
        selectionColor: Theme.focus
        selectedTextColor: Theme.strongInk
        font.family: Theme.mono
        font.pixelSize: 11
        height: Math.max(18, contentHeight)
    }

    Card {
        id: details

        enabled: !root.manages
        clip: true
        visible: !!root.one
        width: root.docked ? Math.min(330, Math.round(parent.width * 0.45)) : parent.width
        height: root.docked ? parent.height - y : Math.min(238, Math.max(0, (parent.height - tools.y - 60) * 0.65))
        x: root.docked ? parent.width - width : 0
        y: root.docked ? tools.y + 36 : parent.height - height

        Picture {
            source: "image://app/program/" + encodeURIComponent(root.one?.icon ?? "")
            sourceSize: Qt.size(32, 32)
            fillMode: Image.PreserveAspectFit
            width: 28
            height: 28
            x: 12
            y: 10
        }
        Label {
            text: root.one?.name ?? ""
            weight: 600
            size: 15
            x: 48
            y: 8
            width: parent.width - 90
            height: 20
        }
        DetailLine {
            text: {
                const one = root.one;
                if (!one)
                    return "";
                const identity = one.count > 1 ? qsTr("%1 running programs").arg(one.count) : "PID " + one.id;
                const usage = root.rows.find(row => row.key === one.key)?.usage;
                return [identity, usage || qsTr(one.state ?? ""), one.user].filter(Boolean).join(" · ");
            }
            x: 48
            y: 27
            width: parent.width - 90
            height: 15
        }
        Pill {
            Accessible.name: qsTr("Close the details")
            activeFocusOnTab: true
            height: 24
            width: 24
            x: parent.width - width - 8
            y: 8

            onClicked: root.choose("")
            Keys.onReturnPressed: clicked()

            Icon {
                anchors.centerIn: parent
                path: "M3 3l10 10M13 3 3 13"
                size: 10
                stroke: 2
            }
        }
        Row {
            id: inspectorTabs

            x: 10
            y: 49
            spacing: 5
            width: parent.width - x * 2

            Repeater {
                model: [["overview", qsTr("Overview")], ["tree", qsTr("Tree")], ["actions", qsTr("Actions")]]

                Button {
                    required property var modelData

                    Accessible.role: Accessible.PageTab
                    Accessible.checked: strong
                    text: modelData[1]
                    width: (inspectorTabs.width - 2 * inspectorTabs.spacing) / 3
                    strong: root.inspector === modelData[0]

                    onClicked: {
                        root.inspector = modelData[0];
                        root.asks = "";
                        root.reviewed = null;
                    }
                }
            }
        }
        Flickable {
            id: inspectorBody

            anchors.fill: parent
            anchors.topMargin: 84
            anchors.bottomMargin: actionStatus.visible ? 36 : 8
            anchors.leftMargin: 12
            anchors.rightMargin: 12
            clip: true
            boundsBehavior: Flickable.StopAtBounds
            contentHeight: panels.height
            contentWidth: width

            Connections {
                target: root

                function onInspectorChanged(): void { inspectorBody.contentY = 0; }
                function onChosenChanged(): void { inspectorBody.contentY = 0; }
            }

            Column {
                id: panels

                width: parent.width
                spacing: 6

                Row {
                    width: parent.width
                    spacing: 12
                    visible: root.inspector === "overview"

                    ProcessMetric {
                        width: (parent.width - parent.spacing) / 2
                        caption: qsTr("Processor")
                        value: root.one?.cpuText ?? "–"
                        ink: Theme.code
                        samples: root.processPast.map(sample => [sample.cpu])
                    }
                    ProcessMetric {
                        width: (parent.width - parent.spacing) / 2
                        caption: qsTr("Memory")
                        value: root.one?.memoryText ?? "–"
                        ink: Theme.link
                        samples: {
                            const peak = root.processPast.reduce((max, sample) => Math.max(max, sample.ram), 1);
                            return root.processPast.map(sample => [sample.ram / peak]);
                        }
                    }
                }
                DetailLine {
                    text: {
                        const one = root.one;
                        return one ? [qsTr("Read %1").arg(one.read), qsTr("Write %1").arg(one.written)].join(" · ") : "";
                    }
                    width: parent.width
                    visible: root.inspector === "overview"
                }
                DetailLine {
                    text: {
                        const one = root.one;
                        return one?.network ? `${qsTr("Network")} ↓ ${one.network[0]} ↑ ${one.network[1]}` : "";
                    }
                    width: parent.width
                    visible: root.inspector === "overview" && !!root.one?.network
                }
                DetailLine {
                    text: qsTr("Running for %1").arg(root.one?.time ?? "")
                    width: parent.width
                    visible: root.inspector === "overview"
                }
                DetailLine {
                    text: qsTr("Command line")
                    weight: 600
                    width: parent.width
                    visible: root.inspector === "overview" && !!root.one?.command
                }
                SelectableValue {
                    text: root.one?.command ?? ""
                    width: parent.width
                    visible: root.inspector === "overview" && !!text
                }
                DetailLine {
                    text: qsTr("Executable")
                    weight: 600
                    width: parent.width
                    visible: root.inspector === "overview" && !!root.one?.file && root.one.file !== root.one.command
                }
                SelectableValue {
                    text: root.one?.file ?? ""
                    width: parent.width
                    visible: root.inspector === "overview" && !!text && text !== root.one?.command
                }
                Button {
                    visible: root.inspector === "overview" && !!root.one?.file
                    text: qsTr("Show in file manager")
                    width: parent.width

                    onClicked: Ui.call({do: "showexecutable", path: root.one.file})
                }

                Button {
                    text: qsTr("Review quit tree")
                    width: parent.width
                    visible: root.inspector === "tree" && !root.reviewed && !!root.one?.treeTargets && root.one.tree.length > 0

                    onClicked: {
                        root.reviewed = root.one;
                        root.asks = "tree";
                        inspectorBody.contentY = 0;
                    }
                }
                DetailLine {
                    text: qsTr("Child processes (%1)").arg(root.one?.tree?.length ?? 0)
                    weight: 600
                    width: parent.width
                    visible: root.inspector === "tree" && !root.reviewed && !!root.one?.tree?.length
                }
                DetailLine {
                    text: qsTr("Quit %1 and %2 child processes?").arg(root.reviewed?.name ?? "").arg(root.reviewed?.tree?.length ?? 0)
                    wrapMode: Text.WordWrap
                    height: Math.max(20, implicitHeight)
                    weight: 600
                    width: parent.width
                    visible: root.inspector === "tree" && !!root.reviewed
                }
                Row {
                    width: parent.width
                    spacing: 6
                    visible: root.inspector === "tree" && root.asks === "tree"

                    Button {
                        strong: true
                        text: qsTr("Quit tree")
                        width: (parent.width - parent.spacing) / 2

                        onClicked: root.act("quittree", root.reviewed.treeTargets)
                    }
                    Button {
                        text: qsTr("Force quit")
                        width: (parent.width - parent.spacing) / 2

                        onClicked: {
                            root.asks = "force tree";
                        }
                    }
                }
                DetailLine {
                    text: qsTr("What isn't saved there is lost")
                    width: parent.width
                    visible: root.inspector === "tree" && root.asks === "force tree"
                }
                Button {
                    text: qsTr("Really force quit")
                    width: parent.width
                    strong: true
                    visible: root.inspector === "tree" && root.asks === "force tree"

                    onClicked: root.act("forcetree", root.reviewed.treeTargets)
                }
                Button {
                    text: qsTr("Cancel")
                    width: parent.width
                    visible: root.inspector === "tree" && (root.asks === "tree" || root.asks === "force tree")

                    onClicked: {
                        root.asks = "";
                        root.reviewed = null;
                    }
                }
                Repeater {
                    model: root.inspector === "tree" ? (root.reviewed?.tree ?? root.one?.tree ?? []) : []

                    ProcessLink {
                        required property var modelData
                        info: modelData
                        width: panels.width
                        enabled: !root.reviewed
                    }
                }

                DetailLine {
                    text: qsTr("Parent chain")
                    weight: 600
                    width: parent.width
                    visible: root.inspector === "tree" && !root.reviewed
                }
                DetailLine {
                    text: qsTr("No parent reported")
                    width: parent.width
                    visible: root.inspector === "tree" && !root.reviewed && !root.one?.ancestry?.length
                }
                Repeater {
                    model: root.inspector === "tree" && !root.reviewed ? root.one?.ancestry ?? [] : []

                    ProcessLink {
                        required property var modelData
                        info: modelData
                        width: panels.width
                    }
                }
                Button {
                    text: qsTr("Inspect PID %1").arg(root.one?.id ?? "")
                    width: parent.width
                    visible: root.inspector === "tree" && !root.reviewed && !!root.one?.key?.startsWith("app:")

                    onClicked: root.showParent(root.one.id)
                }
                Button {
                    text: (root.one?.count ?? 0) > 1 ? qsTr("Quit app") : qsTr("Quit this process")
                    visible: root.inspector === "actions" && root.asks === ""
                    width: parent.width

                    onClicked: root.act("quit", root.one.first)
                }
                Button {
                    text: qsTr("Force quit")
                    visible: root.inspector === "actions" && root.asks === ""
                    width: parent.width

                    onClicked: {
                        root.reviewed = root.one;
                        root.asks = "force";
                    }
                }
                DetailLine {
                    text: qsTr("What isn't saved there is lost")
                    width: parent.width
                    visible: root.inspector === "actions" && root.asks === "force"
                }
                Button {
                    text: qsTr("Really force quit")
                    strong: true
                    width: parent.width
                    visible: root.inspector === "actions" && root.asks === "force"

                    onClicked: root.act("force", root.reviewed.all)
                }
                Button {
                    text: qsTr("Send a signal")
                    visible: root.inspector === "actions" && root.asks === "" && Qt.platform.os !== "windows"
                    width: parent.width

                    onClicked: {
                        root.reviewed = root.one;
                        root.asks = "signals";
                    }
                }
                Flow {
                    width: parent.width
                    spacing: 5
                    visible: root.inspector === "actions" && root.asks === "signals"

                    Repeater {
                        model: root.signals

                        Button {
                            required property var modelData

                            text: modelData[0]
                            width: 50

                            onClicked: root.act({signal: modelData[1]}, root.reviewed.all)
                        }
                    }
                }
                Button {
                    text: qsTr("Cancel")
                    width: parent.width
                    visible: root.inspector === "actions" && root.asks !== ""

                    onClicked: {
                        root.asks = "";
                        root.reviewed = null;
                    }
                }
                Button {
                    Accessible.checked: root.follows
                    strong: root.follows
                    text: qsTr("Follow")
                    visible: root.inspector === "actions" && root.asks === ""
                    width: parent.width

                    onClicked: {
                        root.follows = !root.follows;
                        list.stay();
                    }
                }
                Row {
                    spacing: 6
                    visible: root.inspector === "actions" && root.asks === "" && typeof root.one?.priority === "number"

                    DetailLine {
                        text: qsTr("Priority") + "  " + (root.one?.priority ?? "")
                        width: 100
                        height: 28
                    }
                    Button {
                        Accessible.name: qsTr("Less important")
                        text: "−"
                        width: 32

                        onClicked: root.act({priority: Math.min(19, root.one.priority + 5)}, root.one.all)
                    }
                    Button {
                        Accessible.name: qsTr("More important")
                        text: "+"
                        width: 32

                        onClicked: root.act({priority: Math.max(-20, root.one.priority - 5)}, root.one.all)
                    }
                }
            }
        }
        DetailLine {
            id: actionStatus

            text: qsTr(Ui.trouble)
            color: Theme.fileInk
            wrapMode: Text.WordWrap
            visible: !!text
            x: 12
            y: parent.height - 35
            width: parent.width - 24
            height: 30
        }
        Rectangle {
            readonly property real span: inspectorBody.contentHeight - inspectorBody.height

            visible: span > 0 && inspectorBody.height > 0
            color: Theme.second
            opacity: 0.55
            width: 2
            height: Math.max(12, inspectorBody.height * inspectorBody.visibleArea.heightRatio)
            x: parent.width - 5
            y: inspectorBody.y + (inspectorBody.height - height) * (span > 0 ? inspectorBody.contentY / span : 0)
        }
    }
}
