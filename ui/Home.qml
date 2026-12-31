import QtQuick
import Vstack

// The app itself: every module has a page here. What Vstack shows beside the pointer is in Popup.qml.
Item {
    id: root

    // Where the panel is in the window
    readonly property rect area: Qt.rect(panel.x, panel.y - panel.hat, panel.width, panel.height + panel.hat)
    readonly property int bend: Theme.bend
    readonly property int radius: Theme.radius
    readonly property var modules: Ui.settings.chosen?.modules ?? ({})
    // Not on GNOME without our extension.
    readonly property var pages: known.filter(({id}) => id !== "clipboard" || (Ui.settings.hasClipboard ?? true))
    readonly property var known: [
        {
            id: "clipboard",
            name: "Vstack",
            more: qsTr("Clipboard"),
            about: qsTr("Saves what you copy, and pastes it again"),
            accent: Theme.code,
            path: "M8 2 14 5 8 8 2 5zM2 8l6 3 6-3M2 11l6 3 6-3"
        },
        {
            id: "network",
            name: qsTr("Network"),
            more: qsTr("Speed and use"),
            about: qsTr("How fast it is, and how much each app uses. Saved for 3 months, on this computer"),
            accent: Theme.link,
            path: "M5 13V3M2.500 5.500 5 3l2.500 2.500M11 3v10M8.500 10.500 11 13l2.500-2.500"
        },
        {
            id: "system",
            name: qsTr("System"),
            more: qsTr("What it does now"),
            about: qsTr("The processor, memory, disks and programs. It only looks while this page is open"),
            accent: Theme.image,
            path: "M3 3h10v10H3zM6 6h4v4H6zM6 1v2M10 1v2M6 13v2M10 13v2M1 6h2M1 10h2M13 6h2M13 10h2"
        },
        {
            id: "devices",
            name: qsTr("Devices"),
            more: qsTr("Connected hardware"),
            about: qsTr("See what is connected and which link speeds the system reports."),
            accent: Theme.file,
            path: "M3 3h10v7H3zM8 10v3m-3 0h6"
        },
        {
            id: "shelf",
            name: qsTr("Shelf"),
            more: qsTr("Drag and drop"),
            about: qsTr("Holds files, text and links while you go where they belong"),
            accent: Theme.text,
            path: "M2 11h12M4 11V8h3v3M9 11V5h3v6M3 14h10"
        },
        {
            id: "share",
            name: qsTr("Share"),
            more: qsTr("With other devices"),
            about: qsTr("Sends to phones and computers with LocalSend, and receives. Only in your network"),
            accent: Theme.link,
            path: "M5 8a2 2 0 1 0-4 0a2 2 0 1 0 4 0M15 3a2 2 0 1 0-4 0a2 2 0 1 0 4 0M15 13a2 2 0 1 0-4 0a2 2 0 1 0 4 0M4.800 7.100l6.400-3.200M4.800 8.900l6.400 3.200"
        }
    ]
    property int page: 0
    readonly property var current: pages[page] ?? pages[0]
    readonly property bool isOn: modules[current.id] ?? false
    readonly property bool needsExtension: current.id === "clipboard" && isOn && Ui.settings.needsExtension
    // The page that can be seen and is on, or nothing.
    readonly property string seen: isOn && Window.visibility !== Window.Hidden && Window.visibility !== Window.Minimized ? current.id : ""
    readonly property bool measures: seen === "network"
    readonly property bool monitors: seen === "system"
    readonly property int side: 216
    readonly property bool maximized: Window.visibility === Window.Maximized

    function dismiss(): void {
        Window.window.close();
    }

    function toggleMaximized(): void {
        if (maximized)
            Window.window.showNormal();
        else
            Window.window.showMaximized();
    }

    height: 726
    width: 1020

    // Something else wants a page to be seen.
    function turn(): void {
        const wanted = pages.findIndex(({id}) => id === Ui.page);
        if (Ui.page)
            Ui.page = "";
        if (wanted >= 0)
            page = wanted;
    }

    Component.onCompleted: {
        forceActiveFocus();
        turn();
    }
    onAreaChanged: Ui.resizeHome()
    // What had it may be gone, and the keys of the window have to work then.
    Window.onActiveFocusItemChanged: if (Window.activeFocusItem && Window.activeFocusItem === Window.contentItem)
        forceActiveFocus()
    Component.onDestruction: if (measures || monitors)
        Ui.call({
            do: measures ? "network" : "system",
            visible: false
        })
    Keys.onEscapePressed: dismiss()
    Keys.onPressed: event => {
        const isTab = event.key === Qt.Key_Tab || event.key === Qt.Key_Backtab;
        event.accepted = isTab && (event.modifiers & Qt.ControlModifier);
        if (event.accepted) {
            page = (page + (event.key === Qt.Key_Tab ? 1 : pages.length - 1)) % pages.length;
            forceActiveFocus(); // what had it may be hidden now
        }
    }
    // Start the incoming page first, so switching between the two keeps the same network counters.
    onSeenChanged: {
        const first = seen === "system" ? "system" : "network";
        Ui.call({do: first, visible: seen === first});
        Ui.call({do: first === "system" ? "network" : "system", visible: false});
    }

    Connections {
        function onPageChanged(): void {
            root.turn();
        }

        target: Ui
    }

    Glass {
        id: panel

        hat: Theme.design.bar ? 24 : 0
        height: root.height - (root.maximized ? y + 12 : 126)
        width: root.width - 2 * x
        shadow: root.maximized ? 0 : 1
        x: root.maximized ? 12 : 60
        y: root.maximized ? hat + 12 : 34

        // There is no frame, so the panel itself moves the window.
        MouseArea {
            anchors.fill: parent
            anchors.topMargin: -panel.hat

            onPressed: if (!root.maximized) root.Window.window.startSystemMove()
        }
        Part {
            readonly property string title: Ui.appName

            function dismiss(): void {
                root.dismiss();
            }

            active: panel.hat > 0
            height: 28
            part: "caption"
            width: parent.width
            y: -panel.hat
        }

        // The modules
        Rectangle {
            color: Theme.over(0.05)
            height: parent.height - 24
            radius: Math.max(0, Theme.radius - 10)
            width: root.side - 12
            x: 12
            y: 12

            Label {
                height: 24
                size: 17
                text: Ui.appName
                weight: 700
                x: 16
                y: 14
            }
            Column {
                spacing: 4
                width: parent.width - 16
                x: 8
                y: 56

                Repeater {
                    model: root.pages

                    Pill {
                        id: entry

                        required property int index
                        required property var modelData
                        readonly property bool isChosen: index === root.page
                        readonly property bool isOn: root.modules[modelData.id] ?? false

                        Accessible.checked: isChosen
                        Accessible.name: modelData.name
                        Accessible.role: Accessible.PageTab
                        activeFocusOnTab: true
                        back: isChosen ? Theme.over(0.12) : "transparent"
                        border.color: Theme.focus
                        border.width: activeFocus ? 2 : 0
                        height: 52
                        radius: Theme.round(14)
                        width: parent.width

                        Keys.onReturnPressed: clicked()
                        Keys.onSpacePressed: clicked()
                        onClicked: root.page = index

                        Rectangle {
                            color: entry.isOn ? entry.modelData.accent : Theme.quiet
                            height: 32
                            radius: Theme.round(10)
                            width: 32
                            x: 10
                            y: 10

                            Icon {
                                anchors.centerIn: parent
                                color: entry.isOn ? Theme.inkOn(entry.modelData.accent) : Theme.second
                                path: entry.modelData.path
                                stroke: 1.6
                            }
                        }
                        Label {
                            height: 17
                            text: entry.modelData.name
                            weight: 600
                            x: 52
                            y: 9
                        }
                        Label {
                            color: Theme.second
                            height: 15
                            size: 11
                            text: entry.isOn ? entry.modelData.more : qsTr("Off")
                            x: 52
                            y: 27
                        }
                    }
                }
            }
            Button {
                text: qsTr("Settings")
                width: parent.width - 16
                x: 8
                y: parent.height - height - 8

                onClicked: Ui.call({
                    do: "settings",
                    token: ""
                })
            }
        }

        // The chosen one
        Item {
            height: parent.height
            width: parent.width - x - 16
            x: root.side + 12

            Label {
                height: 26
                size: 20
                text: root.current.name
                weight: 700
                x: 8
                y: 20
            }
            Pill {
                Accessible.name: qsTr("Close")
                back: Theme.over(0.08)
                visible: panel.hat === 0
                height: 32
                width: 32
                x: parent.width - width - 2
                y: 17

                onClicked: root.dismiss()

                Icon {
                    anchors.centerIn: parent
                    path: "M3 3l10 10M13 3 3 13"
                    size: 12
                    stroke: 2
                }
            }
            Button {
                Accessible.name: root.maximized ? qsTr("Restore window") : qsTr("Maximize window")
                back: Theme.over(0.08)
                height: 32
                width: 32
                x: parent.width - width - (panel.hat === 0 ? 40 : 2)
                y: 17

                onClicked: root.toggleMaximized()

                Icon {
                    anchors.centerIn: parent
                    path: root.maximized ? "M3 6h7v7H3zM6 6V3h7v7h-3" : "M3 3h10v10H3z"
                    size: 14
                }
            }
            // Turns the module on or off.
            Card {
                height: 72
                width: parent.width
                x: 0
                y: 64

                Switch {
                    accent: root.current.accent
                    more: root.current.about
                    on: root.isOn
                    path: root.current.path
                    title: root.isOn ? qsTr("On") : qsTr("Off")
                    width: parent.width
                    y: 10

                    onFlipped: on => Ui.call({
                        do: "module",
                        module: root.current.id,
                        on: on
                    })
                }
            }
            Item {
                visible: root.needsExtension
                width: parent.width
                y: 158

                Label {
                    height: 72
                    width: parent.width
                    wrapMode: Text.Wrap
                    text: qsTr("GNOME needs the Vstack extension to read your clipboard and paste. If it is missing from Extensions, log out and back in first.")
                }
                Button {
                    text: qsTr("Enable extension")
                    strong: true
                    width: 200
                    y: 80
                    onClicked: {
                        Ui.call({do: "extension", enable: true});
                        checkExtension.restart();
                    }
                }
                Timer {
                    id: checkExtension
                    interval: 1000
                    onTriggered: Ui.call({do: "extension", enable: false})
                }
            }
            ClipboardPage {
                height: parent.height - y - 16
                visible: root.isOn && root.current.id === "clipboard" && !root.needsExtension
                width: parent.width
                y: 148
            }
            NetworkPage {
                canInspect: root.modules.system ?? false
                height: parent.height - y - 16
                measures: root.measures
                visible: root.isOn && root.current.id === "network"
                width: parent.width
                y: 148

                onInspect: id => {
                    root.page = root.pages.findIndex(page => page.id === "system");
                    systemPage.inspect(id);
                }
            }
            SystemPage {
                id: systemPage

                height: parent.height - y - 16
                monitors: root.monitors
                visible: root.isOn && root.current.id === "system"
                width: parent.width
                y: 148
            }
            Item {
                visible: root.isOn && root.current.id === "shelf"
                width: parent.width
                y: 158

                Label {
                    height: 72
                    text: qsTr("A small window at the side of the screen. Drop things on it, open the app where they belong, and drag them out. Removing something from the shelf never deletes the file.")
                    width: parent.width
                    wrapMode: Text.Wrap
                }
                Button {
                    strong: true
                    text: qsTr("Open shelf")
                    width: 200
                    y: 80

                    onClicked: Ui.call({
                        do: "shelf"
                    })
                }
                Column {
                    id: ways

                    function set(name: string, on: bool): void {
                        Ui.call(Object.assign({
                            do: "shelfoptions",
                            keys: Ui.shelf.keys ?? true,
                            edge: Ui.shelf.edge ?? true,
                            tidy: Ui.shelf.tidy ?? true
                        }, {
                            [name]: on
                        }));
                    }

                    width: parent.width
                    y: 120

                    Switch {
                        accent: Theme.text
                        more: Ui.system === "GNOME" ? qsTr("Needs the clipboard to be on") : ""
                        on: Ui.shelf.keys ?? false
                        path: "M2 4h12v8H2zM4 7h1M7 7h2M11 7h1M5 10h6"
                        title: qsTr("Open with %1").arg(Ui.keyNames(Ui.shelf.shortcut ?? 0).join("+"))

                        onFlipped: on => ways.set("keys", on)
                    }
                    Switch {
                        accent: Theme.image
                        more: qsTr("Rest a drag at the right edge. Clicks on its last 3 pixels don't reach other apps.")
                        on: Ui.shelf.edge ?? false
                        path: "M2 3h12v10H2zM11 3v10"
                        title: qsTr("Open at the screen edge")

                        onFlipped: on => ways.set("edge", on)
                    }
                    Switch {
                        accent: Theme.text
                        more: qsTr("The shelf closes when it is empty. Pinned things stay, and Undo brings the others back.")
                        on: Ui.shelf.tidy ?? false
                        path: "M2 8v5h8V8M6 9V2M3.500 4.500 6 2l2.500 2.500M12 6l2 2-2 2"
                        title: qsTr("Take off what was dragged out")

                        onFlipped: on => ways.set("tidy", on)
                    }
                }
            }
            SharePage {
                active: root.seen === "share"
                height: parent.height - y - 16
                visible: root.isOn && root.current.id === "share"
                width: parent.width
                y: 148
            }
            DevicesPage {
                active: root.seen === "devices"
                height: parent.height - y - 16
                visible: root.isOn && root.current.id === "devices"
                width: parent.width
                y: 148
            }
        }
    }
}
