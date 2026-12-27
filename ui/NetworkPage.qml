import QtQuick
import Vstack

// How fast the network is, a speed test, and how much each app uses now or used in the last days.
// Numbers of days are those of the Julian calendar, as in crates/logic/src/usage.rs.
Item {
    id: root

    property bool measures
    property bool canInspect
    signal inspect(string id)
    readonly property var now: Ui.traffic
    readonly property var test: Ui.speedTest
    // The last minute, in bytes per second.
    property var past: []
    // Why there are no apps.
    readonly property string unknown: ({
            linux: qsTr("Linux doesn't tell which app it is. If the system was just updated, restart the computer"),
            windows: qsTr("Windows only tells administrators which app it is")
        })[Qt.platform.os] ?? qsTr("This system doesn't tell which app it is")
    readonly property real most: past.reduce((most, one) => Math.max(most, one[0], one[1]), 1000)
    // Only this day of them, or 0, and only this app in the graph.
    property int day: 0
    property string app
    readonly property var graph: shown.graph ?? []
    property string sort
    property bool reversed: false
    // Whether the warnings are shown instead of the list.
    property bool options: false
    property var limits: Ui.settings.chosen?.limits ?? ({})
    readonly property var apps: {
        const words = search.text.trim().toLowerCase();
        let apps = shown.apps ?? [];
        if (words)
            apps = apps.filter(({name}) => name.toLowerCase().includes(words));
        // As they come, the fastest or largest are first.
        const part = ["down", "up", "used"].indexOf(sort);
        if (sort === "name")
            apps = [...apps].sort((a, b) => a.name.localeCompare(b.name));
        else if (part >= 0)
            apps = [...apps].sort((a, b) => b.bytes[part] - a.bytes[part]);
        return reversed ? [...apps].reverse() : apps;
    }
    // How many days are shown, or 0 for the speed of now.
    property int days: 0
    readonly property bool isUsage: days > 0
    readonly property var shown: isUsage ? (Ui.usage.days === days ? Ui.usage : ({})) : now
    property bool clearing: false

    function show(days: int): void {
        if (days !== root.days) {
            day = 0;
            app = "";
        }
        root.days = days;
        clearing = false;
        options = false;
        list.place = 0;
        list.contentY = 0;
        askUsage();
    }
    function askUsage(): void {
        if (days > 0)
            Ui.call({
                do: "usage",
                days: days,
                day: day || null,
                app: app || null
            });
    }
    function dateOf(day: int): string {
        // At noon, which is the same day almost everywhere.
        return new Date((day - 2440587.5) * 86400000).toLocaleDateString(Theme.locale, "ddd, d MMM");
    }
    // As sizes are written elsewhere
    function speed(bytes: real): string {
        if (bytes >= 1e9)
            return (bytes / 1e9).toFixed(2) + " GB/s";
        if (bytes >= 1e6)
            return (bytes / 1e6).toFixed(1) + " MB/s";
        return bytes >= 1000 ? Math.round(bytes / 1e3) + " KB/s" : Math.round(bytes) + " B/s";
    }
    function warn(name: string, value: var): void {
        limits = Object.assign({}, limits, {[name]: value});
        Ui.call({
            do: "warn",
            limits: limits
        });
    }

    onMeasuresChanged: {
        past = [];
        Ui.traffic = {};
        if (measures)
            show(days);
    }

    Connections {
        function onTrafficChanged(): void {
            if (root.measures && Ui.traffic.down !== undefined)
                root.past = root.past.concat([[Ui.traffic.downBytes, Ui.traffic.upBytes]]).slice(-60);
        }

        target: Ui
    }

    // What was used grows while it is shown.
    Timer {
        interval: 3000
        repeat: true
        running: root.measures && root.isUsage

        onTriggered: root.askUsage()
    }

    component Speed: Item {
        property alias name: name.text
        property alias value: value.text
        property color accent

        height: 72
        width: 150

        Rectangle {
            color: parent.accent
            height: 8
            radius: Theme.round(4)
            width: 8
            x: 16
            y: 18
        }
        Label {
            id: name

            color: Theme.second
            height: 16
            size: 12
            x: 30
            y: 14
        }
        Label {
            id: value

            height: 26
            size: 20
            weight: 600
            x: 16
            y: 34
        }
    }
    Card {
        height: 84
        width: parent.width
        x: 0

        Speed {
            accent: Theme.link
            name: qsTr("Download")
            value: root.now.down ?? "…"
            y: 4
        }
        Speed {
            accent: Theme.file
            name: qsTr("Upload")
            value: root.now.up ?? "…"
            x: 150
            y: 4
        }
        Bars {
            id: live

            anchors.right: parent.right
            anchors.rightMargin: 16
            colors: [Theme.link, Theme.file]
            height: 44
            values: root.past.map(one => [one[0] / root.most, one[1] / root.most])
            width: 300
            y: 28

            HoverHandler {
                id: hover
            }
        }
        // The scale, or both rates for the sample under the pointer.
        Label {
            readonly property int index: root.past.length - 1 - Math.floor((live.width - hover.point.position.x) / (live.thin * live.colors.length + live.spacing))
            readonly property var point: hover.hovered ? root.past[index] : null

            anchors.right: live.right
            color: Theme.hint
            height: 14
            size: 11
            text: point ? "↓ " + root.speed(point[0]) + "  ↑ " + root.speed(point[1]) : root.speed(root.most)
            visible: root.past.length > 0
            y: 9
        }
        Rectangle {
            anchors.left: live.left
            anchors.right: live.right
            color: Theme.quiet
            height: 1
            y: 26
        }
    }

    component Result: Item {
        id: result

        property string name
        property string value

        height: 64
        width: 104

        Label {
            color: Theme.second
            height: 16
            size: 11
            text: result.name
            width: parent.width
            y: 13
        }
        Label {
            height: 20
            size: 15
            text: result.value || (root.test.running ? "…" : "–")
            weight: 600
            width: parent.width
            y: 31
        }
    }
    // The speed test
    Card {
        height: 64
        visible: !root.isUsage && !root.options
        width: parent.width
        x: 0
        y: 132

        Row {
            id: results

            readonly property bool isEmpty: !root.test.running && !root.test.latency

            visible: !isEmpty && !root.test.trouble
            x: 16

            Result {
                name: qsTr("Latency")
                value: root.test.latency ?? ""
                width: 70
            }
            Result {
                name: qsTr("When busy")
                value: root.test.loaded ?? ""
                width: 82
            }
            Result {
                name: qsTr("Jitter")
                value: root.test.jitter ?? ""
                width: 66
            }
            Result {
                name: qsTr("Download")
                value: root.test.down ?? ""
            }
            Result {
                name: qsTr("Upload")
                value: root.test.up ?? ""
            }
        }
        Label {
            color: Theme.second
            height: 64
            size: 12
            text: root.test.trouble ? qsTr("The test failed: %1").arg(root.test.trouble) : qsTr("Takes about 20 seconds, and loads as much as it can. Cloudflare sees your IP address")
            visible: !results.visible
            width: parent.width - 140
            wrapMode: Text.Wrap
            x: 16
        }
        Label {
            anchors.right: button.right
            color: Theme.hint
            height: 14
            horizontalAlignment: Theme.end
            size: 10
            text: (root.test.stalled ? qsTr("Stood still for %1").arg(root.test.stalled) + " · " : "") + (root.test.at ? new Date(root.test.at * 1000).toLocaleString(Theme.locale, "d MMM, h:mm AP") : "")
            visible: results.visible && !root.test.running
            y: 45
        }
        Button {
            id: button

            anchors.right: parent.right
            anchors.rightMargin: 14
            text: root.test.running ? qsTr("Stop") : qsTr("Test speed")
            width: 100
            y: root.test.at && !root.test.running ? 12 : 18

            onClicked: Ui.call({
                do: "test",
                start: !root.test.running
            })
        }
    }

    // How much was used on each day. A click shows only that day.
    Card {
        height: 96
        visible: root.days > 1 && !root.options
        width: parent.width
        x: 0
        y: 132

        Label {
            readonly property var pointed: bars.pointed >= 0 ? root.graph[bars.pointed] : root.graph.find(one => one[0] === root.day)
            readonly property string who: root.app ? (root.shown.apps ?? []).find(({id}) => id === root.app)?.name ?? qsTr("App") : qsTr("Whole computer")

            color: Theme.second
            height: 16
            size: 12
            text: pointed ? qsTr("%1, %2: %3 down, %4 up").arg(who).arg(root.dateOf(pointed[0])).arg(pointed[3]).arg(pointed[4]) : qsTr("%1. Click a day or an app to see only that").arg(who)
            width: 480
            x: 16
            y: 8
        }
        Pill {
            back: Theme.quiet
            height: 20
            size: 11
            text: qsTr("Show all")
            visible: root.day > 0 || root.app !== ""
            width: 66
            x: parent.width - width - 14
            y: 7

            onClicked: {
                root.day = 0;
                root.app = "";
                root.askUsage();
            }
        }
        Row {
            id: bars

            readonly property real most: root.graph.reduce((most, one) => Math.max(most, one[1] + one[2]), 1)
            readonly property real step: width / Math.max(1, root.graph.length)
            property int pointed: -1

            height: 56
            width: parent.width - 32
            x: 16
            y: 32

            Repeater {
                model: root.graph.length

                Item {
                    id: bar

                    required property int index
                    readonly property var one: root.graph[index] ?? [0, 0, 0, "", ""]

                    height: 56
                    opacity: root.day === 0 || root.day === one[0] ? 1 : 0.4
                    width: bars.step

                    Rectangle {
                        anchors.fill: parent
                        color: Theme.hover
                        radius: Theme.round(3)
                        visible: bars.pointed === bar.index
                    }
                    Rectangle {
                        id: down

                        anchors.bottom: parent.bottom
                        color: Theme.link
                        height: Math.max(1, 56 * bar.one[1] / bars.most)
                        width: Math.max(2, Math.min(40, parent.width - 2))
                        x: (parent.width - width) / 2
                    }
                    Rectangle {
                        anchors.bottom: down.top
                        color: Theme.file
                        height: 56 * bar.one[2] / bars.most
                        width: down.width
                        x: down.x
                    }
                }
            }
        }
        MouseArea {
            anchors.fill: bars
            hoverEnabled: true

            onClicked: {
                const day = root.graph[bars.pointed]?.[0] ?? 0;
                root.day = day === root.day ? 0 : day;
                list.place = 0;
                root.askUsage();
            }
            onExited: bars.pointed = -1
            onPositionChanged: mouse => bars.pointed = Math.min(root.graph.length - 1, Math.floor(mouse.x / bars.step))
        }
    }

    // Now, or the last days
    Row {
        spacing: 6
        y: 94

        Repeater {
            model: [[0, qsTr("Now")], [1, qsTr("Today")], ...[7, 30, 90].map(days => [days, qsTr("%n days", "", days)])]

            Button {
                required property var modelData

                Accessible.checked: strong
                Accessible.role: Accessible.PageTab
                strong: root.days === modelData[0] && !root.options
                text: modelData[1]
                width: 66

                onClicked: root.show(modelData[0])
            }
        }
    }
    Row {
        anchors.right: parent.right
        spacing: 6
        y: 94

        Search {
            id: search

            hint: qsTr("Search apps")
            visible: !root.options
            width: 150

            onTextChanged: list.place = 0
        }
        Button {
            strong: root.options
            text: qsTr("Warnings and more")
            width: 134

            onClicked: {
                root.options = !root.options;
                root.clearing = false;
            }
        }
    }

    component Limit: Item {
        id: limit

        property string name
        property string title

        height: 40
        width: parent.width

        Label {
            height: 40
            text: limit.title
            x: 16
        }
        Rectangle {
            border.color: Theme.focus
            border.width: number.activeFocus ? 2 : 0
            color: Theme.quiet
            height: 28
            radius: Theme.round(14)
            width: 84
            x: parent.width - 130
            y: 6

            Input {
                id: number

                Accessible.name: limit.title + ", GB"
                Accessible.role: Accessible.EditableText
                activeFocusOnTab: true
                color: Theme.main
                font.family: Theme.sans
                font.pixelSize: Theme.px(12)
                height: 28
                horizontalAlignment: Theme.end
                selectByMouse: true
                selectedTextColor: Theme.dark
                selectionColor: Theme.link
                text: root.limits[limit.name] || ""
                width: 60
                x: 12

                transform: Flip {
                    item: number
                }
                validator: IntValidator {
                    bottom: 0
                    top: 100000
                }

                // At once, because the window may be closed next.
                onTextEdited: root.warn(limit.name, Number(text) || 0)
            }
            Label {
                color: Theme.hint
                height: 28
                size: 12
                text: qsTr("never")
                visible: !number.text && !number.activeFocus
                x: 36
            }
        }
        Label {
            color: Theme.second
            height: 40
            size: 12
            text: "GB"
            x: parent.width - 38
        }
    }
    // When to warn, and what can be done with everything that was saved
    Card {
        height: 246
        visible: root.options
        width: parent.width
        x: 0
        y: 132

        Column {
            width: parent.width
            y: 6

            Limit {
                name: "day"
                title: qsTr("Warn when the computer used more in a day than")
            }
            Limit {
                name: "month"
                title: qsTr("Warn when it used more in a month than")
            }
            Limit {
                name: "app"
                title: qsTr("Warn when one app used more in a day than")
            }
            Switch {
                accent: Theme.link
                more: qsTr("Once for each app that didn't use it in the last 3 months")
                on: root.limits.new_apps ?? false
                path: "M8 2v7M8 12.500v.5"
                title: qsTr("Tell when a new app uses the network")

                onFlipped: on => root.warn("new_apps", on)
            }
        }
        Button {
            text: qsTr("Save as CSV")
            width: 104
            x: 14
            y: 200

            onClicked: Ui.call({
                do: "table"
            })
        }
        // Asks once more, because nothing brings it back.
        Button {
            text: root.clearing ? qsTr("Really delete") : qsTr("Delete saved use")
            width: 130
            x: 126
            y: 200

            onClicked: {
                if (!root.clearing)
                    return root.clearing = true;
                root.clearing = false;
                Ui.call({
                    do: "forget"
                });
            }
        }
        Label {
            color: Theme.second
            height: 28
            size: 12
            text: qsTr("The file goes into your folder for downloads")
            x: 270
            y: 200
        }
    }

    component Numbers: Row {
        property string down
        property string up
        property string used

        anchors.right: parent.right
        anchors.rightMargin: 16
        height: 36

        Repeater {
            model: [parent.down, parent.up, parent.used]

            Label {
                required property string modelData

                color: Theme.second
                height: 36
                horizontalAlignment: Theme.end
                size: 12
                text: modelData
                width: 100
            }
        }
    }
    Card {
        clip: true
        height: parent.height - y
        visible: !root.options
        width: parent.width
        x: 0
        y: root.days === 1 ? 132 : root.isUsage ? 236 : 204

        SortHead {
            leads: true
            name: "name"
            reversed: root.reversed
            sort: root.sort
            text: qsTr("App")
            visible: list.visible
            width: 100
            x: 16
            y: 6

            onPicked: (sort, reversed) => heads.pick(sort, reversed)
        }
        Label {
            color: Theme.hint
            height: 24
            size: 11
            text: root.now.appTraffic === "tcp" ? qsTr("TCP only") : root.now.appTraffic === "kernel" ? qsTr("TCP and UDP") : ""
            visible: !root.isUsage && list.visible && text.length > 0
            width: 145
            x: 124
            y: 6
        }
        Row {
            id: heads

            function pick(sort: string, reversed: bool): void {
                root.sort = sort;
                root.reversed = reversed;
                list.place = 0;
            }

            anchors.right: parent.right
            anchors.rightMargin: 16
            visible: list.visible
            y: 6

            Repeater {
                model: [["down", qsTr("Download")], ["up", qsTr("Upload")], ["used", root.isUsage ? qsTr("Together") : qsTr("Since opened")]]

                SortHead {
                    required property var modelData

                    name: modelData[0]
                    reversed: root.reversed
                    sort: root.sort
                    text: modelData[1]
                    width: 100

                    onPicked: (sort, reversed) => heads.pick(sort, reversed)
                }
            }
        }
        ListView {
            id: list

            // Every second there are new rows, and they shouldn't take the user back to the first one.
            property real place: 0

            boundsBehavior: Flickable.StopAtBounds
            clip: true
            height: parent.height - y - 8
            model: root.apps
            visible: !!root.shown.apps
            width: parent.width
            y: 36

            onModelChanged: contentY = Math.max(0, Math.min(place, contentHeight - height))
            onMovementEnded: place = contentY

            delegate: AppRow {
                id: row

                required property var modelData
                readonly property bool inspectable: !root.isUsage && root.canInspect && modelData.active

                app: modelData
                Accessible.name: inspectable ? qsTr("Show %1 in System").arg(modelData.name) : modelData.name
                Accessible.role: inspectable ? Accessible.Button : Accessible.ListItem
                Accessible.onPressAction: if (inspectable) root.inspect(modelData.id)
                opacity: modelData.active ? 1 : 0.6
                reserved: inspectable ? 354 : 330
                width: ListView.view.width

                Icon {
                    path: "M4 3 9 8 4 13"
                    points: true
                    size: 16
                    visible: row.inspectable
                    x: parent.width - 340
                    y: 10
                }
                // Inspect live apps, or select a graph in the history.
                Rectangle {
                    anchors.fill: parent
                    anchors.leftMargin: 6
                    anchors.rightMargin: 6
                    color: row.modelData.id === root.app ? Theme.over(0.14) : mouse.containsMouse ? Theme.hover : "transparent"
                    radius: Theme.round(10)
                    visible: root.days > 1 || row.inspectable
                    z: -1

                    MouseArea {
                        id: mouse

                        anchors.fill: parent
                        hoverEnabled: true
                        cursorShape: Qt.PointingHandCursor

                        onClicked: {
                            if (!root.isUsage) {
                                root.inspect(row.modelData.id);
                                return;
                            }
                            root.app = root.app === row.modelData.id ? "" : row.modelData.id;
                            root.askUsage();
                        }
                    }
                }
                Numbers {
                    down: row.modelData.down
                    up: row.modelData.up
                    used: row.modelData.used
                }
            }
            footer: Column {
                width: ListView.view.width

                Repeater {
                    // Now also each network, such as Wi-Fi and a VPN.
                    model: search.text ? [] : root.isUsage ? [[qsTr("Other"), root.shown.other], [qsTr("Whole computer"), root.shown.all]] : (root.shown.other ? [[qsTr("Other"), root.shown.other]] : []).concat((root.shown.networks ?? []).map(network => [network.name, network]))

                    Item {
                        id: sum

                        required property var modelData

                        height: 36
                        width: parent.width

                        Label {
                            color: Theme.second
                            height: 36
                            text: sum.modelData[0]
                            weight: sum.modelData[0] === qsTr("Whole computer") ? 600 : 400
                            x: 46
                        }
                        Numbers {
                            down: sum.modelData[1]?.down ?? ""
                            up: sum.modelData[1]?.up ?? ""
                            used: sum.modelData[1]?.used ?? ""
                        }
                    }
                }
            }
        }
        Label {
            anchors.centerIn: parent
            anchors.verticalCenterOffset: ask.visible ? -20 : 0
            color: Theme.second
            text: root.isUsage || root.now.down === undefined ? qsTr("Measuring…") : root.unknown
            visible: !list.visible
        }
        // Then Windows asks, and Vstack starts a small helper. See crates/traffic.
        Button {
            id: ask

            anchors.horizontalCenter: parent.horizontalCenter
            strong: true
            text: qsTr("Show apps")
            visible: !list.visible && Qt.platform.os === "windows" && root.now.down !== undefined
            width: 110
            y: parent.height / 2 + 6

            onClicked: Ui.call({
                do: "networkapps"
            })
        }
    }
}
