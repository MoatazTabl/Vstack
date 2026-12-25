import QtQuick
import Vstack

// The app itself: every module has a page here. What Vstack shows beside the pointer is in Popup.qml.
Item {
    id: root

    // Where the panel is in the window
    readonly property rect area: Qt.rect(panel.x, panel.y, panel.width, panel.height)
    readonly property int radius: Theme.radius
    readonly property var modules: Ui.settings.chosen?.modules ?? ({})
    // Windows only tells administrators.
    readonly property bool tellsApps: Qt.platform.os !== "windows"
    readonly property var pages: [
        {
            id: "clipboard",
            name: "Vstack",
            more: "Clipboard",
            accent: Theme.code,
            path: "M8 2 14 5 8 8 2 5zM2 8l6 3 6-3M2 11l6 3 6-3"
        },
        {
            id: "network",
            name: "Network",
            more: tellsApps ? "Speed of each app" : "Speed",
            accent: Theme.link,
            path: "M5 13V3M2.500 5.500 5 3l2.500 2.500M11 3v10M8.500 10.500 11 13l2.500-2.500"
        }
    ]
    property int page: 0
    readonly property var current: pages[page]
    readonly property bool isOn: modules[current.id] ?? false
    readonly property bool measures: current.id === "network" && isOn && Window.visibility !== Window.Hidden && Window.visibility !== Window.Minimized
    readonly property int side: 216

    function dismiss(): void {
        Window.window.close();
    }

    height: 726
    width: 1020

    Component.onCompleted: forceActiveFocus()
    Component.onDestruction: if (measures)
        Ui.call({
            do: "network",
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
    // The network is only measured while its page can be seen.
    onMeasuresChanged: Ui.call({
        do: "network",
        visible: measures
    })

    Glass {
        id: panel

        height: 600
        width: 900
        x: 60
        y: 34

        // There is no frame, so the panel itself moves the window.
        MouseArea {
            anchors.fill: parent

            onPressed: root.Window.window.startSystemMove()
        }

        // The modules
        Rectangle {
            color: Theme.over(0.05)
            height: parent.height - 24
            radius: Theme.radius - 10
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
                        radius: 14
                        width: parent.width

                        Keys.onReturnPressed: clicked()
                        Keys.onSpacePressed: clicked()
                        onClicked: root.page = index

                        Rectangle {
                            color: entry.isOn ? entry.modelData.accent : Theme.quiet
                            height: 32
                            radius: 10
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
                            text: entry.isOn ? entry.modelData.more : "Off"
                            x: 52
                            y: 27
                        }
                    }
                }
            }
            Button {
                text: "Settings"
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
                Accessible.name: "Close"
                back: Theme.over(0.08)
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
            // Turns the module on or off.
            Card {
                height: 72
                width: parent.width
                x: 0
                y: 64

                Switch {
                    accent: root.current.accent
                    more: root.current.id === "clipboard" ? "Saves what you copy, and pastes it again" : root.tellsApps ? "Which apps use the network, and how fast. Only measured while you look at it" : "How fast the network is used. Only measured while you look at it"
                    on: root.isOn
                    path: root.current.path
                    title: root.isOn ? "On" : "Off"
                    width: parent.width
                    y: 10

                    onFlipped: on => Ui.call({
                        do: "module",
                        module: root.current.id,
                        on: on
                    })
                }
            }
            ClipboardPage {
                height: parent.height - y - 16
                visible: root.isOn && root.current.id === "clipboard"
                width: parent.width
                y: 148
            }
            NetworkPage {
                height: parent.height - y - 16
                measures: root.measures
                visible: root.isOn && root.current.id === "network"
                width: parent.width
                y: 148
            }
        }
    }
}
