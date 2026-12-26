import QtQuick
import Vstack

// The window with the settings. Every choice counts at once.
Sheet {
    id: root

    readonly property var limits: Ui.settings.limits ?? null
    readonly property var chosen: Ui.settings.chosen ?? ({})
    // What the limits were before they were lowered. Nothing is deleted in the first minute.
    property var before: null
    readonly property int labelWidth: 158
    // Nothing on Linux, where the package manager does the updates.
    readonly property var update: Ui.settings.update ?? null
    readonly property bool hasClipboard: (Ui.settings.hasClipboard ?? true) && (chosen.modules?.clipboard ?? true)
    // Those about the clipboard are only there while it is on.
    readonly property var pages: ["General", "Themes"].concat(hasClipboard ? ["History", "Privacy"] : [], update ? ["Updates"] : [], ["Modules"])
    // By name, because the others move when a module is turned on or off.
    property string shown: "General"
    readonly property int page: Math.max(0, pages.indexOf(shown))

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
    function set(name: string, value: var): void {
        const chosen = Object.assign({}, root.chosen);
        chosen[name] = value;
        Ui.settings = Object.assign({}, Ui.settings, {
            chosen: chosen
        });
        Ui.call(Object.assign({
            do: "set"
        }, chosen));
    }

    panelHeight: 440
    title: "Settings"

    Component.onDestruction: Ui.stopRecording()
    Keys.onPressed: event => {
        const isTab = event.key === Qt.Key_Tab || event.key === Qt.Key_Backtab;
        event.accepted = isTab && (event.modifiers & Qt.ControlModifier);
        if (event.accepted) {
            shown = pages[(page + (event.key === Qt.Key_Tab ? 1 : pages.length - 1)) % pages.length];
            forceActiveFocus(); // what had it may be hidden now
        }
    }
    onShownChanged: {
        Ui.stopRecording();
        apps.picking = false;
    }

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

    // One of several values. The highlight slides to it, like that of the tabs.
    component Choice: About {
        id: choice

        property var names
        property int current: -1
        property bool ready: true
        readonly property real part: (track.width - 6) / names.length

        signal picked(int index)

        width: parent.width

        Rectangle {
            id: track

            color: Theme.well
            height: 34
            opacity: choice.ready ? 1 : 0.5
            radius: 17
            width: choice.width - root.labelWidth - 14
            x: root.labelWidth
            y: 9

            Rectangle {
                color: Theme.strong
                height: 28
                radius: 14
                visible: choice.current >= 0
                width: choice.part
                x: 3 + Math.max(0, choice.current) * choice.part
                y: 3

                Behavior on x {
                    enabled: choice.ready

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
                    border.color: Theme.focus
                    border.width: activeFocus ? 2 : 0
                    enabled: choice.ready
                    height: 28
                    ink: isChosen ? Theme.strongInk : Theme.second
                    text: modelData
                    weight: isChosen ? 600 : 500
                    width: choice.part
                    x: 3 + index * choice.part
                    y: 3

                    Keys.onReturnPressed: clicked()
                    Keys.onSpacePressed: clicked()
                    onClicked: if (!isChosen)
                        choice.picked(index)
                }
            }
        }
    }
    component Limit: Choice {
        property int place
        property var values

        current: values.indexOf(root.limits?.[place] ?? -1)
        ready: root.limits !== null

        onPicked: index => root.limit(place, values[index])
    }
    // The pages. The highlight slides like that of the tabs in the popup.
    Rectangle {
        id: bar

        readonly property real part: (width - 6) / root.pages.length

        color: Theme.well
        height: 34
        radius: 17
        width: 548
        x: 16
        y: 58

        Rectangle {
            color: Theme.strong
            height: 28
            radius: 14
            width: bar.part
            x: 3 + root.page * bar.part
            y: 3

            Behavior on x {
                NumberAnimation {
                    duration: Theme.time(240)
                    easing.bezierCurve: Theme.highlightCurve
                }
            }
        }
        Repeater {
            model: root.pages

            Button {
                required property int index
                required property string modelData
                readonly property bool isChosen: index === root.page

                Accessible.checked: isChosen
                Accessible.role: Accessible.PageTab
                back: "transparent"
                backHover: isChosen ? "transparent" : Theme.hover
                ink: isChosen ? Theme.strongInk : Theme.second
                text: modelData
                weight: isChosen ? 600 : 500
                width: bar.part
                x: 3 + index * bar.part
                y: 3

                onClicked: {
                    root.shown = modelData;
                    forceActiveFocus();
                }
            }
        }
    }

    // General
    Item {
        visible: root.shown === "General"
        width: 580
        y: 104

        Card {
            height: general.height + 20

            Column {
                id: general

                width: parent.width
                y: 10

                ShortcutRow {
                    visible: root.hasClipboard
                    width: parent.width
                }
                Switch {
                    accent: Theme.file
                    more: "In the popup and the preview"
                    on: root.chosen.animations ?? true
                    path: "M8 2l1.600 4.400L14 8l-4.400 1.600L8 14l-1.600-4.400L2 8l4.400-1.600z"
                    title: "Animations"

                    onFlipped: on => root.set("animations", on)
                }
                Switch {
                    accent: Theme.text
                    more: "Falls beside the pointer when a copy is saved"
                    on: root.chosen.drop ?? true
                    path: "M8 2c2.500 3 4.200 5.300 4.200 7.600a4.200 4.200 0 0 1-8.400 0C3.800 7.300 5.500 5 8 2z"
                    title: "Drop"
                    visible: root.hasClipboard

                    onFlipped: on => root.set("drop", on)
                }
                About {
                    accent: Theme.image
                    more: "The keys, and what happens to your copies"
                    path: "M14 8A6 6 0 1 1 2 8a6 6 0 0 1 12 0zM8 7.500v3.500M8 5h.010"
                    title: "How Vstack works"
                    visible: root.hasClipboard
                    width: parent.width

                    Button {
                        text: "Show"
                        width: 74
                        x: parent.width - width - 14
                        y: 12

                        onClicked: Ui.call({
                            do: "welcome"
                        })
                    }
                }
            }
        }
        ShortcutNote {
            visible: root.hasClipboard
            y: 228

            onForced: root.forceActiveFocus()
        }
    }

    // Themes
    Item {
        visible: root.shown === "Themes"
        width: 580
        y: 104

        Card {
            height: 72

            Choice {
                y: 10

                readonly property var themes: ["system", "light", "dark"]

                accent: Theme.code
                current: themes.indexOf(root.chosen.theme ?? "system")
                more: "Of all windows"
                names: ["Like the system", "Light", "Dark"]
                path: "M14 8A6 6 0 1 1 2 8a6 6 0 0 1 12 0zM8 2v12M8 5l4-1M8 8h6M8 11l4 1"
                title: "Light or dark"

                onPicked: index => root.set("theme", themes[index])
            }
        }
        Card {
            height: 238
            y: 84

            Packs {
                anchors.fill: parent
                current: root.chosen.pack ?? "vstack"

                onPicked: id => root.set("pack", id)
            }
        }
    }

    // History
    Item {
        visible: root.shown === "History"
        width: 580
        y: 104

        Card {
            id: history

            height: limited.y + limited.height + 10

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
                color: Theme.well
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

                Limit {
                    accent: Theme.code
                    more: "Since last use"
                    names: ["7 days", "15 days", "30 days", "90 days", "1 year", "Forever"]
                    path: "M14 8A6 6 0 1 1 2 8a6 6 0 0 1 12 0zM8 4.500V8l2.500 1.500"
                    place: 1
                    title: "Keep for"
                    values: [7, 15, 30, 90, 365, 0]
                }
                Limit {
                    accent: Theme.link
                    more: "Oldest go first"
                    names: ["1,000", "2,500", "5,000", "10,000"]
                    path: "M8 2 14 5 8 8 2 5zM2 8l6 3 6-3M2 11l6 3 6-3"
                    place: 0
                    title: "Copies"
                    values: [1000, 2500, 5000, 10000]
                }
                Limit {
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
            height: 44
            width: parent.width
            y: history.height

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
            Button {
                strong: true
                text: "Undo"
                visible: !!root.before
                width: 68
                x: parent.width - width - 30
                y: 8

                onClicked: {
                    const before = root.before;
                    root.before = null;
                    root.setLimits(before);
                    root.forceActiveFocus(); // the button is gone
                }
            }
        }
    }

    // Privacy
    Item {
        visible: root.shown === "Privacy"
        width: 580
        y: 104

        Card {
            height: 124
            visible: !apps.picking

            Secrets {
                width: parent.width
                y: 10
            }
            Switch {
                accent: Theme.code
                more: "Copies of only 6 to 8 digits. They are deleted after five minutes"
                on: Ui.settings.codes ?? false
                path: "M2 5.250h12v5.500h-12zM4.750 8h0.010M8 8h0.010M11.250 8h0.010"
                title: "Hide one-time codes"
                width: parent.width
                y: 62

                onFlipped: on => {
                    Ui.settings = Object.assign({}, Ui.settings, {
                        codes: on
                    });
                    Ui.call({
                        do: "codes",
                        hide: on
                    });
                }
            }
        }
        Card {
            height: apps.picking ? 324 : 188
            y: apps.picking ? 0 : 136

            ExcludedApps {
                id: apps

                height: parent.height
            }
        }
    }

    // Modules
    Item {
        visible: root.shown === "Modules"
        width: 580
        y: 104

        Card {
            id: modules

            // On GNOME an extension has it, with a switch of its own.
            readonly property bool offersClipboard: Ui.settings.hasClipboard ?? true

            height: offersClipboard ? 176 : 124

            Switch {
                accent: Theme.text
                more: "Saves what you copy, and pastes it again"
                on: root.hasClipboard
                path: "M5.500 3H3.500v11h9V3h-2M5.500 1.750h5v2.500h-5zM6 8h4M6 11h4"
                title: "Vstack, the clipboard"
                visible: modules.offersClipboard
                width: parent.width
                y: 10

                onFlipped: on => Ui.call({
                    do: "module",
                    module: "clipboard",
                    on: on
                })
            }
            Switch {
                accent: Theme.link
                more: "How fast it is, and how much is used each day"
                on: root.chosen.modules?.network ?? false
                path: "M5 13V3M2.500 5.500 5 3l2.500 2.500M11 3v10M8.500 10.500 11 13l2.500-2.500"
                title: "Network"
                width: parent.width
                y: modules.offersClipboard ? 62 : 10

                onFlipped: on => Ui.call({
                    do: "module",
                    module: "network",
                    on: on
                })
            }
            Switch {
                accent: Theme.image
                more: "The processor, memory, disks and programs. It only looks while its page is open"
                on: root.chosen.modules?.system ?? false
                path: "M3 3h10v10H3zM6 6h4v4H6zM6 1v2M10 1v2M6 13v2M10 13v2M1 6h2M1 10h2M13 6h2M13 10h2"
                title: "System"
                width: parent.width
                y: modules.offersClipboard ? 114 : 62

                onFlipped: on => Ui.call({
                    do: "module",
                    module: "system",
                    on: on
                })
            }
        }
        Label {
            color: Theme.second
            height: 60
            size: 12
            text: !modules.offersClipboard ? "A module that is off does nothing, and gives its memory back." : root.hasClipboard ? "A module that is off does nothing, and gives its memory back. Your history stays, but passwords and keys that aren't pinned are deleted at once." : "Nothing you copy is saved now, and the shortcut is free for other programs. Your history is still there."
            verticalAlignment: Text.AlignTop
            width: 520
            wrapMode: Text.Wrap
            x: 30
            y: modules.height + 14
        }
    }

    // Updates
    Item {
        id: updates

        readonly property string next: root.update?.version ?? ""
        readonly property string now: root.update?.state ?? ""

        visible: root.shown === "Updates"
        width: 580
        y: 104

        Card {
            height: 124

            Column {
                width: parent.width
                y: 10

                Choice {
                    readonly property var values: ["install", "tell", "off"]

                    accent: Theme.link
                    current: values.indexOf(root.chosen.updates ?? "install")
                    more: "Asks once a day"
                    names: ["Automatic", "Only tell me", "Off"]
                    path: "M13.500 8A5.500 5.500 0 1 1 11.500 3.800M13.500 2v3h-3"
                    title: "Updates"

                    onPicked: index => root.set("updates", values[index])
                }
                About {
                    readonly property var titles: ({
                            looking: "Looking for a new version…",
                            newest: "This is the newest version",
                            available: `${Ui.appName} ${updates.next} is available`,
                            loading: `Downloading ${Ui.appName} ${updates.next}…`,
                            ready: `${Ui.appName} ${updates.next} is ready`,
                            failed: "The update didn't work"
                        })

                    accent: updates.now === "failed" ? Theme.file : Theme.code
                    more: updates.now === "ready" ? `It is installed when ${Ui.appName} starts again` : `You have ${Ui.settings.version ?? ""}`
                    path: "M8 2.500v8M4.500 7.500 8 11l3.500-3.500M3 13.500h10"
                    title: titles[updates.now] ?? Ui.appName
                    width: parent.width

                    Button {
                        readonly property bool isNew: ["available", "ready"].includes(updates.now)

                        enabled: updates.now !== "looking" && updates.now !== "loading"
                        opacity: enabled ? 1 : 0.5
                        strong: isNew
                        text: updates.now === "ready" ? "Restart to update" : updates.now === "failed" ? "Try again" : isNew ? "Update" : "Look now"
                        width: 134
                        x: parent.width - width - 14
                        y: 12

                        onClicked: Ui.call({
                            do: isNew || updates.next ? "update" : "look"
                        })
                    }
                }
            }
        }
        Label {
            color: Theme.second
            height: 60
            size: 12
            text: updates.now === "failed" ? root.update.reason : `${Ui.appName} asks GitHub for new versions. Nothing about your copies is sent.`
            verticalAlignment: Text.AlignTop
            width: 520
            wrapMode: Text.Wrap
            x: 30
            y: 138
        }
    }
}
