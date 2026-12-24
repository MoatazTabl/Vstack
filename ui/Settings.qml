import QtQuick
import Vstack

// The window with the settings. Every choice counts at once.
Rectangle {
    id: root

    readonly property var limits: Ui.settings.limits ?? null
    readonly property var chosen: Ui.settings.chosen ?? ({})

    // The number of copies, days and megabytes.
    function limit(place: int, value: int): void {
        const limits = [...root.limits];
        limits[place] = value;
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

    color: Theme.glass
    height: content.height + 48
    width: 500

    Keys.onEscapePressed: Ui.closeSettings()
    Component.onCompleted: forceActiveFocus()

    component Heading: Label {
        height: 20
        size: 15
        weight: 600
    }
    component Note: Label {
        color: Theme.second
        lineHeight: 18
        lineHeightMode: Text.FixedHeight
        size: 12
        width: content.width
        wrapMode: Text.Wrap
    }
    // One of several values.
    component Choice: Column {
        id: choice

        property string label
        property int place
        property var names
        property var values

        spacing: 8

        Label {
            height: 18
            text: choice.label
            weight: 500
        }
        Row {
            enabled: root.limits !== null
            opacity: enabled ? 1 : 0.5
            spacing: 6

            Repeater {
                model: choice.names

                Pill {
                    id: pill

                    required property int index
                    required property string modelData
                    readonly property bool isChosen: root.limits?.[choice.place] === choice.values[index]

                    Accessible.checked: isChosen
                    Accessible.role: Accessible.RadioButton
                    activeFocusOnTab: true
                    back: isChosen ? "#ffffff" : Theme.quiet
                    backHover: isChosen ? "transparent" : Theme.hover
                    border.color: Theme.link
                    border.width: activeFocus ? 2 : 0
                    height: 32
                    ink: isChosen ? Theme.dark : Theme.main
                    text: modelData
                    weight: isChosen ? 600 : 500
                    width: (content.width - (choice.names.length - 1) * 6) / choice.names.length

                    Keys.onReturnPressed: clicked()
                    Keys.onSpacePressed: clicked()
                    onClicked: if (!isChosen)
                        root.limit(choice.place, choice.values[index])
                }
            }
        }
    }
    // On or off.
    component Switch: Item {
        id: toggle

        property string label
        property string name
        readonly property bool on: root.chosen[name] ?? true

        function flip(): void {
            root.set(name, !on);
        }

        Accessible.checkable: true
        Accessible.checked: on
        Accessible.name: label
        Accessible.onPressAction: flip()
        Accessible.onToggleAction: flip()
        Accessible.role: Accessible.CheckBox
        activeFocusOnTab: true
        height: 28
        width: content.width

        Keys.onReturnPressed: flip()
        Keys.onSpacePressed: flip()

        Label {
            height: parent.height
            text: toggle.label
            weight: 500
        }
        Rectangle {
            border.color: Theme.link
            border.width: toggle.activeFocus ? 2 : 0
            color: toggle.on ? "#ffffff" : Theme.quiet
            height: 26
            radius: 13
            width: 46
            x: parent.width - width
            y: 1

            Rectangle {
                color: toggle.on ? Theme.dark : Theme.second
                height: 18
                radius: 9
                width: 18
                x: toggle.on ? 24 : 4
                y: 4

                Behavior on x {
                    NumberAnimation {
                        duration: Theme.time(160)
                        easing.bezierCurve: Theme.ease
                    }
                }
            }
        }
        MouseArea {
            anchors.fill: parent

            onClicked: toggle.flip()
        }
    }

    Column {
        id: content

        spacing: 20
        width: parent.width - 48
        x: 24
        y: 24

        Item {
            height: 20
            width: parent.width

            Heading {
                text: "History"
            }
            Label {
                color: Theme.second
                height: 20
                horizontalAlignment: Text.AlignRight
                size: 12
                text: Ui.settings.used ?? "The history can't be reached"
                width: parent.width
            }
        }
        Choice {
            label: "Keep copies for"
            names: ["7 days", "15 days", "30 days", "90 days", "1 year", "Forever"]
            place: 1
            values: [7, 15, 30, 90, 365, 0]
        }
        Choice {
            label: "How many copies at most"
            names: ["1,000", "2,500", "5,000", "10,000"]
            place: 0
            values: [1000, 2500, 5000, 10000]
        }
        Choice {
            label: "How much space at most"
            names: ["250 MB", "500 MB", "1 GB", "5 GB"]
            place: 2
            values: [250, 500, 1000, 5000]
        }
        Note {
            text: "Pinned copies are never deleted. If you lower a limit, copies over it are deleted for good after one minute. Until then you can still change it back."
        }
        Rectangle {
            color: Theme.quiet
            height: 1
            width: parent.width
        }
        Heading {
            text: "Look"
        }
        Switch {
            label: "Animations"
            name: "animations"
        }
        Switch {
            label: "Show a drop beside the pointer after each copy"
            name: "drop"
        }
        Note {
            text: "The shortcut can be changed in System Settings."
        }
    }
}
