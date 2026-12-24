pragma Singleton
import QtQuick

// Sizes and colours of the design. All sizes are logical pixels.
QtObject {
    readonly property color dark: "#15191f"
    readonly property color main: "#f3f5f7"
    readonly property color second: "#c9d0d9"
    readonly property color hint: "#b9c1cc"
    readonly property color glass: "#11151b"
    readonly property real glassOpacity: 0.84  // where what is behind it is blurred
    readonly property color code: "#f6dc6b"
    readonly property color link: "#a9d0ee"
    readonly property color text: "#f8f9fc"
    readonly property color image: "#b4dcc0"
    readonly property color file: "#f5b5c6"
    readonly property color quiet: white(0.13)
    readonly property color hover: white(0.08)
    readonly property string sans: "Inter Variable"
    readonly property string mono: "JetBrains Mono"

    // Smaller than in the design, with the same proportions.
    readonly property int panelWidth: 328
    readonly property int previewWidth: 360
    readonly property int previewGap: 16
    readonly property int panelHeight: clipsY + clipsHeight + footerHeight  // with all clips
    readonly property int radius: 24
    readonly property int visibleClips: 7
    readonly property int clipHeight: 40
    readonly property int clipWidth: panelWidth - 16
    readonly property int pitch: 44
    readonly property int dayHeight: 26  // the heading of a day
    readonly property int clipsHeight: visibleClips * pitch  // at most
    readonly property int clipsY: 80
    readonly property int footerHeight: 44

    // Whether the user turned animations off.
    property bool calm: false

    readonly property var panelCurve: [0.24, 1.22, 0.36, 1, 1, 1]
    readonly property var clipCurve: [0.24, 1.2, 0.36, 1, 1, 1]
    readonly property var highlightCurve: [0.24, 1.3, 0.36, 1, 1, 1]
    readonly property var ease: [0.25, 0.1, 0.25, 1, 1, 1]

    function white(amount: real): color {
        return Qt.rgba(1, 1, 1, amount);
    }
    function fade(color: color, amount: real): color {
        return Qt.rgba(color.r, color.g, color.b, amount);
    }
    function time(milliseconds: int): int {
        return calm ? 0 : milliseconds;
    }
    function solid(clip: var): color {
        switch (clip?.kind) {
        case "code": return code;
        case "link": return link;
        case "color": return clip.color;
        case "image": return image;
        case "file": return file;
        }
        return text;
    }
    function tint(clip: var): color {
        const amount = {text: 0.12, code: 0.2, link: 0.22, color: 0.5, image: 0.22, file: 0.22};
        return fade(solid(clip), amount[clip?.kind] ?? 0.12);
    }
    // Text on a solid colour: white or dark, whichever is easier to read.
    function inkOn(color: color): color {
        const part = value => value <= 0.04045 ? value / 12.92 : Math.pow((value + 0.055) / 1.055, 2.4);
        const light = 0.2126 * part(color.r) + 0.7152 * part(color.g) + 0.0722 * part(color.b);
        // Where both have the same contrast. The dark ink isn't quite black.
        return light > 0.2 ? dark : "#ffffff";
    }
}
