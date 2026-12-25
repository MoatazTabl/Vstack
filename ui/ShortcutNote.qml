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
    readonly property string users: (shortcut.users ?? []).map(user => `“${user.action}” (${user.app})`).join(" and ")
    readonly property bool canForce: !Ui.recording && (shortcut.answer === "taken" || shortcut.answer === "common")
    readonly property bool isProblem: !Ui.recording && shortcut.key !== undefined && (shortcut.key === 0 || !["none", "changed"].includes(shortcut.answer))

    function tell(): string {
        if (Ui.recording)
            return "Press the new keys together. Shortcuts of other programs do nothing meanwhile. Esc cancels.";
        switch (shortcut.answer) {
        case "changed":
            return `${keys} opens Vstack from now on.`;
        case "taken":
            return `${keys} is already used for ${users || "something else"}. That would lose it.`;
        case "common":
            return `Apps often use ${keys} for something of their own. It would stop working in all of them.`;
        case "needed":
            return `${keys} is needed to copy and paste. Pick other keys.`;
        case "typed":
            return `${keys} alone is needed for typing. Add ${Ui.meta}, ${Ui.control} or Alt.`;
        case "failed":
            return `${Ui.system} did not accept ${keys}. Pick other keys.`;
        case "none":
            if (!shortcut.key)
                return users ? `Vstack has no shortcut. ${keys} is used for ${users}.` : "Vstack has no shortcut. Pick one with “Change”.";
        }
        return idle;
    }

    height: 44
    width: 580

    Rectangle {
        color: Theme.file
        height: 16
        radius: 2.5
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
        text: "Use anyway"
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
