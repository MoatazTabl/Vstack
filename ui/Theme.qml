pragma Singleton
import QtQuick

// Sizes and colours of the design. All sizes are logical pixels.
QtObject {
    // Light or dark, as the user or KDE has it.
    property bool light: false

    readonly property color dark: "#15191f"  // on the solid colours, in both themes
    readonly property color main: light ? "#15191f" : "#f3f5f7"
    readonly property color second: light ? "#48515d" : "#c9d0d9"
    readonly property color hint: light ? "#5b6572" : "#b9c1cc"
    readonly property color glass: light ? "#f3f5f8" : "#11151b"
    readonly property real glassOpacity: light ? 0.9 : 0.84  // where what is behind it is blurred
    readonly property color code: light ? "#f2cf3f" : "#f6dc6b"
    readonly property color link: light ? "#84bdea" : "#a9d0ee"
    readonly property color text: light ? "#2a313b" : "#f8f9fc"
    readonly property color image: light ? "#8fd0a3" : "#b4dcc0"
    readonly property color file: light ? "#f094ad" : "#f5b5c6"
    readonly property color quiet: over(0.13)
    readonly property color hover: over(0.08)
    // What stands out most, such as what is chosen, and what is written on it.
    readonly property color strong: light ? "#15191f" : "#ffffff"
    readonly property color strongInk: light ? "#ffffff" : dark
    readonly property color strongHover: light ? fade("#ffffff", 0.14) : fade(dark, 0.1)
    // Behind something that slides or fills up.
    readonly property color well: light ? fade(dark, 0.1) : fade("#000000", 0.28)
    readonly property color focus: light ? "#1f6fb5" : link
    // The same colours as text, which has to be darker on a light panel.
    readonly property color codeInk: light ? "#745600" : code
    readonly property color linkInk: light ? "#1c5c93" : link
    readonly property color imageInk: light ? "#1f6a3a" : image
    readonly property color fileInk: light ? "#a42f55" : file
    // The parts of code, by the names that face.rs gives them.
    readonly property var syntax:({
            keyword: fileInk,
            "function": linkInk,
            text: imageInk,
            number: codeInk,
            comment: light ? hint : "#aab4c0"
        })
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

    // A layer on the panel that sets something apart.
    function over(amount: real): color {
        return light ? fade(dark, amount * 0.75) : Qt.rgba(1, 1, 1, amount);
    }
    function fade(color: color, amount: real): color {
        return Qt.rgba(color.r, color.g, color.b, amount);
    }
    // Put the colours into a line of code.
    function paint(line: string): string {
        return line.replace(/<font color="(\w+)">/g, (_, part) => `<font color="${syntax[part]}">`);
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
        const amount = light ? {text: 0.07, code: 0.34, link: 0.34, color: 0.36, image: 0.36, file: 0.32} : {text: 0.12, code: 0.2, link: 0.22, color: 0.5, image: 0.22, file: 0.22};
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
