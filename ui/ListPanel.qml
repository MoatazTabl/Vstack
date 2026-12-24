import QtQuick
import Vstack

// The search box, the tabs and the clips, or the actions for one of them.
Glass {
    id: panel

    // What the Rust side told: tab, empty and clearable.
    required property var info
    // In minutes. See Footer.qml.
    required property int pause
    required property bool previewed
    // Hears about keys before the search box.
    required property Item keyTarget
    // Whether changes are visible, so they should move.
    required property bool live
    property int selected: 0
    property int first: 0
    property bool acting: false
    property alias action: actions.current
    readonly property alias query: input.text
    readonly property int count: Ui.rows.count
    readonly property var current: Ui.rows.revision >= 0 && selected < count ? Ui.rows.get(selected) : null
    readonly property int fullHeight: acting ? 298 : info.empty ? 410 : Theme.clipsY + Math.max(1, Math.min(count, Theme.visibleClips)) * Theme.pitch + 54
    readonly property var tabs: ["All", "Text", "Code", "Links", "Pinned"]

    signal searched(string text)
    signal tabPicked(int tab)
    signal clearClicked
    signal pauseClicked
    signal keepClicked
    signal resumeClicked
    // part is "clip", "preview" or "actions".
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

        Icon {
            color: Theme.hint
            path: "M12.2 7.4a4.8 4.8 0 1 1-9.6 0a4.8 4.8 0 0 1 9.6 0zM11.2 11.2 14.9 14.9"
            stroke: 1.7
            x: 18
            y: 19
        }
        Label {
            color: Theme.hint
            height: 22
            size: 16
            text: "Search clipboard"
            visible: !input.text && !input.preeditText
            x: 47
            y: 16
        }
        TextInput {
            id: input

            Accessible.name: "Search clipboard"
            Accessible.role: Accessible.EditableText
            Keys.forwardTo: [panel.keyTarget]
            clip: true
            color: Theme.main
            focus: true
            font.family: Theme.sans
            font.pixelSize: 16
            height: 40 // Arabic letters need more than Latin ones
            selectByMouse: true
            selectedTextColor: Theme.dark
            selectionColor: Theme.link
            verticalAlignment: TextInput.AlignVCenter
            width: Theme.panelWidth - 67
            x: 47
            y: 7

            cursorDelegate: Item {
                visible: input.cursorVisible
                width: 1.5

                Rectangle {
                    color: Theme.main
                    height: 18
                    width: 1.5
                    y: (input.cursorRectangle.height - height) / 2
                }
            }

            onTextEdited: panel.searched(text)
        }
        MouseArea {
            acceptedButtons: Qt.NoButton
            cursorShape: Qt.IBeamCursor
            height: 40
            width: input.width
            x: 47
            y: 7
        }

        // Tabs
        Rectangle {
            color: ["#ffffff", "#ffffff", Theme.code, Theme.link, "#ffffff"][panel.info.tab]
            height: 30
            radius: 15
            width: 51
            x: 11 + 51 * panel.info.tab
            y: 54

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
        }
        Repeater {
            model: panel.tabs

            Pill {
                required property int index
                required property string modelData

                Accessible.role: Accessible.PageTab
                backHover: "transparent"
                height: 30
                ink: panel.info.tab === index ? Theme.dark : ["#ffffff", "#ffffff", Theme.code, Theme.link, "#ffffff"][index]
                text: modelData
                width: 51
                x: 11 + 51 * index
                y: 54

                onClicked: panel.tabPicked(index)
            }
        }
        Pill {
            Accessible.name: "Pause for 10 minutes"
            backHover: Theme.quiet
            height: 30
            visible: panel.pause < 0
            width: 30
            x: 270
            y: 54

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
            height: 30
            ink: Theme.second
            text: "Clear all"
            visible: panel.info.clearable
            width: 67
            x: 302
            y: 54

            onClicked: panel.clearClicked()
        }

        // Clips
        Item {
            id: clips

            property real scroll: panel.first * Theme.pitch

            clip: true
            height: Math.max(0, panel.height - Theme.clipsY - 54)
            width: 364
            x: 8
            y: Theme.clipsY

            Behavior on scroll {
                enabled: panel.live

                NumberAnimation {
                    duration: Theme.time(320)
                    easing.bezierCurve: Theme.clipCurve
                }
            }

            Rectangle {
                id: highlight

                color: Theme.solid(panel.current)
                height: 46
                radius: 14
                visible: panel.count > 0
                width: 364
                y: place - clips.scroll

                property real place: panel.selected * Theme.pitch

                Behavior on color {
                    enabled: panel.live && highlight.visible

                    ColorAnimation {
                        duration: Theme.time(200)
                    }
                }
                Behavior on place {
                    enabled: panel.live && highlight.visible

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
                    required property int index
                    property real place: index * Theme.pitch
                    // How far it still is from its place while the clips fan out.
                    property real behind: 0

                    // There may be hundreds, so only those in view exist.
                    active: y > -Theme.pitch && y < Theme.visibleClips * Theme.pitch
                    y: place - behind - clips.scroll

                    sourceComponent: Clip {
                        chosen: row.index === panel.selected
                        copy: row.copy
                        previewed: chosen && panel.previewed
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
                    const index = Math.floor(y / Theme.pitch);
                    return y % Theme.pitch < 46 && index + panel.first < panel.count ? panel.first + index : -1;
                }
                function part(x: real): string {
                    return x < 286 ? "clip" : x < 326 ? "preview" : "actions";
                }
                property int pressedIndex: -1
                property string pressedPart

                anchors.fill: parent
                hoverEnabled: true

                // Only a mouse that moves selects, not a list that moves under it.
                onPositionChanged: event => {
                    const index = spot(event.y);
                    if (index >= 0 && !panel.previewed)
                        panel.selected = index;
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
            text: "Nothing matches. Try another word or tab."
            visible: panel.count === 0 && !panel.info.empty
            width: 364
            x: 8
            y: Theme.clipsY + 15
        }
        Item {
            visible: panel.info.empty

            Repeater {
                model: [[Theme.code, 0.2], [Theme.link, 0.16], [Theme.text, 0.09], [Theme.pink, 0.07]]

                Rectangle {
                    required property int index
                    required property var modelData

                    color: Theme.fade(modelData[0], modelData[1])
                    height: 40
                    radius: 14
                    width: Theme.panelWidth - 48
                    x: 24
                    y: Theme.clipsY + 6 + 46 * index
                }
            }
            Label {
                height: 26
                size: 20
                text: "Nothing copied yet"
                weight: 600
                x: 24
                y: 298
            }
            Label {
                color: Theme.second
                lineHeight: 22
                lineHeightMode: Text.FixedHeight
                size: 14
                text: "Copy some text or a link and it will appear here."
                width: 300
                wrapMode: Text.Wrap
                x: 24
                y: 330
            }
        }
        Footer {
            hasClips: panel.count > 0
            pause: panel.pause
            y: panel.height - height

            onActionsClicked: panel.actionsClicked()
            onKeepClicked: panel.keepClicked()
            onPasteClicked: panel.pasteClicked()
            onPreviewClicked: panel.previewClicked()
            onResumeClicked: panel.resumeClicked()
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
