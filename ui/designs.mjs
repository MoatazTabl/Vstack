// The designs: how all windows look, for every system. A pack of colours (packs.mjs) goes with any of them, and every
// design has colours of its own.
//
// Only what is different from "vstack" is written here. Sizes and places are the same in all, so nothing has to be laid
// out again.

const usual = {
    // The file that draws its parts, or empty for the first one, whose drawings are where they are used. See Look.qml.
    look: '',
    sans: 'Inter Variable',
    // Files in ui/fonts. They are only read when the design is used.
    fonts: [],
    // Some fonts look smaller or larger than others.
    textScale: 1,
    // The weights of the font, for normal, medium and bold text.
    weights: [400, 500, 600],
    // The corners of the panels, and how round everything on them is, from 0 to 1.
    radius: 24,
    round: 1,
    // Whether there is a soft shadow behind a panel.
    shadow: true,
    // Never see-through. Otherwise how much of the panel is its own colour: usually, and if the user wants to see more.
    solid: false,
    glass: {dark: [0.84, 0.66], light: [0.9, 0.76]},
    // Whether the edge bends what is behind it.
    bends: false,
    // Whether every copy has a field in the colour of its kind, and its icon too.
    rows: true,
    chips: true,
    // Whether only the chosen copy shows its buttons.
    calmRows: false,
    // What is chosen has the colour of its kind, that of the design ("accent"), or hardly any ("quiet").
    chosen: 'kind',
    accent: 'code',
    // What is written on the chosen one of several values, and on a button that matters most: "main" is the usual
    // colour of text for the first, and that of the panel for the second. "plain" buttons have the usual one.
    thumb: 'strong',
    button: 'own',
    // Whether windows have a bar with their title, as in old systems.
    bar: false,
    // The top of the popup: where the icon is, x, y and height of the text and its size, the buttons, y and height of
    // the tabs.
    places: {icon: [16, 15], text: [42, 3, 40], size: 15, buttons: 10, tabs: [46, 26]},
    searchIcon: true,
    cursor: 1.5,
    // Null for the colours in Theme.qml.
    dark: null,
    light: null,
};

const palette = ([glass, main, second, hint, text, code, link, image, file]) =>
    ({glass, main, second, hint, text, code, link, image, file});
const design = (id, name, parts, dark, light) =>
    Object.assign({}, usual, parts, {id, name, dark: dark && palette(dark), light: light && palette(light)});

export const designs = [
    design('vstack', 'Vstack', {}),
    design('liquid', 'Liquid glass', {
        look: 'LookLiquid', radius: 30, bends: true, rows: false, chosen: 'quiet', thumb: 'main',
        glass: {dark: [0.74, 0.56], light: [0.68, 0.5]},
    },
    ['#1a1f2a', '#ffffff', '#e6eaf2', '#d2d8e4', '#aab2c0', '#ffd60a', '#4aa8ff', '#3fdc68', '#ff6b88'],
    ['#f6f9fd', '#0b1017', '#2a333f', '#3a4552', '#6e7784', '#ffb800', '#0a7aff', '#28c04f', '#ff2d55']),
    design('minimal', 'Minimal', {
        look: 'LookMinimal', radius: 12, round: 0.4, rows: false, chips: false, calmRows: true, chosen: 'quiet',
        thumb: 'main', button: 'main', glass: {dark: [0.92, 0.78], light: [0.94, 0.82]},
    },
    ['#161616', '#f2f2f2', '#a8a8a8', '#949494', '#e4e4e4', '#e4e4e4', '#c4d3e4', '#c6dccb', '#e4c8d0'],
    ['#fbfbfb', '#161616', '#5c5c5c', '#6e6e6e', '#2a2a2a', '#2a2a2a', '#33506e', '#2f5a3c', '#7a3348']),
    design('retro', 'Retro', {
        look: 'LookRetro', sans: 'VT323', fonts: ['VT323-Regular'], textScale: 1.3, weights: [400, 400, 400],
        radius: 0, round: 0, shadow: false, solid: true, rows: false, chosen: 'accent', accent: 'link',
        thumb: 'main', button: 'plain', bar: true,
        places: {icon: [13, 31], text: [34, 27, 24], size: 13, buttons: 26, tabs: [55, 21]},
    },
    ['#3a3d4a', '#f4f1e4', '#dcd8c6', '#c4c1b3', '#f4f1e4', '#ffd75e', '#7fb2ff', '#7fd8a0', '#ff9a8a'],
    ['#c0c0c0', '#000000', '#222222', '#3c3c3c', '#ffffff', '#ffcc33', '#000080', '#0a7a3c', '#a01830']),
    design('terminal', 'Terminal', {
        look: 'LookTerminal', sans: 'JetBrains Mono', textScale: 0.92, weights: [500, 500, 500],
        radius: 6, round: 0, rows: false, chips: false, calmRows: true, chosen: 'accent', accent: 'main',
        searchIcon: false, cursor: 8, glass: {dark: [0.9, 0.76], light: [0.94, 0.84]},
    },
    ['#050b07', '#66ff8c', '#45cc69', '#3dab5b', '#66ff8c', '#ffd166', '#66d9ff', '#a6ff66', '#ff7ab8'],
    ['#f2f5ec', '#0c4a1e', '#2a6339', '#3c6e49', '#0c4a1e', '#8a6100', '#075f86', '#2f6b0a', '#9c1f5c']),
    design('edgerunner', 'Edgerunner', {
        look: 'LookEdgerunner', sans: 'Rajdhani', fonts: ['Rajdhani-Medium', 'Rajdhani-Bold'], textScale: 1.14,
        weights: [500, 500, 700], radius: 0, round: 0, solid: true, shadow: false, rows: false, chosen: 'accent', thumb: 'code',
    },
    ['#0c0a12', '#f7f3d7', '#7feaf2', '#6fbfd0', '#f7f3d7', '#fcee0a', '#00f0ff', '#2bff9a', '#ff2a6d'],
    ['#fcee0a', '#0c0a12', '#2b2716', '#3f3a18', '#0c0a12', '#0c0a12', '#006c7a', '#00603a', '#c4003f']),
    design('paper', 'Paper', {
        look: 'LookPaper', sans: 'Lora', fonts: ['LoraVariable'], textScale: 1.02, radius: 2, round: 0, solid: true,
        rows: false, chips: false, calmRows: true, chosen: 'quiet', thumb: 'main', button: 'main',
    },
    ['#2a2622', '#f1e8da', '#d6cab8', '#b9ad9b', '#f1e8da', '#e3b867', '#8fb4cf', '#a5bf8c', '#d99a90'],
    ['#f8f2e6', '#2b2118', '#57493b', '#6a5b4b', '#3b3026', '#f2c230', '#3e6f94', '#5f7f3f', '#a8433a']),
    design('bold', 'Bold', {
        look: 'LookBold', radius: 16, round: 0.6, solid: true, shadow: false, rows: false, thumb: 'code',
        weights: [500, 600, 700],
    },
    ['#1d1b2e', '#ffffff', '#dcd8f2', '#c0bbdf', '#ffffff', '#ffd93d', '#6bcbff', '#6bff95', '#ff7ac6'],
    ['#fff6e0', '#000000', '#2b2b2b', '#454545', '#ffffff', '#ffd93d', '#4db8ff', '#4fe07c', '#ff6fb5']),
];

export const find = id => designs.find(design => design.id === id) ?? designs[0];

/** The colours of a design as a pack, or null if those are in Theme.qml. */
export const packOf = ({id, name, dark, light}) => dark ? {id, name, dark, light} : null;
