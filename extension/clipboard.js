// Sees every copy, and presses the paste keys.
import Clutter from 'gi://Clutter';
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import Meta from 'gi://Meta';
import Shell from 'gi://Shell';

import * as Main from 'resource:///org/gnome/shell/ui/main.js';

import {appOf, sleep} from './windows.js';

Gio._promisify(Meta.Selection.prototype, 'transfer_async');

const CLIPBOARD = Meta.SelectionType.SELECTION_CLIPBOARD;
const MARKER = 'application/x-vstack';  // recognises our own copies
// Some password managers hide first, and copy then.
const HIDING_US = 500000;
const RELEASE_TIMEOUT_MS = 1000;
const ORDER_RELEASE_TIMEOUT_MS = 10000; // Ctrl may be held over from the paste itself
// Every way to paste with the keyboard moves an order on. The first one has to work.
const PASTE_KEYS = ['<Control>v', '<Control><Shift>v', '<Shift>Insert'];
const HELD_MODIFIERS = Clutter.ModifierType.SHIFT_MASK | Clutter.ModifierType.CONTROL_MASK |
    Clutter.ModifierType.MOD1_MASK | Clutter.ModifierType.MOD4_MASK;
// Physical keys (evdev), so pasting works in every layout.
const [KEY_LEFTCTRL, KEY_LEFTSHIFT, KEY_V, KEY_INSERT] = [29, 42, 47, 110];
// Their shortcuts depend on the layout, but not this one.
const INSERT_TERMINALS = ['org.gnome.Ptyxis.desktop', 'org.gnome.Terminal.desktop'];

export class Clipboard {
    /**
     * @param {Windows} windows
     * @param {Function} onCopy called with a number, the formats, and the name and the ids of the app for each new copy
     * @param {Function} onOffered called when the clipboard has what we offered
     */
    constructor(windows, onCopy, onOffered) {
        this._windows = windows;
        this._onCopy = onCopy;
        this._onOffered = onOffered;
        this._number = 0;
        this._selection = global.display.get_selection();
        this._selection.connectObject('owner-changed', (_selection, type, source) => {
            if (type === CLIPBOARD)
                this._onOwnerChanged(source);
        }, this);
        this._left = null;  // the app that lost the focus last, and when
        this._focus = global.display.focus_window;
        global.display.connectObject('notify::focus-window', () => {
            // Its name may have come late, so it is only asked for now. A closed window still knows it.
            this._left = {ids: appOf(this._focus).ids, time: GLib.get_monotonic_time()};
            this._focus = global.display.focus_window;
        }, this);
        this._keyboard = global.stage.context.get_backend().get_default_seat()
            .create_virtual_device(Clutter.InputDeviceType.KEYBOARD_DEVICE);
    }

    destroy() {
        this.watchPaste(0);
        this._selection.disconnectObject(this);
        global.display.disconnectObject(this);
        this._cancellable?.cancel();
        this._keyboard = this._focus = null;
    }

    _onOwnerChanged(source) {
        this.watchPaste(0);
        this._cancellable?.cancel();
        this._cancellable = null;
        this._number++;
        if (!source) {
            this._ownerLostAt = GLib.get_monotonic_time();
            return;
        }
        const mimes = this._selection.get_mimetypes(CLIPBOARD);
        if (source === this._ownSource || mimes.includes(MARKER)) {
            this._onOffered();
            return;
        }
        // When an app quits, GNOME offers its last copy again as plain text. That is not a new copy.
        if (GLib.get_monotonic_time() - (this._ownerLostAt ?? 0) < 50000 && source instanceof Meta.SelectionSourceMemory)
            return;
        this._cancellable = new Gio.Cancellable();
        const {name, ids} = appOf(this._windows.current);
        const left = GLib.get_monotonic_time() - (this._left?.time ?? 0) < HIDING_US ? this._left.ids : [];
        this._onCopy(this._number, mimes, name, [...new Set([...left, ...ids])]);
    }

    /** Write a format of this copy into a stream and close that. Nothing if there is another copy by now. */
    async read(number, mime, stream) {
        try {
            if (number === this._number && this._cancellable)
                await this._selection.transfer_async(CLIPBOARD, mime, -1, stream, this._cancellable);
        } catch {
            // The program has enough, or something else was copied.
        } finally {
            stream.close_async(GLib.PRIORITY_DEFAULT, null, null);
        }
    }

    offerText(text) {
        this._ownSource = Meta.SelectionSourceMemory.new('text/plain;charset=utf-8',
            new GLib.Bytes(new TextEncoder().encode(text)));
        this._selection.set_owner(CLIPBOARD, this._ownSource);
    }

    // Clipboard managers read every offer. Only a paste shortcut should advance the order.
    watchPaste(number, done) {
        if (this._pasteKeys) {
            global.display.disconnect(this._handler);
            for (const action of this._pasteKeys) {
                Main.wm.allowKeybinding(Meta.external_binding_name_for_action(action), Shell.ActionMode.NONE);
                global.display.ungrab_accelerator(action);
            }
            this._pasteKeys = null;
        }
        if (!number)
            return;
        const actions = PASTE_KEYS.map(keys =>
            global.display.grab_accelerator(keys, Meta.KeyBindingFlags.IGNORE_AUTOREPEAT));
        const grabbed = actions.filter(action => action !== Meta.KeyBindingAction.NONE);
        this._pasteKeys = grabbed;
        for (const action of grabbed)
            Main.wm.allowKeybinding(Meta.external_binding_name_for_action(action), Shell.ActionMode.NORMAL);
        let pasting = false;
        this._handler = global.display.connect('accelerator-activated', async (_display, id) => {
            // The keys stay ours until Ctrl is let go, or pressing V again would paste the same copy.
            if (pasting || !grabbed.includes(id))
                return;
            pasting = true;
            const window = global.display.focus_window;
            if (window) {
                await this.paste(window, () => {
                    if (this._pasteKeys === grabbed) {
                        this.watchPaste(0);
                        done(true);
                    }
                }, ORDER_RELEASE_TIMEOUT_MS);
            }
            pasting = false; // nothing was pressed: the order still waits for its paste
        });
        if (actions[0] === Meta.KeyBindingAction.NONE) {
            this.watchPaste(0);
            throw new Error('Ctrl+V is already in use');
        }
    }

    /** Press the paste keys in this window, which has the focus. False if it doesn't get them. */
    async paste(window, before = null, timeout = RELEASE_TIMEOUT_MS) {
        // Keys still held from the popup would turn Ctrl+V into something else.
        const deadline = GLib.get_monotonic_time() + timeout * 1000;
        while (global.get_pointer()[2] & HELD_MODIFIERS) {
            if (GLib.get_monotonic_time() > deadline)
                return false;
            await sleep(10);
        }
        if (!this._keyboard || global.display.focus_window !== window || Main.modalCount > 0)
            return false;
        const app = Shell.WindowTracker.get_default().get_window_app(window);
        const terminal = app?.get_app_info()?.get_categories()?.split(';').includes('TerminalEmulator');
        // In an order, V may still be down from the paste, and pressing it again does nothing. Insert isn't.
        const keys = before ? [KEY_LEFTSHIFT, KEY_INSERT] : [KEY_LEFTCTRL, KEY_V];
        // shortcut: other terminals only know Ctrl+Shift+V, which is lost while V is held; no way to tell so far
        if (terminal)
            keys.splice(0, 2, KEY_LEFTCTRL, KEY_LEFTSHIFT, INSERT_TERMINALS.includes(app.id) ? KEY_INSERT : KEY_V);
        const press = (key, state) => this._keyboard.notify_key(GLib.get_monotonic_time(), key, state);
        before?.();
        keys.forEach(key => press(key, Clutter.KeyState.PRESSED));
        keys.reverse().forEach(key => press(key, Clutter.KeyState.RELEASED));
        return true;
    }
}
