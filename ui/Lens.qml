import QtQuick
import Vstack

// Glass of any size. It only shows what is behind the window if there is a picture of that. Otherwise the system
// blurs it, or it is on something that is glass already.
GlassPane {
    // Where it is on the screen, or nothing.
    property var at: null

    bezel: Math.min(22, Math.min(width, height) / 2)
    hasBehind: at !== null && Ui.behind && Theme.bend !== 0
    light: Theme.light
    place: Qt.point(at?.x ?? 0, at?.y ?? 0)
    radius: Math.min(width, height) / 2
    shine: Theme.light ? 0.9 : 0.62
    tint: "#24ffffff"
}
