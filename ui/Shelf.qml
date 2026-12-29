import QtQuick
import Vstack

// The shelf: a small window that stays on top. It holds what is dropped on it until that is dragged out again.
Rectangle {
    id: root

    readonly property var items: Ui.shelf.items ?? []
    readonly property var tabs: Ui.shelf.tabs ?? []
    readonly property var files: items.filter(item => item.kind === "file" && !item.missing)
    // What can leave together: the files and addresses that are still there. Only files can be moved.
    readonly property var together: items.filter(item => item.uri && !item.missing && (!moving || item.kind === "file"))
    // Whether a drag takes files away from where they are, not copies of them.
    property bool moving: false
    property var movedIds: []
    // The item that is looked at, and what a look at its file showed.
    property int peekedId: -1
    readonly property var peeked: items.find(item => item.id === peekedId) ?? null
    readonly property var about: peeked && peeked.kind === "file" && !peeked.missing ? Ui.peek(peeked.path) : null
    property string trouble
    // The button under the mouse or with the keyboard. What it does is shown beside it after a moment.
    property Item pointed

    function point(button: Item, on: bool): void {
        if (on)
            pointed = button;
        else if (pointed === button)
            pointed = null;
    }
    function carriedBy(item: var): var {
        if (item.kind === "text")
            return {"text/plain": item.text};
        if (item.kind === "link")
            return {"text/uri-list": item.uri + "\r\n", "text/plain": item.text};
        return {"text/uri-list": item.uri + "\r\n"};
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
    // After a drag to move: what is gone from its place leaves the shelf.
    function dragged(ids: var): void {
        movedIds = ids;
        moved.restart();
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

        interval: 1500

        onTriggered: Ui.call({
            do: "shelfmoved",
            ids: root.movedIds
        })
    }

    // What is dragged out of the window.
    component Carried: Item {
        id: carried

        property var mimeData: ({})
        property var ids: []
        property bool isFiles: false
        property bool draggable: true
        readonly property int action: root.moving && isFiles ? Qt.MoveAction : Qt.CopyAction

        anchors.fill: parent
        Drag.dragType: Drag.Automatic
        Drag.mimeData: carried.mimeData
        // Only one of the two, or a file manager picks for itself and moves what should be copied.
        Drag.proposedAction: carried.action
        Drag.supportedActions: carried.action

        Drag.onDragFinished: {
            if (carried.action === Qt.MoveAction)
                root.dragged(carried.ids);
        }

        DragHandler {
            enabled: carried.draggable
            target: null

            onActiveChanged: {
                if (!active)
                    carried.Drag.active = false;
                else
                    carried.parent.grabToImage(result => {
                        carried.Drag.imageSource = result.url;
                        carried.Drag.active = true;
                    });
            }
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

    DropArea {
        id: drop

        anchors.fill: parent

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
        text: qsTr("Click to preview, drag out to use")
        visible: root.items.length > 0 && !root.peeked
        width: parent.width - 32
        x: 16
        y: 78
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
        model: root.items
        visible: !root.peeked
        width: parent.width - 16
        x: 8
        y: 100

        delegate: FocusScope {
            id: tile

            required property var modelData
            readonly property bool isFile: modelData.kind === "file"

            Accessible.name: modelData.name
            activeFocusOnTab: true
            height: grid.cellHeight
            width: grid.cellWidth

            Keys.onReturnPressed: root.peekedId = modelData.id
            Keys.onSpacePressed: root.peekedId = modelData.id

            HoverHandler {
                id: hover
            }
            Rectangle {
                id: card

                anchors.fill: parent
                anchors.margins: 4
                border.color: tile.activeFocus ? Theme.focus : Theme.strong
                border.width: tile.activeFocus || tile.modelData.pinned ? 2 : 0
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
                        path: tile.modelData.kind === "link" ? "M7 9 9 7M6.500 5 8 3.500a3 3 0 0 1 4.500 4.500L11 9.500M9.500 11 8 12.500A3 3 0 0 1 3.500 8L5 6.500" : "M4 2h5l3 3v9H4zM9 2v3h3"
                        size: 34
                        stroke: 1
                        visible: tile.modelData.kind !== "text" && !tile.modelData.picture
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

                draggable: !tile.modelData.missing
                ids: [tile.modelData.id]
                isFiles: tile.isFile
                mimeData: root.carriedBy(tile.modelData)

                TapHandler {
                    onTapped: point => {
                        if (!buttons.contains(buttons.mapFromItem(taken, point.position)))
                            root.peekedId = tile.modelData.id;
                    }
                }
            }
            Rectangle {
                id: buttons

                anchors.horizontalCenter: parent.horizontalCenter
                color: Theme.fade(Theme.glass, 0.92)
                height: actions.height + 4
                // Not hidden, so that the keyboard reaches them.
                opacity: hover.hovered || tile.activeFocus ? 1 : 0
                radius: Theme.round(height / 2)
                width: actions.width + 4
                y: 14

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
                            id: tile.modelData.id
                        })
                    }
                    Action {
                        name: qsTr("Copy")
                        path: "M5 5h8v9H5zM3 11V2h8"
                        tip: qsTr("Copy to the clipboard")
                        visible: (Ui.shelf.canCopy ?? false) && !tile.modelData.missing

                        onClicked: Ui.call({
                            do: "shelfcopy",
                            id: tile.modelData.id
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
                        tip: tile.isFile ? qsTr("Take off the shelf. The file is not deleted") : qsTr("Take off the shelf")

                        onClicked: Ui.call({
                            do: "shelfremove",
                            id: tile.modelData.id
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
            visible: root.together.length > 1 && !root.peeked

            Rectangle {
                color: Theme.over(0.08)
                height: 40
                radius: Theme.round(12)
                width: footer.width - (pack.visible ? pack.width + 4 : 0)

                Label {
                    anchors.fill: parent
                    anchors.margins: 6
                    horizontalAlignment: Text.AlignHCenter
                    size: 12
                    text: (root.moving ? qsTr("Drag all %1 files to move them") : qsTr("Drag all %1 files and links")).arg(root.together.length)
                    weight: 600
                }
                Carried {
                    ids: root.together.map(item => item.id)
                    isFiles: root.together.every(item => item.kind === "file")
                    mimeData: ({
                            "text/uri-list": root.together.map(item => item.uri).join("\r\n") + "\r\n"
                        })
                }
            }
            Told {
                id: pack

                height: 40
                text: qsTr("Zip all")
                tip: qsTr("Pack all files into one zip and put it on the shelf")
                visible: root.files.length > 1
                width: 74

                onClicked: Ui.zip(root.files.map(item => item.path), Ui.shelf.folder)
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
