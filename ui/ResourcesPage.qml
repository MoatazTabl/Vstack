import QtQuick
import Vstack

Item {
    id: root

    property bool active
    property bool clearing
    property var history: ({})
    property string metric: "cpu"

    function load(extra: var): void {
        const reply = Ui.call(Object.assign({do: "resources"}, extra));
        if (reply?.error)
            history = Object.assign({}, history, {error: reply.error});
        else
            history = reply ?? {};
    }

    onActiveChanged: {
        clearing = false;
        if (active)
            load({});
        else
            history = {};
    }

    Row {
        spacing: 6

        Button {
            text: root.history.recording ? qsTr("Stop recording") : qsTr("Record")
            strong: root.history.recording ?? false
            width: 130
            onClicked: root.load({record: !root.history.recording})
        }
        Button {
            text: qsTr("Refresh")
            width: 84
            onClicked: root.load({})
        }
        Button {
            text: root.clearing ? qsTr("Really delete") : qsTr("Delete resource history")
            width: 158
            enabled: (root.history.times?.length ?? 0) > 0
            onClicked: {
                if (root.clearing)
                    root.load({clear: true});
                root.clearing = !root.clearing;
            }
        }
    }
    Label {
        height: 42
        y: 32
        width: parent.width
        wrapMode: Text.Wrap
        color: root.history.error ? Theme.fileInk : Theme.second
        text: root.history.error ?? qsTr("Records processor, memory, disk and available network use once a minute. Keeps three days on this computer, even when System is closed.")
    }
    Card {
        y: 80
        width: parent.width
        height: parent.height - y
        clip: true

        ListView {
            id: times
            x: 8
            y: 8
            width: 174
            height: parent.height - 16
            clip: true
            model: root.history.times ?? []
            boundsBehavior: Flickable.StopAtBounds
            Accessible.name: qsTr("Recorded times")
            Accessible.role: Accessible.List
            delegate: Button {
                required property var modelData
                text: Qt.formatDateTime(new Date(modelData * 1000), "MMM d · hh:mm")
                strong: modelData === root.history.sample?.at
                width: times.width - 4
                onClicked: root.load({at: modelData})
            }
        }
        Item {
            x: 192
            y: 8
            width: parent.width - x - 8
            height: parent.height - 16

            Row {
                spacing: 4
                Repeater {
                    model: [["cpu", qsTr("Processor")], ["memory", qsTr("Memory")], ["disk", qsTr("Disk")], ["network", qsTr("Network")]]
                    delegate: Button {
                        required property var modelData
                        text: modelData[1]
                        strong: root.metric === modelData[0]
                        width: 88
                        onClicked: root.metric = modelData[0]
                    }
                }
            }
            ListView {
                y: 34
                width: parent.width
                height: parent.height - y
                clip: true
                model: root.history.sample?.[root.metric] ?? []
                delegate: Label {
                    required property var modelData
                    height: 26
                    width: ListView.view.width
                    text: {
                        const value = modelData[1];
                        const measured = root.metric === "cpu" ? value.toFixed(1) + "%" : value >= 1e6 ? (value / 1e6).toFixed(1) + " MB" : (value / 1000).toFixed(1) + " KB";
                        return modelData[0] + "  ·  " + measured + (root.metric === "disk" || root.metric === "network" ? "/s" : "");
                    }
                }
            }
            Label {
                anchors.centerIn: parent
                color: Theme.second
                visible: !(root.history.sample?.[root.metric]?.length > 0)
                text: root.history.sample ? qsTr("Nothing found") : qsTr("No samples yet")
            }
        }
    }
}
