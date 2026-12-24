import QtQuick
import Vstack

// The window with the settings: a panel like the popup, with room around it for its shadow. Every choice
// counts at once.
Item {
    id: root

    readonly property var limits: Ui.settings.limits ?? null
    readonly property var chosen: Ui.settings.chosen ?? ({})
    // What the limits were before they were lowered. Nothing is deleted in the first minute.
    property var before: null
    readonly property int labelWidth: 158
    // Where the panel is in the window
    readonly property rect area: Qt.rect(panel.x, panel.y, panel.width, panel.height)
    readonly property int radius: Theme.radius

    // The number of copies, days and megabytes. 0 days is forever.
    function limit(place: int, value: int): void {
        const wanted = [...limits], kept = before ?? wanted.slice();
        wanted[place] = value;
        const size = (values, index) => index === 1 && values[index] === 0 ? Infinity : values[index];
        before = wanted.some((_, index) => size(wanted, index) < size(kept, index)) ? kept : null;
        setLimits(wanted);
    }
    function setLimits(limits: var): void {
        minute.restart();
        Ui.call({
            do: "limits",
            limits: limits
        });
    }
    function set(name: string, value: bool): void {
        const chosen = Object.assign({}, root.chosen);
        chosen[name] = value;
        Ui.settings = Object.assign({}, Ui.settings, {
            chosen: chosen
        });
        Ui.call(Object.assign({
            do: "set"
        }, chosen));
    }

    height: panel.height + 126
    width: panel.width + 120

    Keys.onEscapePressed: Ui.closeSettings()
    Component.onCompleted: forceActiveFocus()

    Timer {
        id: minute

        interval: 65000

        onTriggered: {
            root.before = null;
            Ui.call({
                do: "refresh"
            });
        }
    }

    // A group of rows.
    component Card: Rectangle {
        color: Theme.white(0.06)
        radius: 18
        width: panel.width - 32
        x: 16
    }
    // What a row is about, with an icon like those of the clips.
    component About: Item {
        id: about

        property string path
        property color accent
        property string title
        property string more

        height: 52

        Rectangle {
            color: about.accent
            height: 32
            radius: 10
            width: 32
            x: 14
            y: 10

            Icon {
                anchors.centerIn: parent
                color: Theme.dark
                path: about.path
                stroke: 1.6
            }
        }
        Label {
            height: 17
            text: about.title
            weight: 600
            x: 58
            y: 9
        }
        Label {
            color: Theme.second
            height: 15
            size: 11
            text: about.more
            x: 58
            y: 27
        }
    }
    // One of several values. The highlight slides to it, like that of the tabs.
    component Choice: About {
        id: choice

        property int place
        property var names
        property var values
        readonly property int current: values.indexOf(root.limits?.[place] ?? -1)
        readonly property real part: (track.width - 6) / names.length

        width: parent.width

        Rectangle {
            id: track

            color: Theme.fade("#000000", 0.28)
            height: 34
            opacity: root.limits ? 1 : 0.5
            radius: 17
            width: choice.width - root.labelWidth - 14
            x: root.labelWidth
            y: 9

            Rectangle {
                color: "#ffffff"
                height: 28
                radius: 14
                visible: choice.current >= 0
                width: choice.part
                x: 3 + Math.max(0, choice.current) * choice.part
                y: 3

                Behavior on x {
                    enabled: root.limits !== null

                    NumberAnimation {
                        duration: Theme.time(240)
                        easing.bezierCurve: Theme.highlightCurve
                    }
                }
            }
            Repeater {
                model: choice.names

                Pill {
                    required property int index
                    required property string modelData
                    readonly property bool isChosen: index === choice.current

                    Accessible.checked: isChosen
                    Accessible.role: Accessible.RadioButton
                    activeFocusOnTab: true
                    backHover: isChosen ? "transparent" : Theme.hover
                    border.color: Theme.link
                    border.width: activeFocus ? 2 : 0
                    enabled: root.limits !== null
                    height: 28
                    ink: isChosen ? Theme.dark : Theme.second
                    text: modelData
                    weight: isChosen ? 600 : 500
                    width: choice.part
                    x: 3 + index * choice.part
                    y: 3

                    Keys.onReturnPressed: clicked()
                    Keys.onSpacePressed: clicked()
                    onClicked: if (!isChosen)
                        root.limit(choice.place, choice.values[index])
                }
            }
        }
    }
    // On or off.
    component Switch: About {
        id: toggle

        property string name
        property bool on: root.chosen[name] ?? true

        function flip(): void {
            root.set(name, !on);
        }

        Accessible.checkable: true
        Accessible.checked: on
        Accessible.description: more
        Accessible.name: title
        Accessible.onPressAction: flip()
        Accessible.onToggleAction: flip()
        Accessible.role: Accessible.CheckBox
        activeFocusOnTab: true
        width: parent.width

        Keys.onReturnPressed: flip()
        Keys.onSpacePressed: flip()

        Rectangle {
            border.color: Theme.link
            border.width: toggle.activeFocus ? 2 : 0
            color: toggle.on ? Theme.code : Theme.quiet
            height: 26
            radius: 13
            width: 44
            x: toggle.width - width - 14
            y: 13

            Behavior on color {
                ColorAnimation {
                    duration: Theme.time(160)
                }
            }

            Rectangle {
                color: toggle.on ? Theme.dark : Theme.main
                height: 18
                radius: 9
                width: 18
                x: toggle.on ? 22 : 4
                y: 4

                Behavior on x {
                    NumberAnimation {
                        duration: Theme.time(240)
                        easing.bezierCurve: Theme.highlightCurve
                    }
                }
            }
        }
        MouseArea {
            anchors.fill: parent

            onClicked: toggle.flip()
        }
    }

    Glass {
        id: panel

        height: look.y + look.height + 46
        width: 580
        x: 60
        y: 34

        // There is no frame, so the panel itself moves the window.
        MouseArea {
            anchors.fill: parent

            onPressed: Ui.moveSettings()
        }
        Label {
            height: 22
            size: 17
            text: "Vstack settings"
            weight: 600
            x: 30
            y: 18
        }
        Pill {
            Accessible.name: "Close"
            back: Theme.white(0.08)
            height: 32
            width: 32
            x: panel.width - 62
            y: 13

            onClicked: Ui.closeSettings()

            Icon {
                anchors.centerIn: parent
                path: "M3 3l10 10M13 3 3 13"
                size: 12
                stroke: 2
            }
        }

        Card {
            id: history

            height: limited.y + limited.height + 10
            y: 58

            Label {
                height: 20
                size: 14
                text: Ui.settings.count ?? "The history can't be reached"
                weight: 600
                x: 14
                y: 13
            }
            Label {
                color: Theme.second
                height: 20
                horizontalAlignment: Text.AlignRight
                size: 12
                text: Ui.settings.used ?? ""
                width: parent.width - 14
                y: 13
            }
            // How full it is
            Rectangle {
                color: Theme.fade("#000000", 0.28)
                height: 6
                radius: 3
                width: parent.width - 28
                x: 14
                y: 42

                Rectangle {
                    color: Theme.code
                    height: 6
                    radius: 3
                    visible: root.limits !== null
                    width: Math.max(6, parent.width * Math.min(1, Ui.settings.full ?? 0))

                    Behavior on width {
                        NumberAnimation {
                            duration: Theme.time(320)
                            easing.bezierCurve: Theme.ease
                        }
                    }
                }
            }
            Column {
                id: limited

                width: parent.width
                y: 58

                Choice {
                    accent: Theme.code
                    more: "Since last use"
                    names: ["7 days", "15 days", "30 days", "90 days", "1 year", "Forever"]
                    path: "M14 8A6 6 0 1 1 2 8a6 6 0 0 1 12 0zM8 4.500V8l2.500 1.500"
                    place: 1
                    title: "Keep for"
                    values: [7, 15, 30, 90, 365, 0]
                }
                Choice {
                    accent: Theme.link
                    more: "Oldest go first"
                    names: ["1,000", "2,500", "5,000", "10,000"]
                    path: "M8 2 14 5 8 8 2 5zM2 8l6 3 6-3M2 11l6 3 6-3"
                    place: 0
                    title: "Copies"
                    values: [1000, 2500, 5000, 10000]
                }
                Choice {
                    accent: Theme.image
                    more: "With images"
                    names: ["250 MB", "500 MB", "1 GB", "5 GB"]
                    path: "M3.500 3h9l1.500 6v4H2V9zM2 9h12M11 11h.500"
                    place: 2
                    title: "Space"
                    values: [250, 500, 1000, 5000]
                }
            }
        }

        // What a lower limit does, only once there is one.
        Item {
            id: note

            height: 44
            width: parent.width
            y: history.y + history.height

            Label {
                anchors.fill: parent
                anchors.leftMargin: 30
                color: Theme.second
                size: 12
                text: "Pinned copies always stay."
                visible: !root.before
            }
            Rectangle {
                color: Theme.file
                height: 16
                radius: 2.5
                visible: !!root.before
                width: 5
                x: 30
                y: 14
            }
            Label {
                anchors.fill: parent
                anchors.leftMargin: 44
                size: 12
                text: "Copies over the new limit are deleted for good in a minute."
                visible: !!root.before
                weight: 500
            }
            Pill {
                activeFocusOnTab: true
                back: "#ffffff"
                backHover: Theme.fade(Theme.dark, 0.1)
                border.color: Theme.link
                border.width: activeFocus ? 2 : 0
                height: 28
                ink: Theme.dark
                text: "Undo"
                visible: !!root.before
                weight: 600
                width: 68
                x: parent.width - width - 30
                y: 8

                Keys.onReturnPressed: clicked()
                Keys.onSpacePressed: clicked()
                onClicked: {
                    const before = root.before;
                    root.before = null;
                    root.setLimits(before);
                }
            }
        }

        Card {
            id: look

            height: 176
            y: note.y + note.height

            Column {
                width: parent.width
                y: 10

                Switch {
                    accent: Theme.code
                    more: "And delete them after a minute, unless they are pinned"
                    name: "secrets"
                    on: Ui.settings.secrets ?? true
                    path: "M7.500 5.500a2.750 2.750 0 1 1-5.500 0a2.750 2.750 0 0 1 5.500 0zM6.700 7.450 13.500 14.250M10.500 11.250 12.500 9.250"
                    title: "Hide passwords and keys"

                    function flip(): void {
                        const hide = !on;
                        Ui.settings = Object.assign({}, Ui.settings, {
                            secrets: hide
                        });
                        Ui.call({
                            do: "secrets",
                            hide: hide
                        });
                    }
                }
                Switch {
                    accent: Theme.file
                    more: "In the popup and the preview"
                    name: "animations"
                    path: "M8 2l1.600 4.400L14 8l-4.400 1.600L8 14l-1.600-4.400L2 8l4.400-1.600z"
                    title: "Animations"
                }
                Switch {
                    accent: Theme.text
                    more: "Falls beside the pointer when a copy is saved"
                    name: "drop"
                    path: "M8 2c2.500 3 4.200 5.300 4.200 7.600a4.200 4.200 0 0 1-8.400 0C3.800 7.300 5.500 5 8 2z"
                    title: "Drop"
                }
            }
        }
        Label {
            color: Theme.hint
            height: 46
            size: 12
            text: "Change the shortcut in System Settings, under Shortcuts."
            x: 30
            y: look.y + look.height
        }
    }
}
