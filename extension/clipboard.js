import Clutter from 'gi://Clutter';
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import Meta from 'gi://Meta';
import Shell from 'gi://Shell';

import * as Main from 'resource:///org/gnome/shell/ui/main.js';

import {HTML, RTF, TEXT, htmlToText, makeItem} from './history.js';
import {REST_MS, isPaste} from './sequence.js';

Gio._promisify(Meta.Selection.prototype, 'transfer_async');
Gio._promisify(Gio.OutputStream.prototype, 'write_all_async');

const CLIPBOARD = Meta.SelectionType.SELECTION_CLIPBOARD;
const MAX_BYTES = 100 * 1024;  // per item, all formats together
const HINT = 'x-kde-passwordManagerHint';
// Chromium tells which page or extension a copy comes from.
const PAGE = 'chromium/x-source-url';
const EXTENSION = 'chrome-extension://';
const EXTENSION_ID = 32;
const MARKER = 'application/x-vstack';  // recognises our own helper
// Handled in milestone 4. Such copies often carry text too, which must not be saved as a text item.
const NOT_TEXT = /^(image\/|text\/uri-list$|x-special\/gnome-copied-files$)/;
// Names an app may offer for each format we store, best first.
const SOURCES = [
    [TEXT, [TEXT, 'UTF8_STRING', 'text/plain']],
    [HTML, [HTML]],
    [RTF, [RTF, 'application/rtf']],
];
const HELPER_TIMEOUT_MS = 500;
const ORDER_TIMEOUT_MS = 3000;  // nobody waits for this one with a key pressed
const RELEASE_TIMEOUT_MS = 1000;
const HIDING_US = 500 * 1000;
const HELD_MODIFIERS = Clutter.ModifierType.SHIFT_MASK | Clutter.ModifierType.CONTROL_MASK |
    Clutter.ModifierType.MOD1_MASK | Clutter.ModifierType.SUPER_MASK | Clutter.ModifierType.MOD4_MASK;
// Physical keys (evdev), so pasting works in every layout.
const [KEY_LEFTCTRL, KEY_LEFTSHIFT, KEY_V, KEY_INSERT] = [29, 42, 47, 110];
// These also paste with Ctrl+Shift+Insert. Ctrl+Shift+V sends Escape there with an Arabic layout.
const INSERT_TERMINALS = ['org.gnome.Ptyxis.desktop', 'org.gnome.Terminal.desktop'];

// GNOME turns extensions off while the screen is locked. Reading the clipboard again afterwards would
// bring back a copy that was deleted before.
let started = false;

/** What is known about the app that has the focus: the name of its window, and of its desktop file. */
const appIds = () => {
    const window = global.display.focus_window;
    const app = window && Shell.WindowTracker.get_default().get_window_app(window);
    return `${window?.wm_class ?? ''} ${app?.get_id() ?? ''}`.trim();
};

const decode = bytes => new TextDecoder().decode(bytes.toArray());

export class Clipboard {
    /**
     * @param {string} helperPath
     * @param {Function} onCopy called with each new item, and the ids of the app it most likely comes from
     * @param {Function} onPasted called with the number of an offer() once an app pasted it
     * @param {Function} onReplaced called with its number if something else is on the clipboard now
     */
    constructor(helperPath, onCopy, onPasted, onReplaced) {
        this._helperPath = helperPath;
        this._onCopy = onCopy;
        this._onPasted = onPasted;
        this._onReplaced = onReplaced;
        this._watched = null;  // the last offer(): its number, and since when it is on the clipboard
        this._timeouts = new Set();
        this._selection = global.display.get_selection();
        this._selection.connectObject('owner-changed', (_selection, type, source) => {
            if (type === CLIPBOARD)
                this._onOwnerChanged(source);
        }, this);
        this._left = null;  // the app that lost the focus last, and when
        this._focus = appIds();
        global.display.connectObject('notify::focus-window', () => {
            this._left = {ids: this._focus, time: GLib.get_monotonic_time()};
            this._focus = appIds();
        }, this);
        this._keyboard = global.stage.context.get_backend().get_default_seat()
            .create_virtual_device(Clutter.InputDeviceType.KEYBOARD_DEVICE);
        if (!started)
            this._capture();
        started = true;
    }

    destroy() {
        this._selection.disconnectObject(this);
        global.display.disconnectObject(this);
        this._cancelCapture();
        this._timeouts.forEach(id => GLib.source_remove(id));
        this._timeouts.clear();
        this._watched = null;
        this._helper?.force_exit();
        this._helper = null;
        this._keyboard = null;
    }

    _sleep(ms) {
        return new Promise(resolve => {
            const id = GLib.timeout_add(GLib.PRIORITY_DEFAULT, ms, () => {
                this._timeouts.delete(id);
                resolve();
                return GLib.SOURCE_REMOVE;
            });
            this._timeouts.add(id);
        });
    }

    // Capture

    _onOwnerChanged(source) {
        this._cancelCapture();
        if (!source) {
            this._ownerLostAt = GLib.get_monotonic_time();
            return;
        }
        if (source === this._ownSource)
            return;
        if (this._selection.get_mimetypes(CLIPBOARD).includes(MARKER)) {
            if (this._watched)
                this._watched.since = GLib.get_monotonic_time();
            this._helperReady?.();
            return;
        }
        this._stopWatching();
        // When an app quits, GNOME offers its last copy again as plain text. That is not a new copy.
        if (GLib.get_monotonic_time() - (this._ownerLostAt ?? 0) < 50000 && source instanceof Meta.SelectionSourceMemory)
            return;
        this._capture();
    }

    _cancelCapture() {
        this._cancellable?.cancel();
        this._cancellable = null;
    }

    async _capture() {
        const cancellable = this._cancellable = new Gio.Cancellable();
        // Some password managers hide first, and copy then.
        const left = GLib.get_monotonic_time() - (this._left?.time ?? 0) < HIDING_US ? this._left.ids : '';
        this._focus = appIds();  // its name may have come late
        const apps = `${left} ${this._focus}`.trim();
        try {
            const item = await this._read(cancellable);
            const source = `${apps} ${item ? await this._extension(cancellable) : ''}`.trim();
            if (item && !cancellable.is_cancelled())
                this._onCopy(item, source);
        } catch (error) {
            if (!cancellable.is_cancelled())
                console.warn(`Vstack: could not read a copy: ${error.message}`);
        }
    }

    /** The browser extension that this was copied from. Not the page: that is nobody's business. */
    async _extension(cancellable) {
        if (!this._selection.get_mimetypes(CLIPBOARD).includes(PAGE))
            return '';
        const address = decode(await this._transfer(PAGE, EXTENSION.length + EXTENSION_ID, cancellable));
        return address.startsWith(EXTENSION) ? address : '';
    }

    async _read(cancellable) {
        const offered = this._selection.get_mimetypes(CLIPBOARD);
        if (offered.includes(HINT) && decode(await this._transfer(HINT, 64, cancellable)).trim() === 'secret')
            return null;
        if (offered.some(mime => NOT_TEXT.test(mime)))
            return null;

        const formats = new Map();
        let room = MAX_BYTES;
        for (const [mime, names] of SOURCES) {
            const name = names.find(candidate => offered.includes(candidate));
            if (!name)
                continue;
            const bytes = await this._transfer(name, room + 1, cancellable);
            room -= bytes.get_size();
            if (room < 0) {
                Main.notify('Vstack', 'That copy is over 100 KB, so it was not saved.');
                return null;
            }
            if (bytes.get_size())
                formats.set(mime, bytes);
        }
        // shortcut: a copy with RTF only is skipped, convert it if a real app turns out to do that
        const text = formats.has(TEXT) ? decode(formats.get(TEXT))
            : formats.has(HTML) ? htmlToText(decode(formats.get(HTML))) : '';
        if (!text)
            return null;
        const item = makeItem(text, formats);
        if (item.rich)
            this._startHelper();  // now, so a later paste doesn't wait for it
        return item;
    }

    async _transfer(mime, size, cancellable) {
        const stream = Gio.MemoryOutputStream.new_resizable();
        await this._selection.transfer_async(CLIPBOARD, mime, size, stream, cancellable);
        stream.close(null);
        return stream.steal_as_bytes();
    }

    // Paste

    /** Put an item on the clipboard and press the paste keys in the focused window. */
    async paste(item, plain) {
        if (plain || !item.rich || !await this._offerAll(item))
            this._offerText(item);

        // Keys still held from the popup would turn Ctrl+V into something else.
        const deadline = GLib.get_monotonic_time() + RELEASE_TIMEOUT_MS * 1000;
        while (global.get_pointer()[2] & HELD_MODIFIERS) {
            if (GLib.get_monotonic_time() > deadline)
                return;
            await this._sleep(10);
        }

        const window = global.display.focus_window;
        if (!window || Main.modalCount > 0)
            return;
        const app = Shell.WindowTracker.get_default().get_window_app(window);
        const terminal = app?.get_app_info()?.get_categories()?.split(';').includes('TerminalEmulator');
        const keys = [KEY_LEFTCTRL, KEY_V];
        if (terminal)
            keys.splice(1, 1, KEY_LEFTSHIFT, INSERT_TERMINALS.includes(app.id) ? KEY_INSERT : KEY_V);
        const press = (key, state) => this._keyboard.notify_key(GLib.get_monotonic_time(), key, state);
        keys.forEach(key => press(key, Clutter.KeyState.PRESSED));
        keys.reverse().forEach(key => press(key, Clutter.KeyState.RELEASED));
    }

    /** Put an item on the clipboard for the user to paste. False if that didn't work. */
    offer(item, number) {
        this._watched = {number, since: Infinity};
        return this._offerAll(item, number);
    }

    /** Get ready for offer(), which is slower the first time. */
    prepare() {
        this._startHelper();
    }

    _onRead(number) {
        const watched = this._watched;
        if (watched?.number !== number || watched.read || !isPaste((GLib.get_monotonic_time() - watched.since) / 1000))
            return;
        watched.read = true;
        this._sleep(REST_MS).then(() => {
            if (this._watched !== watched)
                return;
            this._watched = null;
            this._onPasted(number);
        });
    }

    _stopWatching() {
        const watched = this._watched;
        this._watched = null;
        if (watched)
            this._onReplaced(watched.number);
    }

    _offerText(item) {
        const bytes = item.formats.get(TEXT) ?? new GLib.Bytes(new TextEncoder().encode(item.text));
        this._ownSource = Meta.SelectionSourceMemory.new(TEXT, bytes);
        this._selection.set_owner(CLIPBOARD, this._ownSource);
    }

    /**
     * Offer every saved format through the helper. False if it didn't take over in time.
     * With a number, the helper tells when it is read.
     */
    async _offerAll(item, number) {
        this._startHelper();
        if (!this._helper)
            return false;

        const formats = {[MARKER]: ''};
        for (const [mime, bytes] of item.formats)
            formats[mime] = GLib.base64_encode(bytes.toArray());
        formats[TEXT] ??= GLib.base64_encode(new TextEncoder().encode(item.text));

        let onReady;
        const ready = new Promise(resolve => (onReady = () => resolve(true)));
        this._helperReady = onReady;
        try {
            await this._helper.get_stdin_pipe().write_all_async(
                new TextEncoder().encode(`${JSON.stringify({number, formats})}\n`), GLib.PRIORITY_DEFAULT, null);
            return await Promise.race([ready, this._sleep(number ? ORDER_TIMEOUT_MS : HELPER_TIMEOUT_MS).then(() => false)]);
        } catch (error) {
            console.warn(`Vstack: clipboard helper failed: ${error.message}`);
            return false;
        } finally {
            if (this._helperReady === onReady)
                this._helperReady = null;
        }
    }

    _startHelper() {
        if (this._helper)
            return;
        try {
            const launcher = new Gio.SubprocessLauncher({
                flags: Gio.SubprocessFlags.STDIN_PIPE | Gio.SubprocessFlags.STDOUT_PIPE,
            });
            launcher.setenv('GDK_BACKEND', 'x11', true);
            const helper = launcher.spawnv(['gjs', '-m', this._helperPath]);
            helper.wait_async(null, () => {
                if (this._helper !== helper)
                    return;
                this._helper = null;
                this._stopWatching();
            });
            this._helper = helper;
            this._listen(new Gio.DataInputStream({base_stream: helper.get_stdout_pipe()}));
        } catch (error) {
            console.warn(`Vstack: clipboard helper did not start: ${error.message}`);
        }
    }

    /** The helper writes a line with the number of an offer each time it is read. */
    _listen(stream) {
        stream.read_line_async(GLib.PRIORITY_DEFAULT, null, (_stream, result) => {
            let line = null;
            try {
                [line] = stream.read_line_finish_utf8(result);
            } catch {}
            if (line === null)
                return;
            this._onRead(Number(line));
            this._listen(stream);
        });
    }
}
