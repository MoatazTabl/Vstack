// Run: tests/daemon.sh (a real daemon in a throwaway session)
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';

import {Daemon} from '../extension/daemon.js';
import {TEXT, makeItem} from '../extension/history.js';

const check = (ok, message) => {
    if (!ok)
        throw new Error(message);
};
const sleep = ms => new Promise(resolve => GLib.timeout_add(GLib.PRIORITY_DEFAULT, ms, () => {
    resolve();
    return GLib.SOURCE_REMOVE;
}));
const until = async (test, message) => {
    for (let i = 0; !test(); i++) {
        check(i < 100, `timed out: ${message}`);
        await sleep(50);
    }
};
const copy = text => makeItem(text, new Map([[TEXT, new GLib.Bytes(new TextEncoder().encode(text))]]));
const push = item => daemon.push({type: 'add', id: item.id, item});

let recent = null;
let notices = 0;
let items = [];
const damaged = [];
const start = () => new Daemon(loaded => {
    items = loaded;
    recent = items.map(({text}) => text).join();
}, () => {}, () => notices++, path => {
    damaged.push(path);
    items.toReversed().forEach(push);  // like the extension
});
let daemon = start();
await until(() => recent === '', 'an empty history is loaded');

const bad = makeItem('bad', new Map());  // the daemon refuses items without a format
push(copy('before'));
push(bad);
push(copy('after'));
const found = async query => (await daemon.search(query)).map(({text}) => text).join();
check(await found('after') === 'after', 'copies after a rejected one are saved, and search works');
check(await found('before') === 'before', 'copies before it too');
check(await found('bad') === '', 'the rejected one is not');
check(notices === 1, `one notice, not ${notices}`);

daemon.destroy();  // like a screen lock
recent = null;
daemon = start();
await until(() => recent !== null, 'the history is loaded again');
check(recent === 'bad,after,before', `the unsaved copy is still listed: ${recent}`);

daemon.push({type: 'remove', id: bad.id});
await daemon.search('x');
check(daemon._queue.ops.length === 0, 'removing it empties the queue');
check(damaged.length === 0, 'nothing is damaged yet');

// A pinned copy that is older than all that are listed.
const pinned = copy('pinned');
push(pinned);
daemon.push({type: 'pin', id: pinned.id, pinned: true});
const fillers = Array.from({length: 205}, (_, n) => copy(`filler${n}`));
fillers.forEach(push);
await daemon.search('x');
daemon.destroy();
recent = null;
daemon = start();
await until(() => recent !== null, 'a long history is loaded');
check(items.length === 201 && items[200].text === 'pinned', `an old pinned copy is listed: ${items.length}`);
[pinned, ...fillers].forEach(({id}) => daemon.push({type: 'remove', id}));
await daemon.search('x');
daemon.destroy();
recent = null;
daemon = start();
await until(() => recent !== null, 'the short history is loaded');
check(recent === 'after,before', `only these are left: ${recent}`);

// The file breaks while the daemon is using it.
const folder = `${GLib.getenv('XDG_DATA_HOME')}/vstack`;
const file = `${folder}/history.db`;
const run = (...args) => {
    const [, out] = Gio.Subprocess.new(args, Gio.SubprocessFlags.STDOUT_PIPE).communicate_utf8(null, null);
    return out.trim();
};
const breakFile = () => run('dd', 'if=/dev/urandom', `of=${file}`, 'bs=4096', 'count=20', 'conv=notrunc', 'status=none');
daemon.push({type: 'pin', id: items.find(({text}) => text === 'before').id, pinned: true});
items.find(({text}) => text === 'before').pinned = true;
items = items.filter(({text}) => text !== 'bad');
await daemon.search('x');
breakFile();
push(copy('later'));
await until(() => damaged.length === 1, 'the damage is reported');
check(damaged[0] === `${folder}/history-damaged-1.db`, damaged[0]);
check(await found('later') === 'later', 'the copy that hit the damage is saved');
check(await found('after') === 'after', 'the latest copies are in the new file');
check((await daemon.search('before'))[0].pinned, 'with their pins');
check(run('stat', '-c', '%a', file, damaged[0]) === '600\n600', 'both files are private');

daemon.destroy();
recent = null;
daemon = start();
await until(() => recent !== null, 'the history is loaded after the damage');
check(recent.split(',').sort().join() === 'after,before,later', `everything is there: ${recent}`);
check(damaged.length === 1, 'a screen lock does not repeat the notice');

// The file is already broken when the list is loaded.
daemon.destroy();
breakFile();
recent = null;
daemon = start();
await until(() => recent !== null, 'the history is loaded from a new file');
check(damaged.length === 2, 'reported again');
check(recent.split(',').sort().join() === 'after,before,later', `the list is not lost: ${recent}`);

// The file is already broken when the daemon starts.
daemon.destroy();
run('pkill', '-9', '-f', GLib.getenv('VSTACK_DAEMON'));
breakFile();
items = [];  // like a new login
recent = null;
daemon = start();
await until(() => recent !== null && damaged.length === 3, 'the daemon starts with a damaged file');
push(copy('fresh'));
check(await found('fresh') === 'fresh', 'new copies are saved');

// Clearing many copies. The benchmark in crates/core checks the speed with more of them.
for (let i = 0; i < 900; i++)
    push(copy(`number ${i} ${'some ordinary words '.repeat(10)}`));
await daemon.search('x');
const size = () => Number(run('stat', '-c', '%s', file));
const full = size();
const clearing = GLib.get_monotonic_time();
daemon.push({type: 'clear'});
await daemon.search('x');
const seconds = (GLib.get_monotonic_time() - clearing) / 1e6;
check(daemon._queue.ops.length === 0 && await found('ordinary') === '', 'everything is cleared');
check(seconds < 3, `clearing took ${seconds.toFixed(1)} s`);
check(size() < full / 2, `the file shrinks: ${full} to ${size()} bytes`);
check(notices === 1, 'damage is not reported as a rejected change');
daemon.destroy();
print('daemon: ok');
