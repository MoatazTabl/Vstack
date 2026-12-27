import QtQuick
import Vstack

// The apps whose copies are never saved. `picking` shows all apps instead, to add one.
Item {
    id: root

    readonly property var excluded: Ui.settings.excluded ?? []
    property bool picking: false
    readonly property var matches: {
        const words = search.text.toLowerCase().split(/\s+/);
        return Ui.apps.filter(app => !excluded.some(other => other.id === app.id) && words.every(word => app.name.toLowerCase().includes(word)));
    }

    function exclude(app: var, exclude: bool): void {
        Ui.call({
            do: "exclude",
            app: app,
            exclude: exclude
        });
    }
    function pick(show: bool): void {
        picking = show;
        search.clear();
        if (show) {
            Ui.call({
                do: "apps"
            });
            search.forceActiveFocus();
        } else {
            add.forceActiveFocus();
        }
    }
    function choose(app: var): void {
        if (app)
            exclude(app, true);
        pick(false);
    }

    width: 548

    // The apps so far
    Item {
        anchors.fill: parent
        visible: !root.picking

        About {
            accent: Theme.file
            more: qsTr("Copies made in these apps are ignored")
            path: "M14 8A6 6 0 1 1 2 8a6 6 0 0 1 12 0zM3.800 3.800l8.400 8.400"
            title: qsTr("Excluded apps")
            width: parent.width
            y: 6
        }
        Button {
            id: add

            text: qsTr("Add app")
            width: 78
            x: root.width - width - 14
            y: 18

            onClicked: root.pick(true)
        }
        Label {
            color: Theme.second
            height: 56 // Arabic lines need more than Latin ones
            size: 12
            verticalAlignment: Text.AlignTop
            text: qsTr("None yet. What you copy in a password manager is hidden and deleted after a minute, as long as \"Hide passwords and keys\" is on.")
            visible: root.excluded.length === 0
            width: root.width - 76
            wrapMode: Text.Wrap
            x: 58
            y: 72
        }
        ListView {
            boundsBehavior: Flickable.StopAtBounds
            clip: true
            height: root.height - y - 8
            model: root.excluded
            width: root.width
            y: 64

            delegate: AppRow {
                id: row

                required property var modelData

                app: modelData
                width: ListView.view.width

                Button {
                    Accessible.name: qsTr("Save copies from %1 again").arg(row.modelData.name)
                    height: 26
                    text: qsTr("Remove")
                    width: 72
                    x: row.width - width - 14
                    y: 5

                    onClicked: {
                        add.forceActiveFocus(); // first, because this row goes away
                        root.exclude(row.modelData, false);
                    }
                }
            }
        }
    }
    // All apps, those that are open first
    Item {
        anchors.fill: parent
        visible: root.picking

        Icon {
            color: Theme.hint
            path: "M12.2 7.4a4.8 4.8 0 1 1-9.6 0a4.8 4.8 0 0 1 9.6 0zM11.2 11.2 14.9 14.9"
            stroke: 1.7
            x: 17
            y: 18
        }
        Label {
            color: Theme.hint
            height: 40
            size: 14
            text: qsTr("Search apps")
            visible: !search.text && !search.preeditText
            x: 46
            y: 6
        }
        TextInput {
            id: search

            Accessible.name: qsTr("Search apps")
            Accessible.role: Accessible.EditableText
            activeFocusOnTab: true
            clip: true
            color: Theme.main
            font.family: Theme.sans
            font.pixelSize: Theme.px(14)
            height: 40
            horizontalAlignment: Theme.rtl ? Text.AlignRight : undefined
            selectByMouse: true
            selectedTextColor: Theme.dark
            selectionColor: Theme.link
            verticalAlignment: TextInput.AlignVCenter
            width: root.width - 150
            x: 46
            y: 6

            transform: Flip {
                item: search
            }

            Keys.onDownPressed: list.incrementCurrentIndex()
            Keys.onEscapePressed: root.pick(false)
            Keys.onReturnPressed: root.choose(root.matches[list.currentIndex])
            Keys.onUpPressed: list.decrementCurrentIndex()
            onTextEdited: list.currentIndex = 0
        }
        Button {
            text: qsTr("Cancel")
            width: 74
            x: root.width - width - 14
            y: 12

            onClicked: root.pick(false)
        }
        ListView {
            id: list

            boundsBehavior: Flickable.StopAtBounds
            clip: true
            currentIndex: 0
            height: root.height - y - 8
            highlightMoveDuration: 0
            model: root.matches
            width: root.width
            y: 52

            delegate: AppRow {
                id: choice

                required property int index
                required property var modelData

                Accessible.name: modelData.name
                Accessible.role: Accessible.Button
                Accessible.onPressAction: root.choose(modelData)
                app: modelData
                width: ListView.view.width

                Rectangle {
                    anchors.fill: parent
                    anchors.leftMargin: 8
                    anchors.rightMargin: 8
                    color: Theme.hover
                    radius: Theme.round(10)
                    visible: choice.ListView.isCurrentItem || mouse.containsMouse
                    z: -1
                }
                Label {
                    color: Theme.second
                    height: 36
                    horizontalAlignment: Theme.end
                    size: 11
                    text: choice.modelData.open ? qsTr("Open now") : ""
                    width: 90
                    x: choice.width - 110
                }
                MouseArea {
                    id: mouse

                    anchors.fill: parent
                    hoverEnabled: true

                    onClicked: root.choose(choice.modelData)
                }
            }
        }
        Label {
            color: Theme.second
            height: 20
            horizontalAlignment: Text.AlignHCenter
            text: qsTr("No app with that name")
            visible: list.count === 0 && search.text
            width: root.width
            y: 64
        }
    }
}
