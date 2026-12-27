import QtQuick
import QtQuick.Effects
import QtQuick.Shapes
import Vstack
import "honey.mjs" as Honey

// The window beside the list that shows one clip in full. It drips out of the list like honey.
// x = 0 is the edge of the list that it comes from, and y = 0 is the top of the list.
Item {
    id: preview

    property bool open: false
    // From 0 to 1 while it opens.
    property real progress: 0
    // Whether it opens to the left of the list.
    property bool mirrored: false
    // Where the clip that it comes out of is, from the first visible one.
    property real clipY: 0
    // What to show: see `preview` in main.rs.
    property var shown: null
    property var copy: null
    property var lines: []
    // Whether an image is shown in its real size.
    property bool zoomed: false
    property bool moves: true
    // Hears about keys before the editor.
    property Item keyTarget
    // Whether the text is changed before it is pasted, and the clip that it was at first.
    property bool editing: false
    property string editedId
    readonly property alias edited: editor.text
    readonly property color accent: Theme.solid(copy)
    readonly property int windowX: mirrored ? -Theme.previewGap - width : Theme.previewGap
    readonly property bool done: progress >= 1
    // From 0 to 1 while the drop turns into glass. By then it is a single shape without a tail.
    readonly property real settled: Math.max(0, (progress - 0.86) / 0.14)

    signal closeClicked
    signal openClicked
    signal editClicked
    signal cancelClicked
    signal showClicked
    signal pasteClicked
    signal valueClicked(string text)
    signal dragged(real x, real y)

    function edit(id: string, text: string): void {
        editedId = id;
        editor.text = text;
        editor.cursorPosition = 0;
        field.contentY = 0;
        editing = true;
        editor.forceActiveFocus();
    }

    // Close at once.
    function reset(): void {
        moves = false;
        open = editing = false;
        editor.clear();
        progress = 0;
        moves = true;
    }
    function scrollToStart(): void {
        prose.contentY = 0;
        code.contentX = 0;
        code.positionViewAtBeginning();
    }
    function toggleLine(index: int): void {
        lines = lines.includes(index) ? lines.filter(line => line !== index) : [...lines, index];
    }

    height: Theme.panelHeight
    visible: progress > 0
    width: Theme.previewWidth

    // Linear, and backwards from wherever it is if it is reversed.
    Behavior on progress {
        enabled: preview.moves

        NumberAnimation {
            id: drip
        }
    }

    onOpenChanged: {
        drip.duration = Theme.time(open ? 380 * (1 - progress) : 200 * progress);
        progress = open ? 1 : 0;
    }

    Glass {
        anchors.fill: parent
        at: Qt.point(preview.x, preview.y)
        visible: preview.done
        x: 0
    }
    Shadow {
        anchors.fill: parent
        // Mostly at the end. The drop doesn't cover all of its place before.
        opacity: preview.settled * preview.settled
        visible: !preview.done && opacity > 0
    }
    // The drop. The list would show it through its glass, so it is cut off there.
    Item {
        id: cut

        clip: true
        height: Theme.panelHeight + 40
        // Not in the colour of the drop: that is also the mask of what is on it.
        opacity: 1 - (1 - Theme.glassOpacity) * preview.settled
        visible: !preview.done
        width: Theme.previewGap + Theme.previewWidth + 24
        x: (preview.mirrored ? -width : 0) - preview.windowX
        y: -20

        Item {
            id: drop

            // The body, and up to three smaller shapes.
            readonly property var parts: preview.visible && !preview.done ? Honey.honey(preview.progress, 20 + Theme.clipsY + Theme.clipHeight / 2 + preview.clipY, Theme.previewWidth, Theme.panelHeight, Theme.radius).split("M").slice(1) : []

            anchors.fill: parent
            layer.enabled: cut.visible

            Shape {
                anchors.fill: parent
                preferredRendererType: Shape.CurveRenderer

                transform: Scale {
                    origin.x: cut.width / 2
                    xScale: preview.mirrored ? -1 : 1
                }

                // The parts overlap on purpose.
                HoneyPart {
                    index: 0
                }
                HoneyPart {
                    index: 1
                }
                HoneyPart {
                    index: 2
                }
                HoneyPart {
                    index: 3
                }
            }
        }
    }
    component HoneyPart: ShapePath {
        required property int index

        fillColor: {
            const amount = Math.max(0, Math.min(1, (preview.progress - 0.3) / 0.42));
            const mix = (from, to) => from + (to - from) * amount;
            return Qt.rgba(mix(preview.accent.r, Theme.glass.r), mix(preview.accent.g, Theme.glass.g), mix(preview.accent.b, Theme.glass.b), 1);
        }
        strokeWidth: -1

        PathSvg {
            path: index < drop.parts.length ? "M" + drop.parts[index] : ""
        }
    }

    // It is in its place from the start, and the drop uncovers it.
    Item {
        height: cut.height
        layer.enabled: !preview.done
        opacity: preview.done ? 1 : (preview.progress - 0.5) / 0.2
        visible: opacity > 0
        width: cut.width
        x: cut.x
        y: cut.y

        layer.effect: MultiEffect {
            maskEnabled: true
            maskSource: drop
            maskSpreadAtMin: 1
            maskThresholdMin: 0.5
        }

        Item {
            id: window

            enabled: preview.open
            height: preview.height
            width: preview.width
            x: -cut.x
            y: 20

            transform: Flip {
                item: window
            }

            Rectangle {
                anchors.fill: parent
                border.color: Theme.over(0.13)
                color: "transparent"
                radius: Theme.radius
                visible: !preview.done
            }
            MouseArea {
                anchors.fill: parent
                hoverEnabled: true
            }

            // Header
            MouseArea {
                property point grip

                height: 52
                width: parent.width

                onPositionChanged: event => preview.dragged((event.x - grip.x) * (Theme.rtl ? -1 : 1), event.y - grip.y)
                onPressed: event => grip = Qt.point(event.x, event.y)
            }
            Part {
                id: caption

                readonly property string title: preview.editing ? qsTr("Edit") : preview.shown?.title ?? ""

                function dismiss(): void {
                    preview.closeClicked();
                }

                active: Theme.design.bar
                height: 28
                part: "caption"
                width: parent.width
            }
            Rectangle {
                color: preview.accent
                visible: !Theme.design.bar
                height: 24
                radius: Theme.round(4)
                width: 8
                x: 18
                y: 14
            }
            Label {
                height: 18
                size: 14
                text: caption.title
                visible: !Theme.design.bar
                weight: 600
                x: 36
                y: 10
            }
            Label {
                color: Theme.second
                height: 15
                size: 11
                text: preview.editing ? qsTr("Enter pastes it, Shift+Enter starts a line") : preview.shown?.details ?? ""
                width: 270
                x: Theme.design.bar ? 12 : 36
                y: Theme.design.bar ? 30 : 28
            }
            Pill {
                Accessible.name: qsTr("Close preview")
                visible: !Theme.design.bar
                height: 36
                width: 36
                x: Theme.previewWidth - 46
                y: 8

                onClicked: preview.closeClicked()

                Icon {
                    anchors.centerIn: parent
                    path: "M3 3l10 10M13 3 3 13"
                    stroke: 1.7
                }
            }

            Rectangle {
                id: box

                readonly property string kind: preview.editing ? "edit" : preview.shown?.kind ?? ""

                color: kind === "color" ? preview.accent : well.isOwn ? "transparent" : Theme.over(0.06)
                height: Theme.panelHeight - 108
                radius: Theme.round(15)
                width: Theme.previewWidth - 20
                x: 10
                y: 52

                Part {
                    id: well

                    readonly property bool sunk: true

                    anchors.fill: parent
                    part: "well"
                    visible: box.kind !== "color"
                }

                Flickable {
                    id: prose

                    anchors.fill: parent
                    boundsBehavior: Flickable.StopAtBounds
                    clip: true
                    contentHeight: words.height + 32
                    visible: box.kind === "text" || box.kind === "link"

                    Text {
                        id: words

                        readonly property bool rtl: preview.shown?.rtl ?? false

                        color: Theme.main
                        font.family: Theme.sans
                        font.pixelSize: Theme.px(rtl ? 16 : 14)
                        lineHeight: rtl ? 27 : 22
                        lineHeightMode: Text.FixedHeight
                        text: prose.visible ? preview.shown.text : ""
                        textFormat: Text.PlainText
                        width: box.width - 32
                        wrapMode: Text.Wrap
                        x: 16
                        y: 16

                        transform: Flip {
                            item: words
                        }
                    }
                }
                Flickable {
                    id: field

                    anchors.fill: parent
                    boundsBehavior: Flickable.StopAtBounds
                    clip: true
                    contentHeight: editor.height + 32
                    visible: box.kind === "edit"

                    TextEdit {
                        id: editor

                        Accessible.name: qsTr("Edit")
                        Keys.forwardTo: [preview.keyTarget]
                        color: Theme.main
                        font.family: preview.copy?.kind === "code" ? Theme.mono : Theme.sans
                        font.pixelSize: preview.copy?.kind === "code" ? 12 : Theme.px(preview.copy?.rtl ? 16 : 14)
                        height: Math.max(implicitHeight, field.height - 32)
                        selectByMouse: true
                        selectedTextColor: Theme.dark
                        selectionColor: Theme.link
                        textFormat: TextEdit.PlainText
                        width: box.width - 32
                        wrapMode: TextEdit.Wrap
                        x: 16
                        y: 16

                        transform: Flip {
                            item: editor
                        }

                        // Follow the cursor.
                        onCursorRectangleChanged: {
                            const top = cursorRectangle.y, bottom = top + cursorRectangle.height + 32;
                            field.contentY = Math.max(bottom - field.height, Math.min(field.contentY, top), 0);
                        }
                    }
                }
                // A password or key, or what is too long for a QR code
                Label {
                    anchors.centerIn: parent
                    color: Theme.second
                    height: 40
                    horizontalAlignment: Text.AlignHCenter
                    lineHeight: 1.3
                    size: 12
                    text: visible ? preview.shown.text : ""
                    visible: box.kind === "secret" || box.kind === "qr"
                    width: 300
                }
                ListView {
                    id: code

                    anchors.fill: parent
                    boundsBehavior: Flickable.StopAtBounds
                    clip: true
                    contentWidth: Math.max(width, 56 + (preview.shown?.longest ?? 0) * 7.2)
                    flickableDirection: Flickable.HorizontalAndVerticalFlick
                    model: box.kind === "code" ? preview.shown.lines : []
                    visible: box.kind === "code"

                    // Code is always written from the left.
                    transform: Flip {
                        item: code
                    }
                    delegate: Item {
                        id: line

                        readonly property bool chosen: preview.lines.includes(index)
                        required property int index
                        required property string modelData

                        height: 22
                        width: code.contentWidth

                        Rectangle {
                            anchors.fill: parent
                            color: line.chosen ? Theme.fade(Theme.code, 0.24) : Theme.hover
                            visible: line.chosen || lineMouse.containsMouse
                        }
                        Text {
                            color: Theme.main
                            font.family: Theme.mono
                            font.pixelSize: 12
                            font.weight: 500
                            height: 22
                            text: Theme.paint(line.modelData)
                            textFormat: Text.StyledText
                            verticalAlignment: Text.AlignVCenter
                            x: 40
                        }
                        // The numbers stay in view, so the code goes under them.
                        Rectangle {
                            color: line.chosen ? Theme.lineChosen : Theme.lineBack
                            height: 22
                            visible: code.contentX > 0
                            width: 34
                            x: code.contentX
                        }
                        Text {
                            color: line.chosen ? Theme.codeInk : Theme.lineInk
                            font.family: Theme.mono
                            font.pixelSize: 12
                            font.weight: 500
                            height: 22
                            horizontalAlignment: Text.AlignRight
                            text: line.index + 1
                            verticalAlignment: Text.AlignVCenter
                            width: 28
                            x: code.contentX
                        }
                        MouseArea {
                            id: lineMouse

                            anchors.fill: parent
                            hoverEnabled: true

                            onClicked: preview.toggleLine(line.index)
                        }
                    }
                    footer: Item {
                        height: 10
                    }
                    header: Item {
                        height: 10
                    }
                }
                QrCode {
                    anchors.centerIn: parent
                    // The colour of the clip, if it is always a light one.
                    back: ["link", "code"].includes(preview.copy?.kind) ? preview.accent : "#f8f9fc"
                    height: width
                    pattern: preview.shown?.code ?? null
                    visible: box.kind === "qr" && !!pattern
                    width: Math.min(box.width, box.height) - 28
                }
                // An image, as large as fits or in its real size
                Flickable {
                    id: gallery

                    anchors.fill: parent
                    anchors.margins: 8
                    boundsBehavior: Flickable.StopAtBounds
                    clip: true
                    contentHeight: Math.max(height, picture.height)
                    contentWidth: Math.max(width, picture.width)
                    visible: !preview.editing && !!preview.shown?.picture

                    // Whether it is larger than what is shown of it.
                    readonly property bool shrunk: picture.implicitWidth >= Math.floor(width * picture.scaling) || picture.implicitHeight >= Math.floor(height * picture.scaling)

                    Picture {
                        id: picture

                        readonly property real scaling: Screen.devicePixelRatio

                        anchors.centerIn: parent
                        asynchronous: true
                        cache: false
                        height: implicitHeight / scaling
                        source: gallery.visible ? "image://picture/" + encodeURIComponent((preview.zoomed ? "full/" : "fit/") + preview.shown.picture) : ""
                        sourceSize: preview.zoomed ? undefined : Qt.size(gallery.width * scaling, gallery.height * scaling)
                        width: implicitWidth / scaling
                    }
                    Label {
                        anchors.centerIn: parent
                        color: Theme.second
                        text: qsTr("This image can't be shown")
                        visible: picture.status === Image.Error
                    }
                }
                ListView {
                    id: filed

                    anchors.fill: parent
                    boundsBehavior: Flickable.StopAtBounds
                    clip: true
                    model: visible ? preview.shown.files : []
                    visible: box.kind === "file" && !gallery.visible

                    delegate: Item {
                        id: file

                        required property var modelData

                        height: 44
                        width: filed.width

                        Picture {
                            height: 28
                            source: "image://app/" + encodeURIComponent(file.modelData.icon)
                            sourceSize: Qt.size(Math.ceil(28 * Screen.devicePixelRatio), Math.ceil(28 * Screen.devicePixelRatio))
                            width: 28
                            x: 14
                            y: 8
                        }
                        Label {
                            elide: Text.ElideMiddle
                            font.strikeout: file.modelData.gone
                            height: 18
                            text: file.modelData.name
                            weight: 500
                            width: parent.width - 68
                            x: 54
                            y: 5
                        }
                        Label {
                            color: file.modelData.gone ? Theme.file : Theme.second
                            elide: Text.ElideMiddle
                            height: 15
                            size: 11
                            text: file.modelData.about
                            width: parent.width - 68
                            x: 54
                            y: 23
                        }
                    }
                    footer: Item {
                        height: 8
                    }
                    header: Item {
                        height: 8
                    }
                }
                // How far it is scrolled
                Rectangle {
                    readonly property Flickable view: box.kind === "code" ? code : filed.visible ? filed : field.visible ? field : prose
                    readonly property real extent: view.contentHeight - view.height

                    color: Theme.over(0.45)
                    height: Math.max(30, box.height * box.height / (box.height + extent))
                    radius: Theme.round(2)
                    visible: !["color", "secret", "qr"].includes(box.kind) && !gallery.visible && extent > 1
                    width: 4
                    x: box.width - 9
                    y: 6 + (box.height - 12 - height) * (view.contentY - view.originY) / extent
                }
                Repeater {
                    model: box.kind === "color" ? preview.shown.values : []

                    Rectangle {
                        id: value

                        required property int index
                        required property string modelData

                        Accessible.name: qsTr("Paste") + " " + modelData
                        Accessible.role: Accessible.Button
                        color: Qt.rgba(0.051, 0.118, 0.196, valueMouse.containsMouse ? 0.7 : 0.55)
                        height: 40
                        radius: Theme.round(12)
                        width: box.width - 28
                        x: 14
                        y: box.height - 144 + 45 * index

                        Label {
                            anchors.fill: parent
                            anchors.leftMargin: 16
                            color: "#f3f5f7"
                            isCode: true
                            size: 13
                            text: value.modelData
                            weight: 500
                        }
                        Label {
                            anchors.fill: parent
                            anchors.rightMargin: 16
                            color: "#f3f5f7"
                            horizontalAlignment: Theme.end
                            size: 12
                            text: qsTr("Paste")
                            weight: 500
                        }
                        MouseArea {
                            id: valueMouse

                            anchors.fill: parent
                            hoverEnabled: true

                            onClicked: preview.valueClicked(value.modelData)
                        }
                    }
                }
            }

            Pill {
                back: preview.accent
                backHover: ink === Theme.dark ? Theme.fade("#ffffff", 0.12) : Theme.fade(Theme.dark, 0.12)
                height: 38
                ink: Theme.inkOn(preview.accent)
                size: 13
                text: preview.lines.length ? qsTr("Paste %n lines", "", preview.lines.length) : qsTr("Paste")
                weight: 600
                width: box.width - (more.visible ? 104 : 0) - (link.visible ? 104 : 0)
                x: 10
                y: Theme.panelHeight - 48

                onClicked: preview.pasteClicked()
            }
            Pill {
                id: link

                back: Theme.quiet
                height: 38
                size: 13
                text: qsTr("Open")
                visible: box.kind === "link"
                width: 98
                x: 148
                y: Theme.panelHeight - 48

                onClicked: preview.openClicked()
            }
            // What else can be done, if there is something
            Pill {
                id: more

                readonly property bool zooms: gallery.visible && (preview.zoomed || gallery.shrunk)
                readonly property string name: preview.editing ? qsTr("Cancel") : box.kind === "secret" ? qsTr("Show") : preview.lines.length ? qsTr("Clear lines") : zooms ? (preview.zoomed ? qsTr("Fit") : qsTr("Zoom in")) : ["text", "code", "link", "color"].includes(box.kind) ? qsTr("Edit") : ""

                back: Theme.quiet
                height: 38
                size: 13
                text: name
                visible: name.length > 0
                width: 98
                x: 252
                y: Theme.panelHeight - 48

                onClicked: {
                    if (name === qsTr("Cancel"))
                        preview.cancelClicked();
                    else if (name === qsTr("Show"))
                        preview.showClicked();
                    else if (name === qsTr("Edit"))
                        preview.editClicked();
                    else if (preview.lines.length)
                        preview.lines = [];
                    else
                        preview.zoomed = !preview.zoomed;
                }
            }
        }
    }
}
