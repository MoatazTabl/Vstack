import QtQuick
import Vstack

// What became of the wish for another shortcut, or `idle` if there was none.
Item {
    id: root

    property string idle

    // The button was used, and disappears.
    signal forced

    readonly property var shortcut: Ui.shortcut
    readonly property string keys: Ui.keyNames(shortcut.asked ?? 0).join("+")
    readonly property string users: (shortcut.users ?? []).map(user => `“${user.action}” (${user.app})`).join(qsTr(", "))
    readonly property bool canForce: !Ui.recording && (shortcut.answer === "taken" || shortcut.answer === "common")
    readonly property bool isProblem: !Ui.recording && shortcut.key !== undefined && (shortcut.key === 0 || !["none", "changed"].includes(shortcut.answer))

    function tell(): string {
        if (Ui.recording)
            return qsTr("Press the new keys together. Shortcuts of other programs do nothing meanwhile. Esc cancels.");
        switch (shortcut.answer) {
        case "changed":
            return qsTr("%1 opens Vstack from now on.").arg(keys);
        case "taken":
            return qsTr("%1 is already used for %2. That would lose it.").arg(keys).arg(users || qsTr("something else"));
        case "common":
            return qsTr("Apps often use %1 for something of their own. It would stop working in all of them.").arg(keys);
        case "needed":
            return qsTr("%1 is needed to copy and paste. Pick other keys.").arg(keys);
        case "typed":
            return qsTr("%1 alone is needed for typing. Add %2, %3 or Alt.").arg(keys).arg(Ui.meta).arg(Ui.control);
        case "failed":
            return qsTr("%1 did not accept %2. Pick other keys.").arg(Ui.system).arg(keys);
        case "none":
            if (!shortcut.key)
                return users ? qsTr("Vstack has no shortcut. %1 is used for %2.").arg(keys).arg(users) : qsTr("Vstack has no shortcut. Pick one with “Change”.");
        }
        return idle;
    }

    height: 44
    width: 580

    Rectangle {
        color: Theme.file
        height: 16
        radius: Theme.round(2.5)
        visible: root.isProblem
        width: 5
        x: 30
        y: 14
    }
    Label {
        color: root.isProblem || Ui.recording ? Theme.main : Theme.second
        elide: Text.ElideRight
        height: 44
        maximumLineCount: 2
        size: 12
        text: root.tell()
        width: root.width - x - (root.canForce ? 146 : 30)
        wrapMode: Text.Wrap
        x: root.isProblem ? 44 : 30
    }
    Button {
        strong: true
        text: qsTr("Use anyway")
        visible: root.canForce
        width: 96
        x: root.width - width - 30
        y: 8

        onClicked: {
            Ui.call({
                do: "shortcut",
                key: root.shortcut.asked,
                force: true
            });
            root.forced();
        }
    }
}
