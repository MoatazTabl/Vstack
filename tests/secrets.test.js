// Run: tests/daemon.sh. Takes a minute, because that is how long passwords and keys are kept.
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
const until = async (test, message, seconds = 5) => {
    for (let i = 0; !test(); i++) {
        check(i < seconds * 20, `timed out: ${message}`);
        await sleep(50);
    }
};
const copy = text => {
    const item = makeItem(text, new Map([[TEXT, new GLib.Bytes(new TextEncoder().encode(text))]]));
    daemon.push({type: 'add', id: item.id, item});
    return item.id;
};

let secrets = [];
let expired = [];
const daemon = new Daemon(() => {}, () => {}, () => {}, () => {}, ids => expired.push(...ids), ids => (secrets = ids));
const found = async query => (await daemon.search(query)).length;
const are = (...ids) => secrets.length === ids.length && ids.every(id => secrets.includes(id));
const hide = on => Gio.DBus.session.call_sync('io.github.MoatazTabl.Vstack', '/io/github/MoatazTabl/Vstack',
    'org.freedesktop.DBus.Properties', 'Set', new GLib.Variant('(ssv)',
        ['io.github.MoatazTabl.Vstack1', 'HideSecrets', GLib.Variant.new_boolean(on)]), null, Gio.DBusCallFlags.NONE, -1, null);

const off = copy('Winter2023!');
await until(() => are(off), 'a password is found');
hide(false);
await until(() => are(), 'nothing is hidden if that is turned off');
copy('Autumn2022!');
await sleep(300);
check(are(), 'new copies neither');
hide(true);
const pinned = copy('Spring2021!');
daemon.push({type: 'pin', id: pinned, pinned: true});
const start = GLib.get_monotonic_time();
const secret = copy('Summer2024!');
copy('just words');
await until(() => are(pinned, secret), `turned on again: ${secrets.length}`);

await sleep(55000);
check(expired.length === 0 && await found('summer') === 1, 'it is kept for almost a minute');
await until(() => expired.length > 0, 'it is deleted', 10);
const seconds = (GLib.get_monotonic_time() - start) / 1e6;
check(expired.join() === secret && seconds > 58, `only that one, after ${seconds.toFixed()} s`);
check(await found('summer') === 0 && await found('words') === 1, 'gone from the history');
check(await found('winter') === 1 && await found('autumn') === 1, 'not what was copied while it was turned off');
const [, contents] = Gio.File.new_for_path(`${GLib.getenv('XDG_DATA_HOME')}/vstack/history.db`).load_contents(null);
check(!/summer/i.test(new TextDecoder('latin1').decode(contents)), 'and from the file');
daemon.push({type: 'pin', id: pinned, pinned: false});
await sleep(500);
check(await found('spring') === 1, 'a pinned one is still there, also right after the pin was taken away');
daemon.destroy();
print('secrets: ok');
