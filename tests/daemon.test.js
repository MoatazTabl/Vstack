// Run: tests/daemon.sh (a real daemon in a throwaway session)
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
const start = () => new Daemon(items => (recent = items.map(({text}) => text).join()), () => {}, () => notices++);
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
daemon.destroy();
print('daemon: ok');
