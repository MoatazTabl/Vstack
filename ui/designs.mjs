// The designs: how all windows look, for every system. A pack of colours (packs.mjs) goes with any of them, and every
// design has colours of its own.
//
// Only what is different from "vstack" is written here. Sizes and places are the same in all, so nothing has to be laid
// out again.

const usual = {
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
    // The lines around the panels, and around what is on them.
    edge: 1,
    line: 0,
    // Behind the panel: "soft", "hard" or "none".
    shadow: 'soft',
    // Never see-through.
    solid: false,
    // Where panels are see-through. The first is without the choice of the user, the second with more.
    glass: {dark: [0.84, 0.66], light: [0.9, 0.76]},
    // Whether every copy has a field in the colour of its kind, and its icon too.
    rows: true,
    chips: true,
    // What is chosen has the colour of its kind, that of the design ("accent"), or hardly any ("quiet").
    chosen: 'kind',
    accent: 'code',
    // "light" from above, a "gloss", a "bevel", "lines" of a screen, or a "cut" corner.
    extra: 'light',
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
        radius: 30, extra: 'gloss', glass: {dark: [0.74, 0.62], light: [0.66, 0.54]},
    },
    ['#141a24', '#ffffff', '#e8edf5', '#d5dce8', '#ffffff', '#ffd60a', '#64b5ff', '#5ee38a', '#ff7eb0'],
    ['#f6f9fd', '#0b1017', '#232c38', '#36414f', '#1d2530', '#ffc400', '#4aa3ff', '#4fd07a', '#ff6fa3']),
    design('minimal', 'Minimal', {
        radius: 12, round: 0.5, rows: false, chips: false, chosen: 'quiet', extra: '', accent: 'main',
        glass: {dark: [0.92, 0.78], light: [0.94, 0.82]},
    },
    ['#161616', '#f2f2f2', '#b4b4b4', '#9a9a9a', '#e4e4e4', '#e4e4e4', '#c4d3e4', '#c6dccb', '#e4c8d0'],
    ['#fbfbfb', '#161616', '#555555', '#6a6a6a', '#2a2a2a', '#2a2a2a', '#33506e', '#2f5a3c', '#7a3348']),
    design('retro', 'Retro', {
        sans: 'VT323', fonts: ['VT323-Regular'], textScale: 1.28, weights: [400, 400, 400],
        radius: 0, round: 0, shadow: 'hard', solid: true, rows: false, chosen: 'accent', accent: 'link', extra: 'bevel',
    },
    ['#3a3d4a', '#f4f1e4', '#dcd8c6', '#c4c1b3', '#f4f1e4', '#ffd75e', '#7fb2ff', '#7fd8a0', '#ff9a8a'],
    ['#c3c3c3', '#000000', '#2a2a2a', '#3c3c3c', '#1c1c1c', '#ffcc33', '#000a80', '#0a7a3c', '#a01830']),
    design('terminal', 'Terminal', {
        sans: 'JetBrains Mono', textScale: 0.92, weights: [400, 400, 400],
        radius: 6, round: 0, line: 1, rows: false, chips: false, chosen: 'accent', accent: 'main', extra: 'lines',
        glass: {dark: [0.9, 0.76], light: [0.94, 0.84]},
    },
    ['#050b07', '#66ff8c', '#45cc69', '#3dab5b', '#66ff8c', '#ffd166', '#66d9ff', '#a6ff66', '#ff7ab8'],
    ['#f2f5ec', '#0c4a1e', '#2a6339', '#3c6e49', '#0c4a1e', '#8a6100', '#075f86', '#2f6b0a', '#9c1f5c']),
    design('edgerunner', 'Edgerunner', {
        sans: 'Rajdhani', fonts: ['Rajdhani-Medium', 'Rajdhani-Bold'], textScale: 1.14, weights: [500, 500, 700],
        radius: 0, round: 0, edge: 2, line: 1, solid: true, chosen: 'accent', accent: 'code', extra: 'cut',
    },
    ['#0c0a12', '#f7f3d7', '#7feaf2', '#6fbfd0', '#f7f3d7', '#fcee0a', '#00f0ff', '#2bff9a', '#ff2a6d'],
    ['#fcee0a', '#0c0a12', '#2b2716', '#3f3a18', '#0c0a12', '#0c0a12', '#006c7a', '#00603a', '#c4003f']),
    design('paper', 'Paper', {
        sans: 'Lora', fonts: ['LoraVariable'], textScale: 1.02,
        radius: 4, round: 0.2, solid: true, rows: false, chosen: 'quiet', extra: '',
    },
    ['#2a2622', '#f1e8da', '#d6cab8', '#b9ad9b', '#f1e8da', '#e3b867', '#8fb4cf', '#a5bf8c', '#d99a90'],
    ['#f8f2e6', '#2b2118', '#57493b', '#6a5b4b', '#3b3026', '#c98f2b', '#3e6f94', '#5f7f3f', '#a8433a']),
    design('bold', 'Bold', {
        radius: 14, round: 0.6, edge: 3, line: 2, solid: true, shadow: 'hard', extra: '',
    },
    ['#1d1b2e', '#ffffff', '#dcd8f2', '#c0bbdf', '#ffffff', '#ffd93d', '#6bcbff', '#6bff95', '#ff7ac6'],
    ['#fff6e0', '#000000', '#2b2b2b', '#454545', '#000000', '#ffd93d', '#4db8ff', '#4fe07c', '#ff6fb5']),
];

export const find = id => designs.find(design => design.id === id) ?? designs[0];

/** The colours of a design as a pack, or null if those are in Theme.qml. */
export const packOf = ({id, name, dark, light}) => dark ? {id, name, dark, light} : null;
