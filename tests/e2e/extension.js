// Runs only inside the throwaway headless shell started by run.sh.
import Clutter from 'gi://Clutter';
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import Shell from 'gi://Shell';
import System from 'system';

import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';

Gio._promisify(Shell.Screenshot.prototype, 'screenshot_area');
const sleep = ms => new Promise(resolve => GLib.timeout_add_once(GLib.PRIORITY_DEFAULT, ms, resolve));
const [LEFTCTRL, P, LEFTSHIFT, V, LEFTMETA, ESC, ENTER, UP, DOWN, DEL] = [29, 25, 42, 47, 125, 1, 28, 103, 108, 111];

export default class E2E extends Extension {
    enable() {
        this._run().then(() => this._finish('PASS'), e => this._finish(`FAIL ${e.message}\n${e.stack}`));
    }

    disable() {}

    _finish(result) {
        this._log(result);
        GLib.file_set_contents(`${GLib.getenv('E2E_OUT')}/done`, result);
    }

    _log(text) {
        print(`E2E ${text}`);
    }

    async _press(...keys) {
        for (const key of keys)
            this._keyboard.notify_key(GLib.get_monotonic_time(), key, Clutter.KeyState.PRESSED);
        for (const key of keys.reverse())
            this._keyboard.notify_key(GLib.get_monotonic_time(), key, Clutter.KeyState.RELEASED);
        await sleep(60);
    }

    async _move(x, y) {
        this._pointer.notify_absolute_motion(GLib.get_monotonic_time(), x, y);
        await sleep(60);
    }

    async _click() {
        for (const state of [Clutter.ButtonState.PRESSED, Clutter.ButtonState.RELEASED])
            this._pointer.notify_button(GLib.get_monotonic_time(), Clutter.BUTTON_PRIMARY, state);
        await sleep(60);
    }

    async _shot(name, monitor) {
        const stream = Gio.File.new_for_path(`${GLib.getenv('E2E_OUT')}/${name}.png`)
            .replace(null, false, Gio.FileCreateFlags.NONE, null);
        await new Shell.Screenshot().screenshot_area(
            monitor.x, monitor.y, monitor.width, monitor.height, stream);
        stream.close(null);
    }

    async _run() {
        const check = (ok, message) => {
            if (!ok)
                throw new Error(message);
        };
        const seat = Clutter.get_default_backend().get_default_seat();
        this._keyboard = seat.create_virtual_device(Clutter.InputDeviceType.KEYBOARD_DEVICE);
        this._pointer = seat.create_virtual_device(Clutter.InputDeviceType.POINTER_DEVICE);
        await sleep(2500);
        Main.overview.hide();
        await sleep(1000);

        const popup = Main.extensionManager.lookup('vstack@local').stateObj._popup;
        const {panel} = popup;
        const hotkey = () => this._press(LEFTMETA, LEFTSHIFT, V);
        const open = async () => {
            await hotkey();
            check(popup.isOpen, 'hotkey opens');
        };

        const part = GLib.getenv('E2E_PART');
        const primary = Main.layoutManager.primaryMonitor;
        if (part === 'corners' || part === 'scaled') {
            if (part === 'scaled')
                check(global.display.get_monitor_scale(0) === 1.5, 'monitor 0 is at 150%');
            for (const monitor of Main.layoutManager.monitors) {
                const area = Main.layoutManager.getWorkAreaForMonitor(monitor.index);
                const [r, b] = [monitor.x + monitor.width - 1, monitor.y + monitor.height - 1];
                const points = {
                    topleft: [monitor.x, monitor.y], topright: [r, monitor.y],
                    bottomleft: [monitor.x, b], bottomright: [r, b],
                    middle: [monitor.x + 700, monitor.y + 300],
                };
                for (const [name, [px, py]] of Object.entries(points)) {
                    // Leave via the middle: GNOME's top bar barrier can hold the pointer.
                    await this._move(monitor.x + 960, monitor.y + 540);
                    await this._move(px, py);
                    await open();
                    const [x, y, w, h] = [panel.x, panel.y, panel.width, panel.height];
                    const where = `monitor ${monitor.index} ${name}: ${x},${y} ${w}x${h}`;
                    this._log(`${where}, ${popup.lastPaintMs.toFixed(2)} ms`);
                    check(x >= area.x && y >= area.y && x + w <= area.x + area.width &&
                        y + h <= area.y + area.height, `outside work area: ${where}`);
                    const [cx, cy] = global.get_pointer();
                    check(Math.abs(cx - px) < 2 && Math.abs(cy - py) < 2, `pointer reached ${name}`);
                    check(h > 300 && h <= 420, `panel height: ${where}`);
                    check(cx < x || cx >= x + w || cy < y || cy >= y + h, `under pointer: ${where}`);
                    const lines = popup._cards.slice(0, 3).map(card =>
                    card._label.clutter_text.get_layout().get_line_count()).join();
                for (const card of popup._cards.filter(c => c.visible)) {
                    for (const part of [card._actions, card._label, card._icon].filter(a => a.visible)) {
                        const [top, bottom] = [card, part].map(a => a.get_transformed_position()[1]);
                        check(bottom >= top && bottom + part.height <= top + card.height,
                            `card ${card.index} holds its content (${part}): ${where}`);
                    }
                }
                check(lines === '1,3,3', `cards show 1, 3 and 3 lines, got ${lines}: ${where}`);
                check(popup._cards[0].height <= 90, `one-line card is compact, got ${popup._cards[0].height}: ${where}`);
                await this._shot(`m${monitor.index}-${name}`, monitor);
                    await hotkey();
                    check(!popup.isOpen, 'hotkey closes');
                }
        }

        return;
        }

        const monitor = primary;
        await this._move(monitor.x + 700, monitor.y + 300);
        if (part === 'latency') {
            const times = [];
            for (let i = 0; i < 100; i++) {
                await open();
                times.push(popup.lastPaintMs);
                await this._press(ESC);
                check(!popup.isOpen, 'Esc closes');
        }
        const [first, ...rest] = times;
        rest.sort((a, b) => a - b);
        const at = q => rest[Math.floor((rest.length - 1) * q)].toFixed(2);
        this._log(`latency ms: first ${first.toFixed(2)}, median ${at(0.5)}, p95 ${at(0.95)}, max ${at(1)}, n ${rest.length}`);
        return;
        }

        // Icons load in the background; cards measured before that must not come out too short.
        const pin = popup._cards[0]._pin;
        pin.get_child().gicon = null;
        const [, unloaded] = pin.get_preferred_height(-1);
        check(unloaded === 24, `button keeps its size without its icon, got ${unloaded}`);
        pin.get_child().icon_name = 'view-pin-symbolic';

        // Memory mistakes in native calls only abort the shell once garbage is collected.
        for (let i = 0; i < 20; i++) {
            for (let j = 0; j < 20; j++)
                popup._layout();
            System.gc();
            await sleep(10);
        }
        this._log('survived 400 redraws with garbage collection');

        await open();
        await this._press(ENTER);
        check(!popup.isOpen, 'Enter closes');

        await open();
        await this._click();
        check(!popup.isOpen, 'click outside closes');

        await open();
        await this._press(UP);
        check(popup._selected === 0, 'Up stays on the first item');
        for (let i = 0; i < 12; i++)
            await this._press(DOWN);
        check(popup._selected === 9 && popup._lastFull === 9, 'Down reaches the last item, fully visible');
        await this._shot('end-of-list', monitor);
        const bottom = actor => actor.get_transformed_position()[1] + actor.height;
        const last = popup._cards.find(card => card.visible && card.index === 9);
        check(Math.abs(bottom(last) - bottom(popup._list)) < 1, 'last card sits at the bottom');
        await this._press(LEFTCTRL, P);
        check(popup._items[9].pinned, 'Ctrl+P pins');
        check(popup._cards.some(c => c.index === 9 && c._pin.accessible_name === 'Unpin'), 'pinned card offers Unpin');
        await this._press(DEL);
        check(popup._items.length === 9 && popup._selected === 8, 'Delete removes');
        await this._press(ESC);

        await open();
        await this._move(panel.x + 100, panel.y + 150);
        for (const step of [1, 1, -1])
            this._pointer.notify_discrete_scroll(GLib.get_monotonic_time(),
                step > 0 ? Clutter.ScrollDirection.DOWN : Clutter.ScrollDirection.UP, Clutter.ScrollSource.WHEEL);
        await sleep(150);
        check(popup._top === 1, `wheel moves one card at a time (top ${popup._top})`);
        await this._shot('hover', monitor);
        await this._click();
        check(!popup.isOpen, 'clicking a card closes');

        const settings = new Gio.Settings({schema_id: 'org.gnome.desktop.interface'});
        settings.set_string('color-scheme', 'prefer-light');
        await sleep(1200);
        await this._move(monitor.x + 700, monitor.y + 300);
        await open();
        await this._shot('light', monitor);
        await this._move(panel.x + 100, panel.y + 350);
        await this._shot('light-hover', monitor);

        const clear = popup._header.get_last_child();
        const [bx, by] = clear.get_transformed_position();
        await this._move(bx + clear.width / 2, by + clear.height / 2);
        await this._click();
        check(popup._items.length === 1 && popup._items[0].pinned, 'Clear all keeps pinned');
        check(!clear.reactive && clear.opacity === 0, 'nothing left to clear: button is gone');
        await this._shot('light-pinned', monitor);
        await this._press(DEL);
        check(popup._items.length === 0, 'last item deleted');
        await this._press(ENTER);
        await this._shot('empty', monitor);
        await this._press(ESC);

        Main.extensionManager.disableExtension('vstack@local');
        await sleep(300);
        check(!Main.uiGroup.get_children().some(c => c.style_class?.includes('vstack')), 'disable cleans up');
    }
}
