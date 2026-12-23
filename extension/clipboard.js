import Clutter from 'gi://Clutter';
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import Meta from 'gi://Meta';
import Shell from 'gi://Shell';

import * as Main from 'resource:///org/gnome/shell/ui/main.js';

import {HTML, RTF, TEXT, htmlToText, makeItem} from './history.js';

Gio._promisify(Meta.Selection.prototype, 'transfer_async');
Gio._promisify(Gio.OutputStream.prototype, 'write_all_async');

const CLIPBOARD = Meta.SelectionType.SELECTION_CLIPBOARD;
const MAX_BYTES = 100 * 1024;  // per item, all formats together
const HINT = 'x-kde-passwordManagerHint';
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
const RELEASE_TIMEOUT_MS = 1000;
const HELD_MODIFIERS = Clutter.ModifierType.SHIFT_MASK | Clutter.ModifierType.CONTROL_MASK |
    Clutter.ModifierType.MOD1_MASK | Clutter.ModifierType.SUPER_MASK | Clutter.ModifierType.MOD4_MASK;
// Physical keys (evdev), so pasting works in every layout.
const [KEY_LEFTCTRL, KEY_LEFTSHIFT, KEY_V, KEY_INSERT] = [29, 42, 47, 110];
// These also paste with Ctrl+Shift+Insert. Ctrl+Shift+V sends Escape there with an Arabic layout.
const INSERT_TERMINALS = ['org.gnome.Ptyxis.desktop', 'org.gnome.Terminal.desktop'];

// GNOME turns extensions off while the screen is locked. Reading the clipboard again afterwards would
// bring back a copy that was deleted before.
let started = false;

const decode = bytes => new TextDecoder().decode(bytes.toArray());

export class Clipboard {
    /**
     * @param {string} helperPath
     * @param {Function} onCopy called with each new item
     */
    constructor(helperPath, onCopy) {
        this._helperPath = helperPath;
        this._onCopy = onCopy;
        this._timeouts = new Set();
        this._selection = global.display.get_selection();
        this._selection.connectObject('owner-changed', (_selection, type, source) => {
            if (type === CLIPBOARD)
                this._onOwnerChanged(source);
        }, this);
        this._keyboard = global.stage.context.get_backend().get_default_seat()
            .create_virtual_device(Clutter.InputDeviceType.KEYBOARD_DEVICE);
        if (!started)
            this._capture();
        started = true;
    }

    destroy() {
        this._selection.disconnectObject(this);
        this._cancelCapture();
        this._timeouts.forEach(id => GLib.source_remove(id));
        this._timeouts.clear();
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
            this._helperReady?.();
            return;
        }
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
        try {
            const item = await this._read(cancellable);
            if (item && !cancellable.is_cancelled())
                this._onCopy(item);
        } catch (error) {
            if (!cancellable.is_cancelled())
                console.warn(`Vstack: could not read a copy: ${error.message}`);
        }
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

    _offerText(item) {
        const bytes = item.formats.get(TEXT) ?? new GLib.Bytes(new TextEncoder().encode(item.text));
        this._ownSource = Meta.SelectionSourceMemory.new(TEXT, bytes);
        this._selection.set_owner(CLIPBOARD, this._ownSource);
    }

    /** Offer every saved format through the helper. False if it didn't take over in time. */
    async _offerAll(item) {
        this._startHelper();
        if (!this._helper)
            return false;

        const data = {[MARKER]: ''};
        for (const [mime, bytes] of item.formats)
            data[mime] = GLib.base64_encode(bytes.toArray());
        data[TEXT] ??= GLib.base64_encode(new TextEncoder().encode(item.text));

        const ready = new Promise(resolve => (this._helperReady = () => resolve(true)));
        try {
            await this._helper.get_stdin_pipe().write_all_async(
                new TextEncoder().encode(`${JSON.stringify(data)}\n`), GLib.PRIORITY_DEFAULT, null);
            return await Promise.race([ready, this._sleep(HELPER_TIMEOUT_MS).then(() => false)]);
        } catch (error) {
            console.warn(`Vstack: clipboard helper failed: ${error.message}`);
            return false;
        } finally {
            this._helperReady = null;
        }
    }

    _startHelper() {
        if (this._helper)
            return;
        try {
            const launcher = new Gio.SubprocessLauncher({flags: Gio.SubprocessFlags.STDIN_PIPE});
            launcher.setenv('GDK_BACKEND', 'x11', true);
            const helper = launcher.spawnv(['gjs', '-m', this._helperPath]);
            helper.wait_async(null, () => {
                if (this._helper === helper)
                    this._helper = null;
            });
            this._helper = helper;
        } catch (error) {
            console.warn(`Vstack: clipboard helper did not start: ${error.message}`);
        }
    }
}
