import Gio from 'gi://Gio';
import GLib from 'gi://GLib';

import {MAX_ITEMS, isRich, makeItem} from './history.js';
import {Queue, Rejected, lasting} from './queue.js';

const APP_ID = 'io.github.MoatazTabl.Vstack';
const OBJECT_PATH = '/io/github/MoatazTabl/Vstack';
const INTERFACE = 'io.github.MoatazTabl.Vstack1';
const PROPERTIES = 'org.freedesktop.DBus.Properties';
const TIMEOUT_MS = 5000;
const CLEAR_TIMEOUT_MS = 60000;  // takes seconds with many large pinned copies
const SEARCH_LIMIT = 50;
// What the daemon itself answers. Other errors mean that it isn't there or didn't answer in time.
const REJECTIONS = ['org.freedesktop.DBus.Error.Failed', 'org.freedesktop.DBus.Error.InvalidArgs'];
const NEWER = 'org.freedesktop.DBus.Error.NotSupported';

Gio._promisify(Gio.DBusConnection.prototype, 'call');
Gio._promisify(Gio.File.prototype, 'load_contents_async');
Gio._promisify(Gio.File.prototype, 'make_directory_async');
Gio._promisify(Gio.File.prototype, 'replace_contents_bytes_async', 'replace_contents_finish');
Gio._promisify(Gio.File.prototype, 'delete_async');

// Outside the class on purpose: GNOME disables extensions while the screen is locked, and changes
// the daemon hasn't seen yet must not get lost then.
const waiting = [];
let restored = null;
let saved = false;
// These two outlive the screen lock as well, so nobody is told twice.
let damagedFile = '';
let rejected = false;
let toldNewer = false;

const string = value => GLib.Variant.new_string(value.toWellFormed().replaceAll('\0', ''));
const children = variant => Array.from({length: variant.n_children()}, (_, i) => variant.get_child_value(i));

function packItem({id, text, pinned, formats}) {
    const pairs = [...formats].map(([mime, bytes]) => GLib.Variant.new_tuple([
        string(mime), GLib.Variant.new_from_bytes(new GLib.VariantType('ay'), bytes, true)]));
    return GLib.Variant.new_tuple([string(id), string(text), GLib.Variant.new_boolean(pinned),
        GLib.Variant.new_array(new GLib.VariantType('(say)'), pairs)]);
}

function unpackItem(variant) {
    const [id, text, pinned, formats] = children(variant);  // the fifth is what `isLarge` looks at
    const item = makeItem(text.unpack(), new Map(children(formats).map(pair => {
        const [mime, bytes] = children(pair);
        return [mime.unpack(), bytes.get_data_as_bytes()];
    })));
    return Object.assign(item, {id: id.unpack(), pinned: pinned.unpack()});
}

// Images, and text over 64 KB. Only the KDE version can show and paste those so far.
const isLarge = variant => variant.get_child_value(4).n_children() > 0;
const isImage = mimes => mimes.some(mime => mime.startsWith('image/'));

/** The full history, in another process. Nothing here blocks, and everything may fail. */
export class Daemon {
    /**
     * @param {Function} onRecent called with the latest items when they were (re)loaded
     * @param {Function} onPinned called with an item that turned out to be pinned already
     * @param {Function} onRejected called when the daemon can't save changes, once until all are saved
     * @param {Function} onDamaged called when the history starts empty because its file was damaged,
     *     with the path where that file is kept
     * @param {Function} onExpired called with the ids of copies that were removed: they were over a limit,
     *     or passwords and keys
     * @param {Function} onSecrets called with the ids of all passwords and keys, and of what only looks like one
     * @param {Function} onNewer called once if a later version made the history, so this one can't open it
     */
    constructor(onRecent, onPinned, onRejected, onDamaged, onExpired, onSecrets, onNewer) {
        this._onNewer = onNewer;
        this._onRecent = onRecent;
        this._onPinned = onPinned;
        this._onRejected = onRejected;
        this._onDamaged = onDamaged;
        this._onSecrets = onSecrets;
        this._queue = new Queue(waiting);
        this._changes = 0;
        this._cancellable = new Gio.Cancellable();
        this._file = Gio.File.new_build_filenamev([GLib.get_user_state_dir(), 'vstack', 'pending.json']);
        restored ??= this._restore();
        this._expiredId = Gio.DBus.session.signal_subscribe(APP_ID, INTERFACE, 'Expired', OBJECT_PATH, null,
            Gio.DBusSignalFlags.NONE, (_bus, _sender, _path, _interface, _signal, reply) => onExpired(reply.deepUnpack()[0]));
        this._watchId = Gio.bus_watch_name(Gio.BusType.SESSION, APP_ID, Gio.BusNameWatcherFlags.AUTO_START,
            () => {
                this._queue.retry();
                this._load();
            }, null);
        this._signalId = Gio.DBus.session.signal_subscribe(APP_ID, PROPERTIES, 'PropertiesChanged', OBJECT_PATH,
            INTERFACE, Gio.DBusSignalFlags.NONE,
            () => Promise.all([this._checkDamage(), this._findSecrets()]).catch(error => this._warn(error)));
    }

    destroy() {
        Gio.DBus.session.signal_unsubscribe(this._signalId);
        Gio.DBus.session.signal_unsubscribe(this._expiredId);
        Gio.bus_unwatch_name(this._watchId);
        this._cancellable.cancel();
    }

    /** Pass on a change. It waits if the daemon is down. */
    push(op) {
        this._changes++;
        this._queue.push(op);
        if (['clear', 'restore', 'unclear'].includes(op.type))
            this._load();  // older pinned items move up, or items come back
        else
            this._flush().then(() => this._findSecrets()).catch(() => {});
    }

    async get(id) {
        const [item] = children((await this._call('Get', [string(id)])).get_child_value(0)).filter(item => !isLarge(item));
        return item ? unpackItem(item) : null;
    }

    /**
     * Matches from the full history, without their contents. Their text is only the part to show, and
     * `marks` is what matched in it: the first character and the one after the last.
     */
    async search(query) {
        await this._flush();
        const reply = await this._call('Search', [string(query), GLib.Variant.new_uint32(SEARCH_LIMIT)]);
        const found = reply.recursiveUnpack()[0].filter(([, , , , mimes]) => !isImage(mimes)).map(([id, text, marks, pinned, mimes]) =>
            ({id, kind: 'text', text, marks, pinned, rich: isRich(mimes)}));
        const ids = new Set(found.map(({id}) => id));
        return this._queue.apply(found).filter(({id}) => ids.has(id));
    }

    async _load() {
        try {
            let items, changes;
            do {
                changes = this._changes;
                await this._flush();
                items = await this._list('Recent', MAX_ITEMS);
                // Pinned items are always listed. The ones that are missing are older than the rest.
                const ids = new Set(items.map(({id}) => id));
                items.push(...(await this._list('Pinned', Infinity)).filter(({id}) => !ids.has(id)));
                await this._checkDamage();  // it may add changes, to fill the new file
            } while (changes !== this._changes);
            await this._findSecrets();
            this._onRecent(this._queue.apply(items));
        } catch (error) {
            this._warn(error);
        }
    }

    /** Everything that a method returns page by page, up to a limit. */
    async _list(method, limit) {
        const items = [];
        let offset = 0;
        for (let page = null; page?.length !== 0 && items.length < limit;) {
            const reply = await this._call(method, [GLib.Variant.new_uint32(offset),
                GLib.Variant.new_uint32(Math.min(limit - items.length, MAX_ITEMS))]);
            page = children(reply.get_child_value(0));
            offset += page.length;
            items.push(...page.filter(item => !isLarge(item)).map(unpackItem)
                .filter(({formats}) => !isImage([...formats.keys()])));
        }
        return items;
    }

    async _findSecrets() {
        this._onSecrets(...(await this._call('Secrets', [])).deepUnpack());
    }

    async _checkDamage() {
        const [path] = (await this._call('Get', [string(INTERFACE), string('DamagedFile')], PROPERTIES)).recursiveUnpack();
        if (path === damagedFile)
            return;
        damagedFile = path;
        if (path)
            this._onDamaged(path);
    }

    async _flush() {
        await restored;
        try {
            await this._queue.flush(op => this._send(op));
        } catch (error) {
            this._warn(error);
            if (!this._cancellable.is_cancelled())
                await this._save();
            throw error;
        }
        if (!waiting.length)
            rejected = false;
        if (saved || waiting.some(lasting))
            await this._save();
    }

    async _send(op) {
        try {
            await this._apply(op);
        } catch (error) {
            if (!(error instanceof GLib.Error) || !REJECTIONS.includes(Gio.DBusError.get_remote_error(error)))
                throw error;
            if (!rejected && !this._cancellable.is_cancelled()) {
                rejected = true;
                console.warn(`Vstack: the history service rejected a change: ${error.message}`);
                this._onRejected();
            }
            throw new Rejected(error.message);
        }
    }

    async _apply(op) {
        const id = string(op.id ?? '');
        switch (op.type) {
        case 'add': {
            const [pinned] = (await this._call('Add', children(packItem(op.item)))).deepUnpack();
            if (pinned && !op.item.pinned && !waiting.some(other => other.type === 'pin' && other.id === op.id))
                this._onPinned(op.item);
            break;
        }
        case 'touch':
            try {
                await this._call('Pasted', [id, GLib.Variant.new_int64(op.at)]);
            } catch (error) {
                if (Gio.DBusError.get_remote_error(error) !== 'org.freedesktop.DBus.Error.UnknownMethod')
                    throw error;
                await this._call('Touch', [id]);  // a daemon from before that is still running
            }
            break;
        case 'source':
            await this._call('SetApp', [id, string(''), string(op.source)]);
            break;
        case 'secret':
            await this._call('SetSecret', [id, GLib.Variant.new_boolean(op.secret)]);
            break;
        case 'remove':
            await this._call('Remove', [id]);
            break;
        case 'restore':
            await this._call('Restore', [id]);
            break;
        case 'unclear':
            await this._call('RestoreCleared', []);
            break;
        case 'pin':
            await this._call('SetPinned', [id, GLib.Variant.new_boolean(op.pinned)]);
            break;
        case 'clear':
            await this._call('Clear', [], INTERFACE, CLEAR_TIMEOUT_MS);
            break;
        }
    }

    _call(method, args, iface = INTERFACE, timeout = TIMEOUT_MS) {
        return Gio.DBus.session.call(APP_ID, OBJECT_PATH, iface, method, GLib.Variant.new_tuple(args),
            null, Gio.DBusCallFlags.NONE, timeout, this._cancellable);
    }

    /** Once per state, not per copy. */
    _warn(error) {
        if (this._cancellable.is_cancelled() || this._warned === error.message)
            return;
        this._warned = error.message;
        if (!toldNewer && error instanceof GLib.Error && Gio.DBusError.get_remote_error(error) === NEWER) {
            toldNewer = true;
            this._onNewer();
        }
        console.warn(`Vstack: the history service can't be reached: ${error.message}`);
    }

    // Waiting removals, on disk

    async _restore() {
        try {
            const [contents] = await this._file.load_contents_async(null);
            waiting.unshift(...JSON.parse(new TextDecoder().decode(contents)).filter(lasting));
            saved = true;
        } catch (error) {
            if (!error.matches?.(Gio.IOErrorEnum, Gio.IOErrorEnum.NOT_FOUND))
                console.warn(`Vstack: could not read ${this._file.get_path()}: ${error.message}`);
        }
    }

    _save() {
        this._saving = (this._saving ?? Promise.resolve()).then(() => this._write()).catch(error =>
            console.warn(`Vstack: could not save waiting changes: ${error.message}`));
        return this._saving;
    }

    async _write() {
        const ops = waiting.filter(lasting);
        if (!ops.length) {
            if (saved)
                await this._file.delete_async(GLib.PRIORITY_DEFAULT, null);
            saved = false;
            return;
        }
        const folder = this._file.get_parent();
        await folder.make_directory_async(GLib.PRIORITY_DEFAULT, null).catch(() => {});  // usually exists
        await this._file.replace_contents_bytes_async(new GLib.Bytes(new TextEncoder().encode(JSON.stringify(ops))),
            null, false, Gio.FileCreateFlags.PRIVATE, null);
        saved = true;
    }
}
