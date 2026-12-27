// Run: gjs -m tests/packs.test.js
import {brightness, complete, contrast, find, fromFile, isLight, mix, packs, readable} from '../ui/packs.mjs';
import {designs, packOf} from '../ui/designs.mjs';

const check = (ok, message) => {
    if (!ok)
        throw new Error(message);
};

check(Math.abs(contrast('#000000', '#ffffff') - 21) < 0.01, 'black on white');
check(contrast('#777777', '#777777') === 1, 'the same colour');
check(mix('#000000', '#ffffff', 0.5) === '#808080', 'mixed');
check(readable('#ffffff', '#000000') === '#ffffff', 'what can be read stays');
check(contrast(readable('#ffff00', '#ffffff'), '#ffffff') >= 4.5, 'yellow on white gets darker');

check(new Set(packs.map(({id}) => id)).size === packs.length, 'each has its own name');
check(new Set(designs.map(({id}) => id)).size === designs.length, 'each design has its own name');
for (const {id, dark, light} of packs.concat(designs.map(packOf).filter(pack => pack))) {
    check(!isLight(dark) && isLight(light), `${id} has a dark and a light one`);
    for (const palette of [dark, light]) {
        for (const [name, color] of Object.entries(palette))
            check(/^#[0-9a-f]{6}$/.test(color), `${id}: ${name} is ${color}`);
        const all = complete(palette);
        for (const name of ['main', 'second', 'hint', 'codeInk', 'linkInk', 'imageInk', 'fileInk'])
            check(contrast(all[name], all.glass) >= 4.5, `${id}: ${name} can be read`);
        check(contrast(all.main, all.glass) >= contrast(all.hint, all.glass), `${id}: main stands out`);
        // What is chosen has the glass written on the main colour, so that is covered too.
        check(new Set(['code', 'link', 'image', 'file'].map(name => palette[name])).size === 4, `${id}: four colours`);
        check(!/undefined|NaN/.test(Object.values(all).join()), `${id}: nothing is missing`);
    }
}

const least = {glass: '#101010', main: '#EEEEEE', code: '#ffff00', link: '#00ffff', image: '#00ff00', file: '#ff00ff'};
const own = fromFile('mine', {name: 'Mine', dark: least});
check(own.name === 'Mine' && own.light === own.dark && own.dark.main === '#eeeeee', 'one palette is enough');
check(brightness(own.dark.hint) < brightness(own.dark.second), 'what is left out is made');
check(fromFile('a', {dark: {...least, glass: 'red'}}) === null, 'not a colour');
check([null, 1, 'x', [], {}].every(file => fromFile('a', file) === null), 'not a pack');
check(find('mine', [own], true).glass === '#101010', 'found among those of the user');
check(find('vstack', [], true) === null && find('gone', [], false) === null, 'the design itself otherwise');
console.log('packs: ok');
