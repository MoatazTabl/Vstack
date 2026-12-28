// Every text has to be in ui/ar.json, with the same values, and nothing else is there.
import {readFileSync, readdirSync} from 'node:fs';

import {designs} from '../ui/designs.mjs';

const arabic = JSON.parse(readFileSync('ui/ar.json', 'utf8'));
const english = JSON.parse(readFileSync('ui/en.json', 'utf8'));
const problems = [];
const used = new Map();
const unescape = text => JSON.parse(`"${text}"`);

const look = (file, pattern) => {
    for (const [, text] of readFileSync(file, 'utf8').matchAll(pattern))
        used.set(unescape(text), file);
};
for (const name of readdirSync('ui')) {
    if (name.endsWith('.qml'))
        look(`ui/${name}`, /qsTr\("((?:[^"\\]|\\.)*)"/g);
    if (name.endsWith('.cpp')) {
        look(`ui/${name}`, /translate\("", "((?:[^"\\]|\\.)*)"/g);
        look(`ui/${name}`, /\btr\("((?:[^"\\]|\\.)*)"/g);
        look(`ui/${name}`, /\b(?:named\(.*, |add\()"((?:[^"\\]|\\.)*)"/g);
    }
}
for (const crate of readdirSync('crates')) {
    for (const name of readdirSync(`crates/${crate}/src`)) {
        if (name.endsWith('.rs') && name !== 'words.rs') {
            look(`crates/${crate}/src/${name}`, /\btr!\(\s*"((?:[^"\\]|\\.)*)"/g);
            look(`crates/${crate}/src/${name}`, /\bcount\(\s*"((?:[^"\\]|\\.)*)"/g);
        }
    }
}
// Those that come from a variable: the pages, titles of windows, and what crates/monitor says about programs.
for (const {name} of designs)
    used.set(name, 'ui/designs.mjs');
for (const text of ['General', 'Design', 'Themes', 'Popup', 'History', 'Privacy', 'Updates', 'Modules', 'Vstack settings',
    'Keep paused', 'Pause until I resume',
    'Running', 'Waiting', 'Paused', 'Ended', 'Waiting for a disk', 'Charging', 'In use', 'Full', 'Not charging',
    'The system needs this program.', 'That is this window. Close it instead.', 'There is no such signal.',
    'Only an administrator may do that.', 'Windows has no signals.', 'Review the process tree first.',
    'The process tree changed. Review it again before quitting.'])
    used.set(text, 'a variable');
const newer = /NEWER: &str =\s*"((?:[^"\\]|\\.)*)"/.exec(readFileSync('crates/ipc/src/lib.rs', 'utf8'));
used.set(unescape(newer[1]), 'crates/ipc');

const values = text => [...new Set(text.match(/%[1-9n]/g) ?? [])].sort().join();
for (const [text, file] of used) {
    const word = arabic[text];
    if (word === undefined) {
        problems.push(`missing: ${JSON.stringify(text)} (${file})`);
        continue;
    }
    const counts = text.includes('%n');
    if (counts !== Array.isArray(word) || counts && word.length !== 5)
        problems.push(`a text needs five forms if it has %n, and one otherwise: ${text}`);
    if (counts && english[text]?.length !== 2)
        problems.push(`not in en.json with two forms: ${text}`);
    // One and two are words in Arabic, without the number.
    for (const form of counts ? word.slice(2) : [word]) {
        if (values(form) !== values(text))
            problems.push(`other values: ${text}`);
    }
}
for (const text of [...Object.keys(arabic), ...Object.keys(english)]) {
    if (!used.has(text))
        problems.push(`not used: ${text}`);
}
console.log(problems.join('\n') || `${used.size} texts are in Arabic`);
process.exitCode = problems.length ? 1 : 0;
