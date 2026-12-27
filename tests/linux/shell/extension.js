// What gnome.sh needs from inside a throwaway GNOME Shell. Nobody else may ever have this: it presses any key.
import Clutter from 'gi://Clutter';
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import Meta from 'gi://Meta';
import Shell from 'gi://Shell';

import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import {getInputSourceManager} from 'resource:///org/gnome/shell/ui/status/keyboard.js';

Gio._promisify(Meta.Selection.prototype, 'transfer_async');
Gio._promisify(Gio.Subprocess.prototype, 'wait_async');
Gio._promisify(Shell.Screenshot.prototype, 'screenshot_area');

const CLIPBOARD = Meta.SelectionType.SELECTION_CLIPBOARD;
const ICON = 'io.github.MoatazTabl.Vstack';
const NAME = 'io.github.MoatazTabl.Vstack.Test';
const INTERFACE = `
<node>
  <interface name="${NAME}">
    <method name="Press"><arg type="as" direction="in"/></method>
    <method name="Copy"><arg type="s" direction="in"/><arg type="s" direction="in"/></method>
    <method name="Paste"><arg type="s" direction="in"/><arg type="s" direction="in"/></method>
    <method name="Mimes"><arg type="as" direction="out"/></method>
    <method name="Photo"><arg type="s" direction="in"/></method>
    <method name="Pick"><arg type="s" direction="in"/></method>
    <method name="Menu"><arg type="as" direction="out"/></method>
    <method name="Layout"><arg type="u" direction="in"/></method>
    <method name="Focus"><arg type="s" direction="out"/></method>
    <method name="Drop"><arg type="s" direction="out"/></method>
    <method name="Blurred"><arg type="u" direction="out"/></method>
  </interface>
</node>`;

const sleep = ms => new Promise(resolve => GLib.timeout_add_once(GLib.PRIORITY_DEFAULT, ms, resolve));

export default class Test extends Extension {
    enable() {
        if (this._object)
            return;
        const seat = global.stage.context.get_backend().get_default_seat();
        this._keyboard = seat.create_virtual_device(Clutter.InputDeviceType.KEYBOARD_DEVICE);
        this._mouse = seat.create_virtual_device(Clutter.InputDeviceType.POINTER_DEVICE);
        this._object = Gio.DBusExportedObject.wrapJSObject(INTERFACE, this);
        this._object.export(Gio.DBus.session, '/');
        this._start();
    }

    disable() {}

    async _start() {
        while (Main.layoutManager._startingUp)
            await sleep(50);
        await sleep(500);
        // The mouse starts in the corner that opens the overview.
        this._mouse.notify_absolute_motion(GLib.get_monotonic_time(), 640, 360);
        await sleep(200);
        Main.overview.hide();
        await sleep(1000);
        Gio.bus_own_name_on_connection(Gio.DBus.session, NAME, Gio.BusNameOwnerFlags.NONE, null, null);
    }

    async _answer(invocation, type, act) {
        try {
            const value = await act();
            invocation.return_value(type ? new GLib.Variant(type, [value]) : null);
        } catch (error) {
            invocation.return_dbus_error(`${NAME}.Error`, `${error}`);
        }
    }

    PressAsync([words], invocation) {
        this._answer(invocation, null, () => this._press(words));
    }

    async _press(words) {
        const key = (code, state) => this._keyboard.notify_key(GLib.get_monotonic_time(), code, state);
        const button = (number, state) => this._mouse.notify_button(GLib.get_monotonic_time(), number, state);
        const {PRESSED: down, RELEASED: up} = Clutter.KeyState;
        for (let i = 0; i < words.length; i++) {
            const word = words[i];
            if (word === 'wait') {
                await sleep(Number(words[++i]));
            } else if (word === 'move') {
                this._mouse.notify_absolute_motion(GLib.get_monotonic_time(), ...words[++i].split(',').map(Number));
            } else if (word === 'click' || word === 'menu') {
                const number = word === 'click' ? Clutter.BUTTON_PRIMARY : Clutter.BUTTON_SECONDARY;
                button(number, Clutter.ButtonState.PRESSED);
                button(number, Clutter.ButtonState.RELEASED);
            } else if (word === 'hold' || word === 'release') {
                button(Clutter.BUTTON_PRIMARY, word === 'hold' ? Clutter.ButtonState.PRESSED : Clutter.ButtonState.RELEASED);
            } else if (word === 'scroll') {
                this._mouse.notify_scroll_continuous(GLib.get_monotonic_time(), 0, Number(words[++i]),
                    Clutter.ScrollSource.WHEEL, Clutter.ScrollFinishFlags.NONE);
            } else if (word === 'key') {
                const codes = words[++i].split('+').map(Number);
                codes.forEach(code => key(code, down));
                codes.reverse().forEach(code => key(code, up));
                await sleep(15);
            } else if (word === 'down' || word === 'up') {
                key(Number(words[++i]), word === 'down' ? down : up);
            } else {
                throw new Error(`unknown: ${word}`);
            }
        }
    }

    CopyAsync([mime, file], invocation) {
        this._answer(invocation, null, () => {
            const [, bytes] = GLib.file_get_contents(file);
            global.display.get_selection().set_owner(CLIPBOARD, Meta.SelectionSourceMemory.new(mime, new GLib.Bytes(bytes)));
        });
    }

    PasteAsync([mime, file], invocation) {
        this._answer(invocation, null, async () => {
            // A pipe, because GNOME would write to a file in a thread, which waits for itself.
            const dd = Gio.Subprocess.new(['dd', `of=${file}`, 'status=none'], Gio.SubprocessFlags.STDIN_PIPE);
            const stream = dd.get_stdin_pipe();
            await global.display.get_selection().transfer_async(CLIPBOARD, mime, -1, stream, null);
            stream.close(null);
            await dd.wait_async(null);
        });
    }

    MimesAsync(_values, invocation) {
        this._answer(invocation, '(as)', () => global.display.get_selection().get_mimetypes(CLIPBOARD));
    }

    PhotoAsync([file], invocation) {
        this._answer(invocation, null, async () => {
            const stream = Gio.File.new_for_path(file).replace(null, false, Gio.FileCreateFlags.NONE, null);
            await new Shell.Screenshot().screenshot_area(0, 0, global.stage.width, global.stage.height, stream);
            stream.close(null);
        });
    }

    get _items() {
        const items = menu => menu._getMenuItems().flatMap(item => item.menu ? [item, ...items(item.menu)] : [item]);
        return items(Main.panel.statusArea[ICON].menu).filter(item => item.visible && item.label);
    }

    PickAsync([what], invocation) {
        this._answer(invocation, null, () => {
            const item = this._items.find(one => one.what === what);
            if (!item)
                throw new Error(`not in the menu: ${what}`);
            item.activate(Clutter.get_current_event());
        });
    }

    MenuAsync(_values, invocation) {
        this._answer(invocation, '(as)', () => Main.panel.statusArea[ICON]
            ? [Main.panel.statusArea[ICON].get_first_child().icon_name, ...this._items.map(item => item.label.text)] : []);
    }

    LayoutAsync([index], invocation) {
        this._answer(invocation, null, () => getInputSourceManager().inputSources[index].activate(false));
    }

    FocusAsync(_values, invocation) {
        this._answer(invocation, '(s)', () => global.display.focus_window?.title ?? '');
    }

    DropAsync(_values, invocation) {
        this._answer(invocation, '(s)', () => {
            const drop = global.display.list_all_windows().find(window => /^Vstack:.*,40,48:$/.test(window.title));
            if (!drop)
                return '';
            const {x, y} = drop.get_frame_rect();
            return `${x},${y}`;
        });
    }

    // How many panels of windows have a blur behind them.
    BlurredAsync(_values, invocation) {
        const blurs = actor => actor.get_effects().some(effect => effect instanceof Shell.BlurEffect) || actor.get_children().some(blurs);
        this._answer(invocation, '(u)', () => global.get_window_actors().filter(actor => actor.visible)
            .flatMap(actor => actor.get_children()).filter(blurs).length);
    }
}
