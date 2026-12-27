import QtQuick
import Vstack

// Glass of any size. It only shows what is behind the window if there is a picture of that. Otherwise the system
// blurs it, or it is on something that is glass already.
ShaderEffect {
    id: lens

    property color tint: "#24ffffff"
    property real radius: Math.min(width, height) / 2
    property real bezel: Math.min(22, Math.min(width, height) / 2)
    property real bend: 0
    property real shine: Theme.light ? 0.9 : 0.62
    // Where it is on the screen, or nothing.
    property var at: null
    readonly property bool sees: at !== null && Ui.behind !== ""
    property real hasBehind: sees && picture.status === Image.Ready ? 1 : 0
    readonly property real isLight: Theme.light ? 1 : 0
    readonly property size size: Qt.size(width, height)
    readonly property point place: Qt.point(at?.x ?? 0, at?.y ?? 0)
    readonly property size whole: Ui.behindSize
    readonly property var behind: picture

    fragmentShader: "qrc:/shaders/glass.frag.qsb"

    Behavior on hasBehind {
        NumberAnimation {
            duration: Theme.time(90)
        }
    }

    Image {
        id: picture

        cache: false
        smooth: true
        source: lens.sees ? Ui.behind : ""
        visible: false
    }
}
