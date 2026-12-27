import QtQuick
import Vstack

// The search box, the tabs and the clips, or the actions for one of them.
Glass {
    id: panel

    // What the Rust side told: tab, empty and clearable.
    required property var info
    // In minutes. See Footer.qml.
    required property int pause
    // What was removed and can be brought back: see Footer.qml.
    required property int undoable
    // Whether an update has to be finished: see Footer.qml.
    required property bool outdated
    required property bool previewed
    // Hears about keys before the search box.
    required property Item keyTarget
    // Whether changes are visible, so they should move.
    required property bool live
    property int selected: 0
    // How far the clips are scrolled.
    property real offset: 0
    property bool acting: false
    // A key is held. The list jumps then: an animation that starts again each time falls behind.
    property bool held: false
    property alias action: actions.current
    readonly property alias actions: actions.names
    readonly property alias query: input.text
    readonly property int count: Ui.rows.count
    readonly property var current: Ui.rows.revision >= 0 && selected < count ? Ui.rows.get(selected) : null
    readonly property int fullHeight: acting ? 102 + 38 * actions.names.length : info.empty ? (undoable ? 370 : 340) : Theme.clipsY + Math.max(Theme.pitch, Math.min(Ui.rows.height, Theme.clipsHeight)) + Theme.footerHeight
    readonly property var tabs: [qsTr("All"), qsTr("Text"), qsTr("Code"), qsTr("Links"), qsTr("Images"), qsTr("Files"), qsTr("Pinned")]
    readonly property var tabColors: [Theme.strong, Theme.strong, Theme.code, Theme.link, Theme.image, Theme.file, Theme.strong]
    readonly property var tabInks: [Theme.strong, Theme.strong, Theme.codeInk, Theme.linkInk, Theme.imageInk, Theme.fileInk, Theme.strong]
    readonly property var places: Theme.design.places
    readonly property var tabWidths: [32, 38, 42, 44, 56, 44, 56]

    function tabX(tab: int): int {
        return tabWidths.slice(0, tab).reduce((sum, width) => sum + width, 8);
    }

    signal dismissed
    signal searched(string text)
    signal tabPicked(int tab)
    signal clearClicked
    signal pauseClicked
    signal settingsClicked
    signal restartClicked
    signal selectedByMouse
    signal keepClicked
    signal resumeClicked
    signal undoClicked
    signal startClicked
    signal unorderClicked
    // part is "order", "clip", "preview" or "actions".
    signal clipClicked(int index, string part)
    signal pasteClicked
    signal previewClicked
    signal actionsClicked
    signal backClicked
    signal actionPicked(string name)
    // The clips just appeared and fan out.
    signal fanned

    function clear(): void {
        input.clear();
    }
    function takeKeys(): void {
        input.forceActiveFocus();
    }
    // Whether Delete has nothing to delete in the search.
    function isAtEnd(): bool {
        return input.cursorPosition === input.length && !input.selectedText;
    }

    height: fullHeight
    width: Theme.panelWidth

    Component.onCompleted: Ui.rows.setSizes(Theme.pitch, Theme.dayHeight)
    onOffsetChanged: Ui.rows.look(offset)

    Behavior on height {
        enabled: panel.live

        NumberAnimation {
            duration: Theme.time(320)
            easing.bezierCurve: Theme.panelCurve
        }
    }

    // One goes before the other comes.
    property real screen: acting ? 1 : 0

    Behavior on screen {
        enabled: panel.live

        NumberAnimation {
            duration: Theme.time(220)
            easing.bezierCurve: Theme.ease
        }
    }

    // Clicks beside the buttons stay here.
    MouseArea {
        anchors.fill: parent
        hoverEnabled: true
    }
    Item {
        id: list

        anchors.fill: parent
        opacity: 1 - panel.screen / 0.6
        visible: opacity > 0

        Part {
            readonly property string title: Ui.appName === "" ? "" : "Vstack"

            function dismiss(): void {
                panel.dismissed();
            }

            active: Theme.design.bar
            height: 28
            part: "caption"
            width: parent.width
        }
        Part {
            // The buttons are gone then, so there is more room for it.
            readonly property bool typed: input.text !== ""

            height: Theme.clipsY
            part: "field"
            width: parent.width
        }
        Part {
            height: clips.height + 4
            part: "well"
            visible: panel.count > 0
            width: Theme.clipWidth + 4
            x: 6
            y: Theme.clipsY - 2
        }
        Icon {
            color: Theme.hint
            visible: Theme.design.searchIcon
            path: "M12.2 7.4a4.8 4.8 0 1 1-9.6 0a4.8 4.8 0 0 1 9.6 0zM11.2 11.2 14.9 14.9"
            stroke: 1.7
            x: panel.places.icon[0]
            y: panel.places.icon[1]
        }
        Label {
            color: Theme.hint
            height: panel.places.text[2]
            size: panel.places.size
            text: qsTr("Search clipboard")
            visible: !input.text && !input.preeditText
            x: panel.places.text[0]
            y: panel.places.text[1]
        }
        Input {
            id: input

            Accessible.name: qsTr("Search clipboard")
            Accessible.role: Accessible.EditableText
            Keys.forwardTo: [panel.keyTarget]
            clip: true
            color: Theme.main
            focus: true
            font.family: Theme.sans
            font.pixelSize: Theme.px(panel.places.size)
            horizontalAlignment: Theme.rtl ? Text.AlignRight : undefined
            height: panel.places.text[2] // Arabic letters need more than Latin ones
            selectByMouse: true
            selectedTextColor: Theme.dark
            selectionColor: Theme.link
            // The buttons make room for what is typed.
            width: Theme.panelWidth - (input.text ? 16 : 128) - x
            x: panel.places.text[0]
            y: panel.places.text[1]

            cursorDelegate: Item {
                visible: input.cursorVisible
                opacity: Theme.design.cursor > 2 ? 0.55 : 1
                width: Theme.design.cursor

                Rectangle {
                    color: Theme.main
                    height: 18
                    width: Theme.design.cursor
                    y: (input.height - height) / 2 - input.cursorRectangle.y
                }
            }

            transform: Flip {
                item: input
            }

            onTextEdited: panel.searched(text)
        }
        MouseArea {
            acceptedButtons: Qt.NoButton
            cursorShape: Qt.IBeamCursor
            height: input.height
            width: input.width
            x: input.x
            y: input.y
        }

        // Tabs
        Part {
            height: tabMark.height
            part: "track"
            width: Theme.clipWidth
            x: 8
            y: tabMark.y
        }
        Rectangle {
            id: tabMark

            color: ownMark.isOwn ? "transparent" : panel.tabColors[panel.info.tab]
            height: panel.places.tabs[1]
            radius: Theme.round(13)
            width: panel.tabWidths[panel.info.tab]
            x: panel.tabX(panel.info.tab)
            y: panel.places.tabs[0]

            Part {
                id: ownMark

                anchors.fill: parent
                part: "thumb"
            }

            Behavior on color {
                enabled: panel.live

                ColorAnimation {
                    duration: Theme.time(200)
                }
            }
            Behavior on x {
                enabled: panel.live

                NumberAnimation {
                    duration: Theme.time(240)
                    easing.bezierCurve: Theme.highlightCurve
                }
            }
            Behavior on width {
                enabled: panel.live

                NumberAnimation {
                    duration: Theme.time(240)
                    easing.bezierCurve: Theme.highlightCurve
                }
            }
        }
        Repeater {
            model: panel.tabs

            Pill {
                required property int index
                required property string modelData

                Accessible.role: Accessible.PageTab
                backHover: "transparent"
                height: panel.places.tabs[1]
                ink: panel.info.tab === index ? ownMark.isOwn ? Theme.thumbInk : Theme.inkOn(panel.tabColors[index]) : panel.tabInks[index]
                size: 11
                text: modelData
                width: panel.tabWidths[index]
                x: panel.tabX(index)
                y: panel.places.tabs[0]

                onClicked: panel.tabPicked(index)
            }
        }
        Pill {
            Accessible.name: qsTr("Settings")
            backHover: Theme.quiet
            height: 26
            visible: !input.text
            width: 26
            x: 202
            y: panel.places.buttons

            onClicked: panel.settingsClicked()

            Icon {
                anchors.centerIn: parent
                color: Theme.second
                path: "M2 4.500h6M12 4.500h2M12 4.500a2 2 0 1 1-4 0a2 2 0 0 1 4 0zM2 11.500h2M8 11.500h6M8 11.500a2 2 0 1 1-4 0a2 2 0 0 1 4 0z"
                stroke: 1.5
            }
        }
        Pill {
            Accessible.name: qsTr("Pause for 10 minutes")
            backHover: Theme.quiet
            height: 26
            visible: panel.pause < 0 && !input.text
            width: 26
            x: 230
            y: panel.places.buttons

            onClicked: panel.pauseClicked()

            Icon {
                anchors.centerIn: parent
                color: Theme.second
                path: "M5 3.5v9M11 3.5v9"
                stroke: 1.6
            }
        }
        Pill {
            backHover: Theme.quiet
            height: 26
            ink: Theme.second
            size: 11
            text: qsTr("Clear all")
            visible: panel.info.clearable && !input.text
            width: 62
            x: 258
            y: panel.places.buttons

            onClicked: panel.clearClicked()
        }

        // Clips
        Item {
            id: clips

            property real scroll: panel.offset

            clip: true
            height: Math.max(0, panel.height - Theme.clipsY - Theme.footerHeight)
            width: Theme.clipWidth
            x: 8
            y: Theme.clipsY

            // Moves just like the highlight, so that stays on its clip.
            Behavior on scroll {
                enabled: panel.live && !panel.held

                NumberAnimation {
                    duration: Theme.time(240)
                    easing.bezierCurve: Theme.highlightCurve
                }
            }

            Rectangle {
                id: highlight

                color: mark.isOwn ? "transparent" : Theme.chosen(panel.current)
                height: Theme.clipHeight
                radius: Theme.round(12)
                visible: panel.count > 0
                width: Theme.clipWidth
                // Never outside the list, not even on a long way.
                y: Math.max(0, Math.min(place - clips.scroll, clips.height - height))

                property real place: Ui.rows.revision >= 0 ? Ui.rows.top(panel.selected) : 0

                Part {
                    id: mark

                    readonly property color color: Theme.chosen(panel.current)

                    anchors.fill: parent
                    part: "highlight"
                }

                Behavior on color {
                    enabled: panel.live && highlight.visible && !panel.held

                    ColorAnimation {
                        duration: Theme.time(200)
                    }
                }
                Behavior on place {
                    enabled: panel.live && highlight.visible && !panel.held

                    NumberAnimation {
                        duration: Theme.time(240)
                        easing.bezierCurve: Theme.highlightCurve
                    }
                }
            }
            Repeater {
                model: Ui.rows

                Loader {
                    id: row

                    required property var copy
                    readonly property int index: copy.index
                    property real place: copy.top
                    // How far it still is from its place while the clips fan out.
                    property real behind: 0

                    // There may be hundreds, so only those in view exist.
                    active: y > -Theme.pitch && y < Theme.clipsHeight
                    y: place - behind - clips.scroll

                    sourceComponent: Clip {
                        adding: row.index === mouse.adding
                        chosen: row.index === panel.selected
                        copy: row.copy
                        previewed: chosen && panel.previewed
                    }

                    // The day, above its first clip.
                    Label {
                        color: Theme.second
                        height: Theme.dayHeight - 4
                        size: 11
                        text: row.copy.day
                        visible: text && row.y > -Theme.pitch && row.y < Theme.clipsHeight + Theme.dayHeight
                        weight: 600
                        x: 8
                        y: -Theme.dayHeight
                    }

                    Behavior on place {
                        enabled: panel.live

                        NumberAnimation {
                            duration: Theme.time(320)
                            easing.bezierCurve: Theme.clipCurve
                        }
                    }

                    Component.onCompleted: if (panel.live && !Theme.calm)
                        appear.start()

                    NumberAnimation on opacity {
                        id: appear

                        duration: 200
                        easing.bezierCurve: Theme.ease
                        from: 0
                        running: false
                        to: 1
                    }
                    Connections {
                        function onFanned(): void {
                            if (!row.active || Theme.calm)
                                return;
                            // Readable from the first frame, a little too close together.
                            row.behind = 4 * row.index;
                            fan.restart();
                        }

                        target: panel
                    }
                    SequentialAnimation {
                        id: fan

                        PauseAnimation {
                            duration: 12 * Math.max(0, row.index) // below 0 once it is removed
                        }
                        NumberAnimation {
                            duration: 320
                            easing.bezierCurve: Theme.clipCurve
                            property: "behind"
                            target: row
                            to: 0
                        }
                    }
                }
            }
            MouseArea {
                id: mouse

                function spot(y: real): int {
                    const index = Ui.rows.at(panel.offset + y);
                    return panel.offset + y < Ui.rows.top(index) + Theme.clipHeight ? index : -1;
                }
                function part(x: real): string {
                    return x < 40 ? "order" : x < 250 ? "clip" : x < 282 ? "preview" : "actions";
                }
                // The clip whose icon is below the mouse.
                property int adding: -1
                property int pressedIndex: -1
                property string pressedPart

                anchors.fill: parent
                hoverEnabled: true

                onExited: adding = -1
                // Only a mouse that moves selects, not a list that moves under it.
                onPositionChanged: event => {
                    const index = spot(event.y);
                    adding = part(event.x) === "order" ? index : -1;
                    if (index >= 0 && !panel.previewed) {
                        panel.selected = index;
                        panel.selectedByMouse();
                    }
                }
                onPressed: event => {
                    pressedIndex = spot(event.y);
                    pressedPart = part(event.x);
                }
                onReleased: event => {
                    if (pressedIndex >= 0 && containsMouse && spot(event.y) === pressedIndex && part(event.x) === pressedPart)
                        panel.clipClicked(pressedIndex, pressedPart);
                }
            }
        }
        Label {
            color: Theme.second
            height: 20
            horizontalAlignment: Text.AlignHCenter
            text: qsTr("Nothing matches. Try another word or tab.")
            visible: panel.count === 0 && !panel.info.empty
            width: Theme.clipWidth
            x: 8
            y: Theme.clipsY + 12
        }
        Item {
            visible: panel.info.empty

            Repeater {
                model: [[Theme.code, 0.2], [Theme.link, 0.16], [Theme.text, 0.09], [Theme.file, 0.07]]

                Rectangle {
                    required property int index
                    required property var modelData

                    color: Theme.fade(modelData[0], modelData[1])
                    height: 34
                    radius: Theme.round(12)
                    width: Theme.panelWidth - 40
                    x: 20
                    y: Theme.clipsY + 4 + 39 * index
                }
            }
            Label {
                height: 26
                size: 18
                text: qsTr("Nothing copied yet")
                weight: 600
                x: 20
                y: 250
            }
            Label {
                color: Theme.second
                lineHeight: 20
                lineHeightMode: Text.FixedHeight
                size: 13
                text: qsTr("Copy some text, an image or a file and it will appear here.")
                width: 270
                wrapMode: Text.Wrap
                x: 20
                y: 278
            }
        }
        Footer {
            hasClips: panel.count > 0
            ordered: panel.info.ordered
            outdated: panel.outdated
            pause: panel.pause
            undoable: panel.undoable
            y: panel.height - height

            onActionsClicked: panel.actionsClicked()
            onKeepClicked: panel.keepClicked()
            onPasteClicked: panel.pasteClicked()
            onPreviewClicked: panel.previewClicked()
            onRestartClicked: panel.restartClicked()
            onResumeClicked: panel.resumeClicked()
            onStartClicked: panel.startClicked()
            onUndoClicked: panel.undoClicked()
            onUnorderClicked: panel.unorderClicked()
        }
    }
    Actions {
        id: actions

        anchors.fill: parent
        copy: panel.current
        enabled: panel.acting
        opacity: (panel.screen - 0.3) / 0.7
        visible: opacity > 0

        onBack: panel.backClicked()
        onPicked: name => panel.actionPicked(name)
    }
}
