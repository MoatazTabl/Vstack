pragma Singleton
import QtQuick
import Vstack
import "designs.mjs" as Designs
import "packs.mjs" as Packs

// Sizes and colours of the design. All sizes are logical pixels.
QtObject {
    id: theme

    // Light or dark, as the user or KDE has it.
    property bool wantsLight: false
    // The colours that the user picked, and those from files of the user.
    property string packId: "vstack"
    property var ownPacks: []
    // The shapes, the font, and what else makes the look. See designs.mjs.
    property string designId: "vstack"
    readonly property var design: Designs.find(designId)
    readonly property var designs: Designs.designs
    // How it draws its parts: a Look, or null for the first one.
    property var look: null
    // Null for the first design with its own colours, which are here. "vstack" is the design itself in all of them.
    readonly property var pack: Packs.find(packId, ownPacks, wantsLight) ?? Packs.of(Designs.packOf(design), wantsLight)
    // A pack of the user may have only one of the two.
    readonly property bool light: pack ? Packs.isLight(pack) : wantsLight
    // All that can be picked, with the five colours that tell them apart.
    readonly property var packs: [design.dark ? shownOf(Designs.packOf(design), "vstack") : {
            id: "vstack",
            name: "Vstack",
            shown: wantsLight ? ["#f3f5f8", "#15191f", "#f2cf3f", "#84bdea", "#8fd0a3", "#f094ad"] : ["#11151b", "#f3f5f7", "#f6dc6b", "#a9d0ee", "#b4dcc0", "#f5b5c6"]
        }].concat(Packs.packs.concat(ownPacks).map(pack => shownOf(pack, pack.id)))

    // Whether everything is written from the right, as in Arabic. See Flip.qml.
    property bool rtl: false
    // Where a line of text starts and ends.
    readonly property int start: rtl ? Text.AlignRight : Text.AlignLeft
    readonly property int end: rtl ? Text.AlignLeft : Text.AlignRight
    // For days and times. The Arabic one has the digits that sizes and versions have too.
    readonly property var locale: Qt.locale(rtl ? "ar_AE" : "en_US")

    readonly property color dark: "#15191f"  // on the solid colours, in both themes
    readonly property color main: pack ? pack.main : light ? "#15191f" : "#f3f5f7"
    readonly property color second: pack ? pack.second : light ? "#48515d" : "#c9d0d9"
    readonly property color hint: pack ? pack.hint : light ? "#5b6572" : "#b9c1cc"
    readonly property color glass: pack ? pack.glass : light ? "#f3f5f8" : "#11151b"
    // How see-through it is, where what is behind it is blurred: "clear", "normal" or "solid".
    property string glassKind: "normal"
    readonly property bool seeThrough: Ui.blurs && !design.solid && glassKind !== "solid"
    // That of the design, and what is used: nothing can be seen through it where it isn't blurred.
    readonly property real glassAim: design.glass[light ? "light" : "dark"][glassKind === "clear" ? 1 : 0]
    readonly property real glassOpacity: seeThrough && (Ui.system !== "Windows" || Ui.behind) ? glassAim : 1
    // How far the edge of a panel bends what is behind it, below 0 if the panel is light.
    readonly property int bend: design.bends && glassKind !== "solid" ? (light ? -26 : 26) : 0
    readonly property color code: pack ? pack.code : light ? "#f2cf3f" : "#f6dc6b"
    readonly property color link: pack ? pack.link : light ? "#84bdea" : "#a9d0ee"
    readonly property color text: pack ? pack.text : light ? "#2a313b" : "#f8f9fc"
    readonly property color image: pack ? pack.image : light ? "#8fd0a3" : "#b4dcc0"
    readonly property color file: pack ? pack.file : light ? "#f094ad" : "#f5b5c6"
    // The lines around a panel, and around what is on it.
    readonly property color edge: design.id === "edgerunner" ? code : fade(main, 0.6)
    readonly property color line: fade(main, 0.45)
    // On the chosen one of several values.
    readonly property color thumbInk: ({main: main, code: inkOn(code)})[design.thumb] ?? strongInk
    readonly property color quiet: over(0.13)
    readonly property color hover: over(0.08)
    // What stands out most, such as what is chosen, and what is written on it.
    readonly property color strong: pack ? pack.main : light ? "#15191f" : "#ffffff"
    readonly property color strongInk: pack ? pack.glass : light ? "#ffffff" : dark
    readonly property color strongHover: pack ? fade(pack.glass, 0.12) : light ? fade("#ffffff", 0.14) : fade(dark, 0.1)
    // Behind something that slides or fills up.
    readonly property color well: light ? fade(dark, 0.1) : fade("#000000", 0.28)
    readonly property color focus: pack ? pack.linkInk : light ? "#1f6fb5" : link
    // The same colours as text, which has to be darker on a light panel.
    readonly property color codeInk: pack ? pack.codeInk : light ? "#745600" : code
    readonly property color linkInk: pack ? pack.linkInk : light ? "#1c5c93" : link
    readonly property color imageInk: pack ? pack.imageInk : light ? "#1f6a3a" : image
    readonly property color fileInk: pack ? pack.fileInk : light ? "#a42f55" : file
    // The parts of code, by the names that face.rs gives them.
    readonly property var syntax:({
            keyword: fileInk,
            "function": linkInk,
            text: imageInk,
            number: codeInk,
            comment: light || pack ? hint : "#aab4c0"
        })
    // The numbers of the lines of code, and what is behind them, where the code goes under them.
    readonly property color lineInk: light || pack ? hint : "#aab4c0"
    readonly property color lineBack: pack ? Packs.mix(pack.glass, pack.main, 0.07) : light ? "#e7eaee" : "#20242a"
    readonly property color lineChosen: pack ? Packs.mix(pack.glass, pack.code, light ? 0.34 : 0.25) : light ? "#f1e2a0" : "#4b4838"
    readonly property string sans: design.sans
    readonly property string mono: "JetBrains Mono"

    // Smaller than in the design, with the same proportions.
    readonly property int panelWidth: 328
    readonly property int previewWidth: 360
    readonly property int previewGap: 16
    readonly property int panelHeight: clipsY + clipsHeight + footerHeight  // with all clips
    readonly property int radius: design.radius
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
    function px(size: real): int {
        return Math.round(size * design.textScale);
    }
    function weight(wanted: int): int {
        return wanted > 600 && design.weights[2] === 600 ? wanted : design.weights[wanted >= 600 ? 2 : wanted >= 500 ? 1 : 0];
    }
    // Corners that are round in the first design.
    function round(radius: real): real {
        return radius * design.round;
    }
    function shownOf(pack: var, id: string): var {
        const colors = wantsLight ? pack.light : pack.dark;
        return {
            id: id,
            name: pack.name,
            shown: [colors.glass, colors.main, colors.code, colors.link, colors.image, colors.file]
        };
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
    // The same colours, for lines on the panel.
    function solidInk(clip: var): color {
        return ({code: codeInk, link: linkInk, image: imageInk, file: fileInk})[clip?.kind] ?? main;
    }
    // Behind the clip that is chosen, and what is written on that.
    function chosen(clip: var): color {
        return design.chosen === "kind" || design.chosen === "accent" && clip?.kind === "color" ? solid(clip) : design.chosen === "accent" ? theme[design.accent] : over(0.14);
    }
    function chosenInk(clip: var): color {
        return design.chosen === "quiet" ? main : inkOn(chosen(clip));
    }
    function tint(clip: var): color {
        if (!design.rows)
            return "transparent";
        const amount = light ? {text: 0.07, code: 0.34, link: 0.34, color: 0.36, image: 0.36, file: 0.32} : {text: 0.12, code: 0.2, link: 0.22, color: 0.5, image: 0.22, file: 0.22};
        return fade(solid(clip), amount[clip?.kind] ?? 0.12);
    }
    // On a button that matters most, whose design may not use its colour.
    function inkOnBack(back: color, wanted: color): color {
        return ({plain: main, main: strongInk})[design.button] ?? wanted;
    }
    // Text on a solid colour: white or dark, whichever is easier to read.
    function inkOn(color: color): color {
        const part = value => value <= 0.04045 ? value / 12.92 : Math.pow((value + 0.055) / 1.055, 2.4);
        const light = 0.2126 * part(color.r) + 0.7152 * part(color.g) + 0.0722 * part(color.b);
        // Where both have the same contrast. The dark ink isn't quite black.
        return light > 0.2 ? dark : "#ffffff";
    }
}
