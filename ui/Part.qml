import QtQuick

// Something that the design draws in its own way. Nothing if it leaves that to the first design. See Look.qml.
Loader {
    property string part
    readonly property bool isOwn: sourceComponent !== null

    sourceComponent: Theme.look?.[part] ?? null
}
