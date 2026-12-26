// The packs of colours, each for dark and light windows, for every system. "vstack" is the design itself: in
// Theme.qml, and on GNOME in stylesheet.css.
//
// glass is the panel, main, second and hint are what is written on it, and the others are the colours of
// the kinds of copies, which charts and switches use too. A pack only has to pick those: whatever is
// written is made readable by `complete`.

const pack = (id, name, dark, light) => {
    const palette = ([glass, main, second, hint, text, code, link, image, file]) =>
        ({glass, main, second, hint, text, code, link, image, file});
    return {id, name, dark: palette(dark), light: palette(light)};
};

export const packs = [
    pack('catppuccin', 'Catppuccin',
        ['#1e1e2e', '#cdd6f4', '#bac2de', '#a6adc8', '#cdd6f4', '#f9e2af', '#89b4fa', '#a6e3a1', '#f5c2e7'],
        ['#eff1f5', '#4c4f69', '#5c5f77', '#6c6f85', '#4c4f69', '#df8e1d', '#1e66f5', '#40a02b', '#ea76cb']),
    pack('dracula', 'Dracula',
        ['#282a36', '#f8f8f2', '#d6d8e4', '#b6bbd4', '#f8f8f2', '#f1fa8c', '#8be9fd', '#50fa7b', '#ff79c6'],
        ['#fffbeb', '#1f1f1f', '#444237', '#6c664b', '#1f1f1f', '#846e15', '#036a96', '#14710a', '#a3144d']),
    pack('everforest', 'Everforest',
        ['#2d353b', '#d3c6aa', '#bdb59d', '#9da9a0', '#d3c6aa', '#dbbc7f', '#7fbbb3', '#a7c080', '#d699b6'],
        ['#fdf6e3', '#4f5b62', '#5c6a72', '#708089', '#5c6a72', '#dfa000', '#3a94c5', '#8da101', '#df69ba']),
    pack('flexoki', 'Flexoki',
        ['#100f0f', '#cecdc3', '#b7b5ac', '#878580', '#cecdc3', '#d0a215', '#4385be', '#879a39', '#ce5d97'],
        ['#fffcf0', '#100f0f', '#403e3c', '#6f6e69', '#403e3c', '#ad8301', '#205ea6', '#66800b', '#a02f6f']),
    pack('gruvbox', 'Gruvbox',
        ['#282828', '#ebdbb2', '#d5c4a1', '#bdae93', '#ebdbb2', '#fabd2f', '#83a598', '#b8bb26', '#fb4934'],
        ['#fbf1c7', '#3c3836', '#504945', '#665c54', '#3c3836', '#d79921', '#458588', '#98971a', '#cc241d']),
    pack('kanagawa', 'Kanagawa',
        ['#1f1f28', '#dcd7ba', '#c8c093', '#a6a69c', '#dcd7ba', '#e6c384', '#7e9cd8', '#98bb6c', '#d27e99'],
        ['#f2ecbc', '#43436c', '#545464', '#716e61', '#545464', '#de9800', '#4d699b', '#6f894e', '#b35b79']),
    pack('nord', 'Nord',
        ['#2e3440', '#eceff4', '#d8dee9', '#b8c1d1', '#e5e9f0', '#ebcb8b', '#88c0d0', '#a3be8c', '#b48ead'],
        ['#eceff4', '#2e3440', '#434c5e', '#4c566a', '#3b4252', '#ebcb8b', '#5e81ac', '#a3be8c', '#bf616a']),
    pack('rose-pine', 'Rosé Pine',
        ['#191724', '#e0def4', '#c4c1dc', '#908caa', '#e0def4', '#f6c177', '#9ccfd8', '#31748f', '#ebbcba'],
        ['#faf4ed', '#464261', '#575279', '#797593', '#575279', '#ea9d34', '#56949f', '#286983', '#d7827e']),
    pack('solarized', 'Solarized',
        ['#002b36', '#eee8d5', '#93a1a1', '#839496', '#eee8d5', '#b58900', '#268bd2', '#859900', '#d33682'],
        ['#fdf6e3', '#073642', '#586e75', '#657b83', '#586e75', '#b58900', '#268bd2', '#859900', '#d33682']),
    pack('tokyo-night', 'Tokyo Night',
        ['#1a1b26', '#c0caf5', '#a9b1d6', '#8690bd', '#c0caf5', '#e0af68', '#7aa2f7', '#9ece6a', '#f7768e'],
        ['#e1e2e7', '#343b58', '#4c5272', '#6172b0', '#3760bf', '#8c6c3e', '#2e7de9', '#587539', '#f52a65']),
    pack('contrast', 'High contrast',
        ['#000000', '#ffffff', '#ffffff', '#e6e6e6', '#ffffff', '#ffe600', '#5cc8ff', '#5cff8f', '#ff8ac0'],
        ['#ffffff', '#000000', '#000000', '#262626', '#000000', '#8a6100', '#004f9e', '#00662b', '#a3004f']),
];

const parts = color => [1, 3, 5].map(start => parseInt(color.slice(start, start + 2), 16));
const isColor = value => /^#[0-9a-f]{6}$/i.test(value);

// From 0 for black to 1 for white, as people see it.
export function brightness(color) {
    const [red, green, blue] = parts(color).map(value => {
        value /= 255;
        return value <= 0.04045 ? value / 12.92 : Math.pow((value + 0.055) / 1.055, 2.4);
    });
    return 0.2126 * red + 0.7152 * green + 0.0722 * blue;
}

// How well one can be read on the other, from 1 to 21. Small text needs 4.5.
export function contrast(first, second) {
    const [low, high] = [brightness(first), brightness(second)].sort((a, b) => a - b);
    return (high + 0.05) / (low + 0.05);
}

export function mix(first, second, amount) {
    const other = parts(second);
    return `#${parts(first).map((value, index) => Math.round(value + (other[index] - value) * amount)
        .toString(16).padStart(2, '0')).join('')}`;
}

// The colour itself, or the nearest one towards black or white that can be read on the other.
export function readable(color, back, needed = 4.5) {
    const end = contrast('#ffffff', back) > contrast('#000000', back) ? '#ffffff' : '#000000';
    for (let step = 0; step < 20; step++) {
        const mixed = mix(color, end, step / 20);
        if (contrast(mixed, back) >= needed)
            return mixed;
    }
    return end;
}

// What Theme.qml needs, from what a pack picked.
export function complete(palette) {
    const {glass} = palette;
    const all = Object.assign({}, palette);
    for (const name of ['main', 'second', 'hint'])
        all[name] = readable(palette[name], glass);
    for (const name of ['code', 'link', 'image', 'file'])
        all[`${name}Ink`] = readable(palette[name], glass);
    return all;
}

// A pack from a file of the user, or null. What a palette leaves out comes from the other colours in it.
export function fromFile(id, file) {
    const palette = colors => {
        if (!colors || !['glass', 'main', 'code', 'link', 'image', 'file'].every(name => isColor(colors[name])))
            return null;
        const known = {};
        for (const name of ['glass', 'main', 'code', 'link', 'image', 'file'])
            known[name] = colors[name].toLowerCase();
        const or = (name, other) => isColor(colors[name]) ? colors[name].toLowerCase() : other;
        known.second = or('second', mix(known.main, known.glass, 0.18));
        known.hint = or('hint', mix(known.main, known.glass, 0.32));
        known.text = or('text', known.main);
        return known;
    };
    const [dark, light] = [palette(file?.dark), palette(file?.light)];
    if (!dark && !light)
        return null;
    return {id, name: String(file.name || id).slice(0, 40), dark: dark ?? light, light: light ?? dark, isOwn: true};
}

// The colours to use, or null for the design itself, also if the file of a pack is gone.
export function find(id, own, isLight) {
    const found = packs.concat(own).find(pack => pack.id === id);
    return found ? complete(isLight ? found.light : found.dark) : null;
}

// Whether a palette is one for dark windows. A file may have only one of them for both.
export const isLight = palette => brightness(palette.glass) > 0.3;

// The same for GNOME, whose styles are in files: what stylesheet.css has for its own light design.
export function css({glass, main, second, hint, code}) {
    const over = amount => mix(glass, main, amount);
    const ink = readable(glass, code);
    return `.vstack-panel.packed, .vstack-pill.packed { background-color: ${glass}; color: ${main}; border-color: ${over(0.18)}; }
.packed .vstack-clear:hover { background-color: ${over(0.12)}; }
.packed .vstack-clear:active { background-color: ${over(0.2)}; }
.packed .vstack-empty, .packed .vstack-pill-title { color: ${hint}; }
.packed .vstack-card { background-color: ${over(0.06)}; }
.packed .vstack-card:hover { background-color: ${over(0.12)}; }
.packed .vstack-card.selected { background-color: ${over(0.12)}; border-color: ${code}; }
.packed .vstack-card:active { background-color: ${over(0.18)}; }
.packed .vstack-thumbnail, .packed .vstack-file-icon, .packed .vstack-action, .packed .vstack-order { color: ${second}; }
.packed .vstack-action:hover, .packed .vstack-order:hover { background-color: ${over(0.2)}; }
.packed .vstack-action:active { background-color: ${over(0.28)}; }
.packed .vstack-action.pinned { color: ${readable(code, over(0.16), 3)}; background-color: ${over(0.16)}; }
.packed .vstack-order.placed, .packed .vstack-start { background-color: ${main}; color: ${glass}; }
.packed .vstack-order.placed:hover, .packed .vstack-start:hover { background-color: ${mix(main, glass, 0.12)}; }
.packed .vstack-start:active { background-color: ${mix(main, glass, 0.2)}; }
.packed .vstack-forget { background-color: ${over(0.12)}; }
.packed .vstack-forget:hover { background-color: ${over(0.2)}; }
.packed .vstack-forget:active { background-color: ${over(0.28)}; }
.packed .vstack-search { background-color: ${over(0.06)}; color: ${main}; border-color: ${over(0.3)}; caret-color: ${main}; selected-color: ${ink}; selection-background-color: ${code}; }
.packed .vstack-search:focus { border-color: ${over(0.55)}; }
.packed .vstack-editor { background-color: ${over(0.06)}; }
.packed .vstack-field { color: ${main}; caret-color: ${main}; selected-color: ${ink}; selection-background-color: ${code}; }
.packed .vstack-pill-bar { background-color: ${code}; }
`;
}
