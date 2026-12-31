import QtQuick
import Vstack

// The shelf: a small window that stays on top. It holds what is dropped on it until that is dragged out again.
Rectangle {
    id: root

    readonly property var items: Ui.shelf.items ?? []
    readonly property var tabs: Ui.shelf.tabs ?? []
    // Those that are shown: all of them, or the files of the opened stack.
    readonly property var here: isInside ? opened : items
    readonly property var files: here.filter(item => item.kind === "file" && !item.missing)
    // What can leave together: the files and addresses that are still there. Only files can be moved.
    readonly property var together: here.filter(item => item.uri && !item.missing && (!moving || item.kind === "file"))
    // Whether a drag takes files away from where they are, not copies of them.
    property bool moving: false
    property var movedIds: []
    property var leftIds: []
    // While something of the shelf is dragged. It can't be dropped on the shelf itself.
    property var carriedIds: []
    readonly property bool carrying: carriedIds.length > 0
    // The stack whose files are shown.
    property int openedStack: 0
    readonly property var opened: openedStack ? items.filter(item => item.stack === openedStack).reverse() : []
    readonly property bool isInside: opened.length > 1
    readonly property var entries: isInside ? opened.map(single) : grouped(items)
    // The ticked ones. A click ticks more of them until none is left.
    property var tickedIds: []
    readonly property var ticked: items.filter(item => tickedIds.includes(item.id))
    readonly property bool isTicking: ticked.length > 0
    readonly property bool isSeen: Window.visibility !== Window.Hidden
    // The item that is looked at, and what a look at its file showed.
    property int peekedId: -1
    readonly property var peeked: items.find(item => item.id === peekedId) ?? null
    readonly property var about: peeked && peeked.kind === "file" && !peeked.missing ? Ui.peek(peeked.path) : null
    property string trouble
    readonly property string fileIcon: "M4 2h5l3 3v9H4zM9 2v3h3"
    readonly property string linkIcon: "M7 9 9 7M6.500 5 8 3.500a3 3 0 0 1 4.500 4.500L11 9.500M9.500 11 8 12.500A3 3 0 0 1 3.500 8L5 6.500"
    // The button under the mouse or with the keyboard. What it does is shown beside it after a moment.
    property Item pointed

    function point(button: Item, on: bool): void {
        if (on)
            pointed = button;
        else if (pointed === button)
            pointed = null;
    }
    // Each place in the grid is one item or a stack of files.
    function single(item: var): var {
        return Object.assign({
            held: [item]
        }, item);
    }
    function grouped(items: var): var {
        const made = [];
        const stacks = {};
        for (const item of items) {
            const known = item.stack ? stacks[item.stack] : undefined;
            if (known) {
                known.held.unshift(item); // in the order in which they came
                continue;
            }
            const entry = single(item);
            if (item.stack)
                stacks[item.stack] = entry;
            made.push(entry);
        }
        return made.map(entry => entry.held.length === 1 ? entry : {
            held: entry.held,
            id: entry.id,
            stack: entry.stack,
            kind: "stack",
            name: qsTr("%1 files").arg(entry.held.length),
            detail: entry.held.map(item => item.name).join(", "),
            text: "",
            uri: "",
            missing: entry.held.every(item => item.missing),
            picture: false,
            pinned: entry.pinned
        });
    }
    function tick(entry: var): void {
        const ids = entry.held.map(item => item.id);
        const others = tickedIds.filter(id => !ids.includes(id));
        tickedIds = ids.every(id => tickedIds.includes(id)) ? others : others.concat(ids);
    }
    function look(entry: var): void {
        if (isTicking)
            tick(entry);
        else if (entry.kind === "stack")
            openedStack = entry.stack;
        else
            peekedId = entry.id;
    }
    // What a drag of these brings: the files and links, or else the texts.
    function going(held: var): var {
        const there = held.filter(item => !item.missing);
        const addresses = there.filter(item => item.uri);
        return addresses.length ? addresses : there;
    }
    // Make the picture of what may be dragged now. Its icons need a moment.
    function prepare(carried: Item): void {
        // The one that was pulled lies on top.
        const own = item => carried.parent.ids?.includes(item.id) ?? false;
        bundle.held = carried.leaving.filter(own).concat(carried.leaving.filter(item => !own(item)));
    }
    function carriedBy(held: var): var {
        const data = {};
        if (held.some(item => item.uri))
            data["text/uri-list"] = held.map(item => item.uri).join("\r\n") + "\r\n";
        if (held.every(item => item.kind !== "file"))
            data["text/plain"] = held.map(item => item.text).join("\n");
        return data;
    }
    function add(paths: var, text: string): void {
        Ui.call({
            do: "shelfadd",
            paths: paths,
            text: text
        });
    }
    function made(path: string): void {
        if (path)
            add([path], "");
        else
            fail("image");
    }
    function fail(what: string): void {
        trouble = what === "same" ? qsTr("Two of them have the same name.") : what === "zip" ? qsTr("The zip could not be made.") : qsTr("The image could not be changed.");
        forget.restart();
    }
    // After a drag to move, what is gone from its place leaves the shelf. So does what another app took.
    function dragged(ids: var, isMove: bool, isTaken: bool): void {
        if (isMove)
            movedIds = movedIds.concat(ids);
        if (isTaken)
            leftIds = leftIds.concat(ids);
        moved.interval = movedIds.length ? 1500 : 200;
        moved.restart();
        tickedIds = [];
    }

    border.color: drop.containsDrag ? Theme.focus : Theme.over(0.13)
    border.width: drop.containsDrag ? 2 : 1
    color: Theme.fade(Theme.glass, 0.97)
    height: 500
    radius: Theme.round(18)
    width: 344

    onPointedChanged: {
        tooltip.visible = false;
        if (pointed)
            pause.restart();
        else
            pause.stop();
    }

    onIsSeenChanged: {
        if (!isSeen) {
            bundle.held = [];
            tickedIds = [];
            openedStack = 0;
        }
    }

    transform: Flip {
        item: root
    }

    Connections {
        function onShelfMade(path: string): void {
            root.add([path], "");
        }
        function onShelfFailed(what: string): void {
            root.fail(what);
        }

        target: Ui
    }
    Timer {
        id: forget

        interval: 5000

        onTriggered: root.trouble = ""
    }
    Timer {
        id: moved

        onTriggered: {
            if (root.movedIds.length)
                Ui.call({
                    do: "shelfmoved",
                    ids: root.movedIds
                });
            if (root.leftIds.length)
                Ui.call({
                    do: "shelfleft",
                    ids: root.leftIds
                });
            root.movedIds = [];
            root.leftIds = [];
        }
    }

    // What is dragged out of the window.
    component Carried: Item {
        id: carried

        property var held: []
        readonly property var leaving: root.going(held)
        readonly property int action: root.moving && leaving.every(item => item.kind === "file") ? Qt.MoveAction : Qt.CopyAction

        anchors.fill: parent
        Drag.dragType: Drag.Automatic
        Drag.mimeData: root.carriedBy(carried.leaving)
        // Only one of the two, or a file manager picks for itself and moves what should be copied.
        Drag.proposedAction: carried.action
        Drag.supportedActions: carried.action

        Drag.onDragFinished: action => {
            root.carriedIds = [];
            bundle.held = [];
            root.dragged(carried.leaving.map(item => item.id), carried.action === Qt.MoveAction, action !== Qt.IgnoreAction);
        }

        TapHandler {
            onPressedChanged: {
                if (pressed)
                    root.prepare(carried);
            }
        }
        DragHandler {
            id: dragging

            enabled: carried.leaving.length > 0
            target: null

            onActiveChanged: {
                if (!active)
                    carried.Drag.active = false;
                else
                    bundle.grabToImage(result => {
                        if (!dragging.active)
                            return; // it was let go already
                        root.carriedIds = carried.leaving.map(item => item.id);
                        carried.Drag.hotSpot = Qt.point(bundle.width / 2, bundle.height / 2);
                        carried.Drag.imageSource = result.url;
                        carried.Drag.active = true;
                    });
            }
        }
    }
    // One of up to three that lie on each other.
    component Sheet: Rectangle {
        id: sheet

        required property var modelData
        // 0 for the first one, which is on top.
        property int behind: 0
        property alias flips: words.flips

        anchors.horizontalCenterOffset: behind === 0 ? 0 : behind === 1 ? 16 : -16
        border.color: Theme.over(0.2)
        border.width: 1
        clip: true
        color: Theme.glass
        height: 54
        radius: Theme.round(6)
        rotation: behind === 0 ? 0 : behind === 1 ? 9 : -9
        width: 46

        Picture {
            anchors.fill: parent
            anchors.margins: 1
            asynchronous: true
            fillMode: Image.PreserveAspectCrop
            source: sheet.modelData.picture ? sheet.modelData.uri : ""
            sourceSize.height: 144 // as in the grid, so that it is there at once
        }
        Label {
            id: words

            anchors.fill: parent
            anchors.margins: 4
            color: Theme.second
            maximumLineCount: 4
            size: 8
            text: sheet.modelData.kind === "text" ? sheet.modelData.text.slice(0, 60) : ""
            verticalAlignment: Text.AlignTop
            wrapMode: Text.Wrap
        }
        Icon {
            anchors.centerIn: parent
            color: Theme.second
            path: sheet.modelData.kind === "link" ? root.linkIcon : root.fileIcon
            size: 24
            stroke: 1
            visible: sheet.modelData.kind !== "text" && !sheet.modelData.picture
        }
    }
    component Action: Pill {
        id: action

        required property string name
        required property string path
        required property string tip
        property bool lit: false

        Accessible.description: tip
        Accessible.name: name
        activeFocusOnTab: true
        back: lit ? Theme.strong : "transparent"
        border.color: Theme.focus
        border.width: activeFocus ? 2 : 0
        height: 30
        width: 30

        Keys.onReturnPressed: clicked()
        Keys.onSpacePressed: clicked()
        onActiveFocusChanged: root.point(action, activeFocus)
        onClicked: root.pointed = null
        onHoveredChanged: root.point(action, hovered)

        Icon {
            anchors.centerIn: parent
            color: action.lit ? Theme.strongInk : Theme.second
            path: action.path
            size: 14
            stroke: 1.5
        }
    }
    component Told: Button {
        id: told

        required property string tip

        Accessible.description: tip

        onActiveFocusChanged: root.point(told, activeFocus)
        onClicked: root.pointed = null
        onHoveredChanged: root.point(told, hovered)
    }

    // What is dragged, and how many. Only its picture is used, which isn't mirrored for Arabic.
    Item {
        id: bundle

        property var held: []

        height: 84
        // Outside the window and not hidden, or its texts and icons would be missing.
        visible: held.length > 0
        width: 110
        x: -1000

        Repeater {
            model: bundle.held.slice(0, 3).reverse()

            Sheet {
                required property int index

                anchors.centerIn: parent
                behind: Math.min(bundle.held.length, 3) - 1 - index
                flips: false
            }
        }
        Rectangle {
            border.color: Theme.glass
            border.width: 2
            color: Theme.strong
            height: 22
            radius: 11
            visible: bundle.held.length > 1
            width: Math.max(22, count.implicitWidth + 12)
            x: 66
            y: 4

            Label {
                id: count

                anchors.fill: parent
                color: Theme.strongInk
                flips: false
                horizontalAlignment: Text.AlignHCenter
                size: 11
                text: bundle.held.length
                weight: 700
            }
        }
    }
    DropArea {
        id: drop

        anchors.fill: parent
        enabled: !root.carrying

        onDropped: event => {
            const paths = [];
            let address = "";
            if (event.hasUrls) {
                for (const url of event.urls) {
                    const path = Ui.localPath(url);
                    if (path)
                        paths.push(path);
                    else
                        address = url.toString(); // from a browser
                }
            }
            // A browser gives the image itself along with its address. Vstack never downloads anything.
            const data = paths.length ? [] : event.formats.filter(type => /^image\/(png|jpeg|gif|webp)$|^application\/octet-stream;name=/.test(type));
            for (const type of data) {
                const name = /name="?([^"]*)/.exec(type)?.[1] ?? "";
                const path = Ui.keepImage(event.getDataAsArrayBuffer(type), name || address.split(/[?#]/)[0].split("/").pop(), Ui.shelf.folder ?? "");
                if (path) {
                    event.accept(Qt.CopyAction);
                    root.add([path], "");
                    return;
                }
            }
            const text = paths.length ? "" : address || (event.hasText ? event.text : "");
            if (!paths.length && !text)
                return;
            event.accept(Qt.CopyAction);
            root.add(paths, text);
        }
    }

    Label {
        height: 30
        size: 17
        text: qsTr("Shelf")
        weight: 700
        x: 16
        y: 10
    }
    Row {
        spacing: 2
        x: parent.width - width - 10
        y: 10

        Action {
            name: qsTr("Undo")
            path: "M6 4 3 7l3 3M3 7h6a4 4 0 0 1 0 8H7"
            tip: qsTr("Bring back what was last taken off")
            visible: Ui.shelf.canUndo ?? false

            onClicked: Ui.call({
                do: "shelfundo"
            })
        }
        Action {
            name: qsTr("Clear the shelf")
            path: "M3 4h10M6 4V2.500h4V4M4.500 4l.700 9.500h5.600L11.500 4"
            tip: qsTr("Take everything off this shelf, except what is pinned")
            visible: root.items.some(item => !item.pinned)

            onClicked: Ui.call({
                do: "shelfclear"
            })
        }
        Action {
            name: qsTr("Close")
            path: "M3 3l10 10M13 3 3 13"
            tip: qsTr("Close the window. What is on the shelf stays")

            onClicked: Ui.hideShelf()
        }
    }

    // One for each shelf.
    Row {
        spacing: 4
        x: 12
        y: 46

        Repeater {
            model: root.tabs

            Told {
                required property int index
                required property var modelData

                Accessible.name: qsTr("Shelf %1").arg(index + 1)
                height: 26
                size: 11
                strong: modelData.id === Ui.shelf.tab
                text: index + 1
                tip: qsTr("Show shelf %1").arg(index + 1)
                width: 30

                onClicked: {
                    root.peekedId = -1;
                    root.openedStack = 0;
                    root.tickedIds = [];
                    Ui.call({
                        do: "shelftab",
                        id: modelData.id
                    });
                }
            }
        }
        Action {
            height: 26
            name: qsTr("New shelf")
            path: "M8 3v10M3 8h10"
            tip: qsTr("Add another empty shelf")
            visible: root.tabs.length < 9
            width: 26

            onClicked: Ui.call({
                do: "shelfnewtab"
            })
        }
        Action {
            height: 26
            name: qsTr("Remove this shelf")
            path: "M3 8h10"
            tip: qsTr("Remove this shelf and everything on it")
            visible: root.tabs.length > 1 && Ui.shelf.tab !== 0
            width: 26

            onClicked: Ui.call({
                do: "shelfclosetab"
            })
        }
    }

    Column {
        anchors.centerIn: parent
        spacing: 10
        visible: root.items.length === 0
        width: parent.width - 60

        Icon {
            anchors.horizontalCenter: parent.horizontalCenter
            color: Theme.hint
            path: "M8 2v8M5 7l3 3 3-3M2 11v3h12v-3"
            size: 48
            stroke: 1
        }
        Label {
            horizontalAlignment: Text.AlignHCenter
            size: 14
            text: qsTr("Drop files, text or links here")
            weight: 600
            width: parent.width
            wrapMode: Text.Wrap
        }
        Label {
            color: Theme.hint
            horizontalAlignment: Text.AlignHCenter
            size: 11
            text: qsTr("They wait here until you drag them where you need them.")
            width: parent.width
            wrapMode: Text.Wrap
        }
    }

    Label {
        color: Theme.hint
        height: 18
        size: 10
        text: root.isTicking ? qsTr("Click others to choose them too") : qsTr("Click to preview, drag out to use")
        visible: root.items.length > 0 && !root.peeked && !(root.isInside && !root.isTicking)
        width: parent.width - 32
        x: 16
        y: 78
    }
    // Above the files of a stack.
    Row {
        spacing: 4
        visible: root.isInside && !root.peeked && !root.isTicking
        width: parent.width - 24
        x: 12
        y: 74

        Action {
            name: qsTr("Back")
            path: "M10 3 5 8l5 5"
            tip: qsTr("Back to everything on the shelf")

            onClicked: root.openedStack = 0
        }
        Label {
            height: 30
            size: 12
            text: qsTr("%1 files").arg(root.opened.length)
            weight: 600
            width: parent.width - 30 - 70 - 8
        }
        Told {
            height: 28
            size: 11
            text: qsTr("Split")
            tip: qsTr("Show these files one by one on the shelf")
            width: 70

            onClicked: Ui.call({
                do: "shelfsplit",
                stack: root.openedStack
            })
        }
    }

    GridView {
        id: grid

        boundsBehavior: Flickable.StopAtBounds
        cellHeight: 128
        cellWidth: width / 2
        clip: true
        // Or a drag of the mouse would scroll the list instead of taking something out.
        acceptedButtons: Qt.NoButton
        height: footer.y - y - 6
        model: root.entries
        visible: !root.peeked
        width: parent.width - 16
        x: 8
        y: root.isInside ? 108 : 100

        delegate: FocusScope {
            id: tile

            required property var modelData
            readonly property bool isFile: modelData.kind === "file"
            readonly property bool isStack: modelData.kind === "stack"
            readonly property var ids: modelData.held.map(item => item.id)
            readonly property bool isTicked: ids.every(id => root.tickedIds.includes(id))

            Accessible.name: modelData.name
            activeFocusOnTab: true
            height: grid.cellHeight
            // What is with the mouse isn't here now.
            opacity: root.carrying && ids.every(id => root.carriedIds.includes(id)) ? 0.35 : 1
            width: grid.cellWidth

            Keys.onReturnPressed: root.look(modelData)
            Keys.onSpacePressed: root.look(modelData)

            HoverHandler {
                id: hover
            }
            Rectangle {
                id: card

                anchors.fill: parent
                anchors.margins: 4
                border.color: tile.activeFocus || tile.isTicked ? Theme.focus : Theme.strong
                border.width: tile.activeFocus || tile.isTicked || tile.modelData.pinned ? 2 : 0
                color: hover.hovered ? Theme.hover : Theme.over(0.05)
                radius: Theme.round(12)

                Rectangle {
                    id: preview

                    clip: true
                    color: Theme.over(0.07)
                    height: 72
                    radius: Theme.round(8)
                    width: parent.width - 12
                    x: 6
                    y: 6

                    Picture {
                        anchors.fill: parent
                        asynchronous: true
                        fillMode: Image.PreserveAspectCrop
                        source: tile.modelData.picture ? tile.modelData.uri : ""
                        sourceSize.height: 144
                    }
                    Label {
                        anchors.fill: parent
                        anchors.margins: 6
                        color: Theme.second
                        maximumLineCount: 4
                        size: 10
                        text: tile.modelData.kind === "text" ? tile.modelData.text.slice(0, 300) : ""
                        verticalAlignment: Text.AlignTop
                        visible: text !== ""
                        wrapMode: Text.Wrap
                    }
                    Icon {
                        anchors.centerIn: parent
                        color: Theme.second
                        path: tile.modelData.kind === "link" ? root.linkIcon : root.fileIcon
                        size: 34
                        stroke: 1
                        visible: tile.modelData.kind !== "text" && !tile.isStack && !tile.modelData.picture
                    }
                    // The first files of a stack, as a fan.
                    Repeater {
                        model: tile.isStack ? tile.modelData.held.slice(0, 3).reverse() : []

                        Sheet {
                            required property int index

                            anchors.centerIn: parent
                            behind: Math.min(tile.modelData.held.length, 3) - 1 - index
                        }
                    }
                }
                Label {
                    height: 17
                    size: 11
                    text: tile.modelData.kind === "text" ? qsTr("Text") : tile.modelData.name
                    weight: 600
                    width: parent.width - 16
                    x: 8
                    y: 82
                }
                Label {
                    color: tile.modelData.missing ? Theme.fileInk : Theme.hint
                    height: 14
                    size: 9
                    text: tile.modelData.missing ? qsTr("Moved or deleted") : tile.modelData.detail
                    width: parent.width - 16
                    x: 8
                    y: 99
                }
            }
            // A click looks at it, a drag takes it out.
            Carried {
                id: taken

                // With a ticked one all ticked ones go.
                held: tile.isTicked ? root.ticked : tile.modelData.held

                TapHandler {
                    onTapped: point => {
                        const isOn = item => item.visible && item.contains(item.mapFromItem(taken, point.position));
                        if (!isOn(buttons) && !isOn(box))
                            root.look(tile.modelData);
                    }
                }
            }
            Action {
                id: box

                back: tile.isTicked ? Theme.strong : Theme.fade(Theme.glass, 0.92)
                border.color: activeFocus ? Theme.focus : Theme.over(0.3)
                border.width: activeFocus ? 2 : 1
                height: 24
                lit: tile.isTicked
                name: qsTr("Choose")
                opacity: hover.hovered || tile.activeFocus || activeFocus || root.isTicking ? 1 : 0
                path: tile.isTicked ? "M3.500 8.500l3 3 6-7" : ""
                tip: qsTr("Choose this one. All chosen ones can be dragged, zipped or taken off together")
                width: 24
                x: 10
                y: 10

                onClicked: root.tick(tile.modelData)
            }
            Rectangle {
                id: buttons

                anchors.horizontalCenter: parent.horizontalCenter
                color: Theme.fade(Theme.glass, 0.92)
                height: actions.height + 4
                // Not hidden, so that the keyboard reaches them.
                opacity: hover.hovered || tile.activeFocus ? 1 : 0
                radius: Theme.round(height / 2)
                visible: !root.isTicking
                width: actions.width + 4
                y: 42

                Row {
                    id: actions

                    spacing: 2
                    x: 2
                    y: 2

                    Action {
                        lit: tile.modelData.pinned
                        name: tile.modelData.pinned ? qsTr("Unpin") : qsTr("Pin")
                        path: "M6 2h4l-.500 4.500L12 9H4l2.500-2.500zM8 9v5"
                        tip: tile.modelData.pinned ? qsTr("Unpin: clearing the shelf takes it off again") : qsTr("Pin: it goes first and stays when the shelf is cleared")

                        onClicked: Ui.call({
                            do: "shelfpin",
                            ids: tile.ids
                        })
                    }
                    Action {
                        name: qsTr("Copy")
                        path: "M5 5h8v9H5zM3 11V2h8"
                        tip: qsTr("Copy to the clipboard")
                        visible: (Ui.shelf.canCopy ?? false) && !tile.modelData.missing

                        onClicked: Ui.call({
                            do: "shelfcopy",
                            ids: tile.ids
                        })
                    }
                    Action {
                        name: qsTr("Open")
                        path: "M9 3h4v4M13 3 7 9M11 9v4H3V5h4"
                        tip: tile.isFile ? qsTr("Open with its app") : qsTr("Open the link in the browser")
                        visible: tile.modelData.uri !== "" && !tile.modelData.missing

                        onClicked: Qt.openUrlExternally(tile.modelData.uri)
                    }
                    Action {
                        name: qsTr("Take off the shelf")
                        path: "M3 3l10 10M13 3 3 13"
                        tip: tile.isStack ? qsTr("Take off the shelf. The files are not deleted") : tile.isFile ? qsTr("Take off the shelf. The file is not deleted") : qsTr("Take off the shelf")

                        onClicked: Ui.call({
                            do: "shelfremove",
                            ids: tile.ids
                        })
                    }
                }
            }
        }
    }

    // A look at one of them.
    Item {
        id: look

        height: footer.y - y - 6
        visible: root.peeked !== null
        width: parent.width - 24
        x: 12
        y: 80

        Action {
            id: back

            name: qsTr("Back")
            path: "M10 3 5 8l5 5"
            tip: qsTr("Back to everything on the shelf")

            onClicked: root.peekedId = -1
        }
        Label {
            height: 30
            size: 12
            text: root.peeked?.name ?? ""
            weight: 600
            width: parent.width - 38
            x: 36
        }
        Picture {
            id: picture

            asynchronous: true
            fillMode: Image.PreserveAspectFit
            height: parent.height - 36 - below.height
            source: root.peeked?.picture ? root.peeked.uri : ""
            sourceSize.width: 600
            visible: root.peeked?.picture ?? false
            width: parent.width
            y: 36
        }
        Flickable {
            boundsBehavior: Flickable.StopAtBounds
            clip: true
            contentHeight: words.implicitHeight
            height: picture.height
            visible: !picture.visible
            width: parent.width
            y: 36

            Label {
                id: words

                size: 11
                text: !root.peeked ? "" : root.peeked.kind === "file" ? root.about?.text ?? "" : root.peeked.text.slice(0, 20000)
                verticalAlignment: Text.AlignTop
                width: parent.width
                wrapMode: Text.Wrap
            }
        }
        Column {
            id: below

            spacing: 6
            width: parent.width
            y: parent.height - height

            Label {
                color: Theme.second
                height: visible ? 16 : 0
                size: 10
                text: [root.about?.size, root.about?.changed].filter(part => part).join(" · ")
                visible: root.about !== null
                width: parent.width
            }
            Flow {
                spacing: 4
                visible: !!root.peeked && root.peeked.uri !== "" && !root.peeked.missing
                width: parent.width

                Told {
                    text: qsTr("Open")
                    tip: root.about ? qsTr("Open with its app") : qsTr("Open the link in the browser")
                    width: 66

                    onClicked: Qt.openUrlExternally(root.peeked.uri)
                }
                Told {
                    text: qsTr("Zip")
                    tip: qsTr("Make a zip of it and put that on the shelf")
                    visible: root.about !== null
                    width: 50

                    onClicked: Ui.zip([root.peeked.path], Ui.shelf.folder)
                }
                Told {
                    text: qsTr("Half size")
                    tip: qsTr("Make a copy with half the width and height")
                    visible: root.peeked?.picture ?? false
                    width: 80

                    onClicked: root.made(Ui.convertImage(root.peeked.path, Ui.shelf.folder, "", 2))
                }
                Told {
                    text: "PNG"
                    tip: qsTr("Make a PNG copy and put it on the shelf")
                    visible: (root.peeked?.picture ?? false) && !/\.png$/i.test(root.peeked?.path ?? "")
                    width: 50

                    onClicked: root.made(Ui.convertImage(root.peeked.path, Ui.shelf.folder, "png", 1))
                }
                Told {
                    text: "JPEG"
                    tip: qsTr("Make a JPEG copy and put it on the shelf")
                    visible: (root.peeked?.picture ?? false) && !/\.jpe?g$/i.test(root.peeked?.path ?? "")
                    width: 54

                    onClicked: root.made(Ui.convertImage(root.peeked.path, Ui.shelf.folder, "jpg", 1))
                }
            }
        }
    }

    Label {
        color: Theme.fileInk
        height: 32
        horizontalAlignment: Text.AlignHCenter
        size: 11
        text: root.trouble
        visible: text !== ""
        width: parent.width - 24
        wrapMode: Text.Wrap
        x: 12
        y: footer.y - height
    }

    Column {
        id: footer

        spacing: 6
        width: parent.width - 16
        x: 8
        y: parent.height - height - 8

        Told {
            id: share

            readonly property var held: root.peeked ? [root.peeked] : root.isTicking ? root.ticked : root.items.filter(item => !item.missing)

            height: 32
            text: qsTr("Send to a device")
            tip: qsTr("Send the chosen ones to a phone or another computer, or everything that is here. They stay on the shelf")
            visible: Ui.share.mode !== undefined && held.length > 0
            width: footer.width

            onClicked: {
                Ui.call({
                    do: "shareheld",
                    ids: held.map(item => item.id)
                });
                root.tickedIds = [];
                Ui.hideShelf();
            }
        }
        // What a drag of a file does.
        Row {
            spacing: 4
            visible: root.files.length > 0 && !root.peeked

            Told {
                strong: !root.moving
                text: qsTr("Copy")
                tip: qsTr("Dragging a file out copies it. The original stays")
                width: (footer.width - 4) / 2

                onClicked: root.moving = false
            }
            Told {
                strong: root.moving
                text: qsTr("Move")
                tip: qsTr("Dragging a file out moves it, and it leaves the shelf")
                width: (footer.width - 4) / 2

                onClicked: root.moving = true
            }
        }
        Row {
            spacing: 4
            visible: (root.isTicking || root.together.length > 1) && !root.peeked

            Rectangle {
                color: Theme.over(0.08)
                height: 40
                radius: Theme.round(12)
                width: footer.width - (pack.visible ? pack.width + 4 : 0) - (off.visible ? off.width + 4 : 0)

                Label {
                    anchors.fill: parent
                    anchors.margins: 6
                    horizontalAlignment: Text.AlignHCenter
                    size: 12
                    text: root.isTicking ? qsTr("Drag the %1 chosen").arg(root.ticked.length) : (root.moving ? qsTr("Drag all %1 files to move them") : qsTr("Drag all %1 files and links")).arg(root.together.length)
                    weight: 600
                }
                Carried {
                    held: root.isTicking ? root.ticked : root.together
                }
            }
            Told {
                id: pack

                readonly property var held: root.isTicking ? root.files.filter(item => root.tickedIds.includes(item.id)) : root.files

                height: 40
                text: root.isTicking ? qsTr("Zip") : qsTr("Zip all")
                tip: root.isTicking ? qsTr("Pack the chosen files into one zip and put it on the shelf") : qsTr("Pack all files into one zip and put it on the shelf")
                visible: held.length > (root.isTicking ? 0 : 1)
                width: root.isTicking ? 50 : 74

                onClicked: {
                    Ui.zip(held.map(item => item.path), Ui.shelf.folder);
                    root.tickedIds = [];
                }
            }
            Told {
                id: off

                height: 40
                text: qsTr("Take off")
                tip: qsTr("Take the chosen ones off the shelf. Files are not deleted")
                visible: root.isTicking
                width: 78

                onClicked: Ui.call({
                    do: "shelfremove",
                    ids: root.tickedIds
                })
            }
        }
    }

    Rectangle {
        anchors.fill: parent
        anchors.margins: 8
        border.color: Theme.focus
        border.width: 2
        color: Theme.fade(Theme.glass, 0.9)
        radius: Theme.round(12)
        visible: drop.containsDrag

        Label {
            anchors.fill: parent
            horizontalAlignment: Text.AlignHCenter
            size: 15
            text: qsTr("Drop to add")
            weight: 700
        }
    }

    Timer {
        id: pause

        interval: 400

        onTriggered: {
            const button = root.pointed;
            if (!button?.visible)
                return;
            // Below the button, or above it where there is no room.
            const at = button.mapToItem(root, button.width / 2, 0);
            tooltip.x = Math.max(6, Math.min(at.x - tooltip.width / 2, root.width - tooltip.width - 6));
            const below = at.y + button.height + 6;
            tooltip.y = below + tooltip.height > root.height - 6 ? at.y - tooltip.height - 6 : below;
            tooltip.visible = true;
        }
    }
    Rectangle {
        id: tooltip

        color: Theme.strong
        height: explained.implicitHeight + 10
        radius: Theme.round(8)
        visible: false
        width: explained.width + 16

        Label {
            id: explained

            color: Theme.strongInk
            horizontalAlignment: Text.AlignHCenter
            size: 11
            text: root.pointed?.tip ?? ""
            width: Math.min(implicitWidth, 220)
            wrapMode: Text.Wrap
            x: 8
            y: 5
        }
    }
}
