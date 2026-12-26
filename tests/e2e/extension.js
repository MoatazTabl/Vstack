// Runs only inside the throwaway headless shell started by run.sh.
import Clutter from 'gi://Clutter';
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import Shell from 'gi://Shell';
import System from 'system';

import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import {getInputSourceManager} from 'resource:///org/gnome/shell/ui/status/keyboard.js';

import {fakeItems} from './fakeItems.js';

const UUID = 'vstack@moataztabl.github.io';
const APP_ID = 'io.github.MoatazTabl.Vstack';
const TEXT = 'text/plain;charset=utf-8';

Gio._promisify(Shell.Screenshot.prototype, 'screenshot_area');
const sleep = ms => new Promise(resolve => GLib.timeout_add_once(GLib.PRIORITY_DEFAULT, ms, resolve));
const [LEFTCTRL, P, Z, LEFTSHIFT, V, LEFTMETA, ESC, ENTER, UP, DOWN, DEL] = [29, 25, 44, 42, 47, 125, 1, 28, 103, 108, 111];

export default class E2E extends Extension {
    enable() {
        // GNOME restarts later extensions too when it turns Vstack off and on.
        if (this._running)
            return;
        this._running = true;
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

    /** Light, dark and the packs of colours, also while the popup is open. */
    async _testLook(vstack, open, check, monitor) {
        const settings = vstack._settings;
        const frame = vstack._popup._frame;
        const back = () => {
            const {red, green, blue} = frame.get_theme_node().get_background_color();
            return `#${[red, green, blue].map(part => part.toString(16).padStart(2, '0')).join('')}`;
        };
        const expect = async (color, message) => {
            for (let i = 0; i < 40 && back() !== color; i++)
                await sleep(50);
            check(back() === color, `${message}: ${back()} is ${color}`);
        };
        await this._move(monitor.x + 700, monitor.y + 300);
        await open();
        await expect('#202020', 'dark like the system');
        settings.set_string('theme', 'light');
        await expect('#f3f3f3', 'light if the user wants that');
        settings.set_string('pack', 'nord');
        await expect('#eceff4', 'the light one of a pack');
        await sleep(300);
        await this._shot('nord-light', monitor);
        settings.set_string('theme', 'system');
        await expect('#2e3440', 'and its dark one');
        settings.set_string('pack', 'gruvbox');
        await expect('#282828', 'another pack');
        await sleep(300);
        await this._shot('gruvbox-dark', monitor);

        const folder = `${GLib.get_user_config_dir()}/vstack/themes`;
        GLib.mkdir_with_parents(folder, 0o700);
        const own = {name: 'Mine', dark: {glass: '#102030', main: '#ffffff', code: '#ffee00', link: '#00eeff', image: '#00ff88', file: '#ff66aa'}};
        GLib.file_set_contents(`${folder}/mine.json`, JSON.stringify(own));
        GLib.file_set_contents(`${folder}/broken.json`, '{');
        settings.set_string('pack', 'own:mine');
        await expect('#102030', 'a pack of the user');
        settings.set_string('pack', 'own:gone');
        await expect('#202020', 'the design itself if that is gone');
        // Quickly, one after the other: the last one counts.
        for (const pack of ['nord', 'dracula', 'gruvbox', 'solarized'])
            settings.set_string('pack', pack);
        await expect('#002b36', 'the last one that was picked');
        Main.loadTheme();
        await sleep(300);
        await expect('#002b36', 'it stays when GNOME loads its theme again');
        settings.set_string('pack', 'vstack');
        await expect('#202020', 'back to the design');

        vstack._popup.close();
        settings.set_string('pack', 'nord');
        vstack.openPreferences();
        const isShown = () => global.get_window_actors().some(({metaWindow}) => metaWindow.title === 'Vstack');
        for (let i = 0; i < 200 && !isShown(); i++)
            await sleep(50);
        check(isShown(), 'the preferences open');
        await sleep(1500);
        await this._shot('preferences', monitor);
    }

    /** The window with the other modules, which is a program of its own. */
    async _testWindow(open, check, popup, monitor) {
        const windows = () => global.get_window_actors().map(({metaWindow}) => metaWindow).filter(({title}) => title === 'Toolbelt');
        const until = async (is, message) => {
            for (let i = 0; i < 200 && !is(); i++)
                await sleep(50);
            check(is(), message);
        };
        const runs = () => GLib.spawn_command_line_sync('pgrep -f release/vstack-gnome')[1].length > 0;
        const settings = () => {
            try {
                return JSON.parse(new TextDecoder().decode(GLib.file_get_contents(`${GLib.get_user_config_dir()}/vstack/settings.json`)[1]));
            } catch {
                return {};
            }
        };
        check(!runs(), 'it does not run before');
        await this._move(monitor.x + 960, monitor.y + 540);  // out of the corner that opens the overview
        await sleep(300);
        Main.overview.hide();
        await sleep(1000);
        await open();
        check(popup._tools.visible, 'the popup has a button for it');
        await this._shot('button', monitor);
        const [x, y] = popup._tools.get_transformed_position();
        await this._move(x + popup._tools.width / 2, y + popup._tools.height / 2);
        await this._click();
        await until(() => windows().length === 1, 'the button opens the window');
        await until(() => global.display.focus_window === windows()[0], 'which has the keyboard');
        await sleep(800);
        const TAB = 15, SPACE = 57;
        // Over both modules and "Settings" to the switch of the first one
        for (const key of [TAB, TAB, TAB, TAB, SPACE])
            await this._press(key);
        await until(() => settings().modules?.network, 'the network can be turned on');
        check(settings().modules.clipboard, 'that of KDE stays as it was');
        await sleep(2500);
        await this._shot('network', monitor);
        await this._press(LEFTCTRL, TAB);
        for (const key of [TAB, TAB, TAB, TAB, SPACE])
            await this._press(key);
        await until(() => settings().modules?.system, 'the system page can be turned on');
        await sleep(3500);
        await this._shot('system', monitor);
        await this._press(ESC);
        await until(() => windows().length === 0, 'Escape closes it');
        await sleep(1000);
        check(runs(), 'it still counts what is used');
        Shell.AppSystem.get_default().lookup_app(`${APP_ID}.desktop`).activate();
        await until(() => windows().length === 1, 'the app opens the window of the same program');
        await until(() => global.display.focus_window === windows()[0], 'which comes to the front');
        await sleep(800);
        for (const key of [TAB, TAB, TAB, TAB, SPACE])
            await this._press(key);
        await until(() => settings().modules?.network === false, 'the network can be turned off');
        await this._press(ESC);
        await until(() => !runs(), 'then nothing runs without a window');
    }

    async _run() {
        const check = (ok, message) => {
            if (!ok)
                throw new Error(message);
        };
        const seat = global.stage.context.get_backend().get_default_seat();
        this._keyboard = seat.create_virtual_device(Clutter.InputDeviceType.KEYBOARD_DEVICE);
        this._pointer = seat.create_virtual_device(Clutter.InputDeviceType.POINTER_DEVICE);
        await sleep(2500);
        // Shortcuts don't work before this. Changing the scale earlier can even stop GNOME from getting here.
        for (let i = 0; Main.actionMode === Shell.ActionMode.NONE; i++) {
            check(i < 200, 'GNOME has started');
            await sleep(50);
        }
        GLib.file_set_contents(`${GLib.getenv('E2E_OUT')}/started`, '');
        if (GLib.getenv('E2E_PART') === 'scaled') {
            for (let i = 0; global.display.get_monitor_scale(0) !== 1.5; i++) {
                check(i < 200, 'monitor 0 is at 150%');
                await sleep(50);
            }
        }
        Main.overview.hide();
        await sleep(1000);

        const vstack = Main.extensionManager.lookup(UUID).stateObj;
        const popup = vstack._popup;
        const show = items => {
            vstack._history.items = items;
            popup.refresh();
        };
        const {panel} = popup;
        const hotkey = () => this._press(LEFTMETA, V);
        const open = async () => {
            popup.lastPaintMs = null;
            await hotkey();
            // A busy computer may need longer than hotkey() waits. The latency part checks the speed.
            for (let i = 0; i < 40 && (!popup.isOpen || popup.lastPaintMs === null); i++)
                await sleep(50);
            check(popup.isOpen, 'hotkey opens');
            check(popup.lastPaintMs !== null, 'the popup is drawn');
        };

        const part = GLib.getenv('E2E_PART');
        if (part === 'clipboard') {
            await this._testClipboard(vstack, open, check);
            return;
        }
        if (part === 'order') {
            await this._testOrder(vstack, open, check);
            return;
        }
        if (part === 'daemon') {
            await this._testDaemon(vstack, open, check);
            return;
        }
        vstack._daemon.push = () => {};  // it doesn't have these samples
        show(fakeItems());
        const activated = [];
        popup._onActivate = (item, plain) => activated.push(`${item.text},${plain}`);
        const primary = Main.layoutManager.primaryMonitor;
        if (part === 'window') {
            await this._testWindow(open, check, popup, primary);
            return;
        }
        if (part === 'look') {
            await this._testLook(vstack, open, check, primary);
            return;
        }
        if (part === 'corners' || part === 'scaled') {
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
        check(!popup.isOpen && activated.pop() === `${fakeItems()[0].text},false`, 'Enter pastes the latest copy');

        await open();
        await this._click();
        check(!popup.isOpen, 'click outside closes');

        await open();
        await this._press(DOWN);
        await this._move(monitor.x + 1500, monitor.y + 200);
        await hotkey();
        check(popup.isOpen && panel.x === monitor.x + 1512 && panel.y === monitor.y + 200,
        `the hotkey moves the popup to the pointer: ${panel.x},${panel.y}`);
        check(popup._selected === 1, 'and keeps what was selected');
        await this._move(panel.x + 100, panel.y + 150);
        await hotkey();
        check(!popup.isOpen, 'the hotkey closes it with the pointer on it');
        await this._move(monitor.x + 700, monitor.y + 300);

        const shell = new Gio.Settings({schema_id: 'org.gnome.shell.keybindings'});
        const tray = () => shell.get_strv('toggle-message-tray').join();
        check(tray() === '<Super>m', `the message list only keeps Super+M: ${tray()}`);
        vstack._giveShortcutsBack();
        check(tray() === '<Super>v,<Super>m', `it gets Super+V back when Vstack is turned off: ${tray()}`);
        vstack._takeShortcuts();
        check(tray() === '<Super>m', 'and Vstack takes it again');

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
        await this._press(LEFTCTRL, Z);
        check(popup._items.length === 10 && popup._items[9].pinned, 'Ctrl+Z brings it back with its pin');
        await this._press(DOWN);
        await this._press(DEL);
        check(popup._items.length === 9, 'and it can be deleted again');
        await this._press(ESC);

        await open();
        await this._move(panel.x + 100, panel.y + 150);
        for (const step of [1, 1, -1])
            this._pointer.notify_discrete_scroll(GLib.get_monotonic_time(),
                step > 0 ? Clutter.ScrollDirection.DOWN : Clutter.ScrollDirection.UP, Clutter.ScrollSource.WHEEL);
        await sleep(150);
        check(popup._top === 1, `wheel moves one card at a time (top ${popup._top})`);
        await this._shot('hover', monitor);
        const plain = popup._cards.find(card => card.visible && card.index === 1)._delete;
        const [px, py] = plain.get_transformed_position();
        await this._move(px + plain.width / 2, py + plain.height / 2);
        check(popup._tip.visible && popup._tip.text === 'Delete', 'an icon tells its name');
        await this._shot('tip', monitor);
        await this._move(panel.x + 100, panel.y + 150);
        check(!popup._tip.visible, 'the name goes away again');
        await this._click();
        check(!popup.isOpen && activated.length === 1, 'clicking a card pastes it');

        await this._move(monitor.x + 700, monitor.y + 300);
        await open();
        await this._press(18);  // e
        await this._press(50);  // m
        check(popup._entry.text === 'em' && popup._items.length === 1, `typing searches (${popup._entry.text}, ${popup._items.length})`);
        const shown = actor => actor.visible && actor.width > 50 && actor.height > 15 &&
            actor.get_transformed_position()[1] < panel.y + panel.height;
        check(shown(popup._entry) && shown(popup._cards[0]) && panel.height < 200, `search is drawn, panel ${panel.height}, entry ${popup._entry.width}x${popup._entry.height}`);
        await this._shot('search', monitor);
        // As the daemon would answer.
        popup._found = [{...popup._items[0], text: '…the <em>&\nmore', marks: [[6, 8]]}];
        popup.refresh();
        const marked = popup._cards[0]._label.clutter_text;
        check(marked.text === '…the <em>&\nmore' && marked.get_layout().get_attributes(), `the match is shown: ${marked.text}`);
        await this._shot('marked', monitor);
        await this._press(45);
        check(popup._items.length === 0, 'no matches');
        await this._shot('no-matches', monitor);
        for (let i = 0; i < 3; i++)
            await this._press(14);  // backspace
        check(!popup._entry.visible && popup._items.length === 9, 'emptying the search shows everything');
        await this._press(DOWN);
        check(popup._selected === 1, 'arrows work after a search');
        await this._press(18);
        await this._press(ESC);
        await open();
        check(!popup._entry.visible && popup._selected === 0, 'opening again starts fresh');
        await this._press(ESC);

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
        await this._press(LEFTCTRL, Z);
        check(popup._items.length === 9, 'Ctrl+Z undoes "Clear all"');
        await this._press(LEFTCTRL, LEFTSHIFT, DEL);
        check(popup._items.length === 1, 'Ctrl+Shift+Delete clears too');
        await this._shot('light-pinned', monitor);
        await this._press(DEL);
        check(popup._items.length === 0, 'last item deleted');
        await this._press(ENTER);
        await this._shot('empty', monitor);
        await this._press(ESC);

        Main.extensionManager.disableExtension(UUID);
        await sleep(300);
        check(!Main.uiGroup.get_children().some(c => c.style_class?.includes('vstack')), 'disable cleans up');
    }

    async _testDaemon(vstack, open, check) {
        const {makeItem} = await import(`file://${vstack.path}/history.js`);
        const until = async (test, message) => {
            for (let i = 0; i < 100 && !test(); i++)
                await sleep(50);
            check(test(), message);
        };
        const copy = text => vstack._history.add(
            makeItem(text, new Map([[TEXT, new GLib.Bytes(new TextEncoder().encode(text))]])));
        const texts = () => vstack._history.items.map(item => item.text);
        const idle = () => vstack._daemon._queue.ops.length === 0;
        const lock = async () => {  // what GNOME does to extensions when the screen locks and unlocks
            Main.extensionManager.disableExtension(UUID);
            await sleep(300);
            Main.extensionManager.enableExtension(UUID);
            await sleep(100);
        };
        const pid = () => {
            try {
                return Gio.DBus.session.call_sync('org.freedesktop.DBus', '/org/freedesktop/DBus',
                    'org.freedesktop.DBus', 'GetConnectionUnixProcessID', new GLib.Variant('(s)', [APP_ID]),
                    null, Gio.DBusCallFlags.NO_AUTO_START, -1, null).deepUnpack()[0];
            } catch {
                return 0;
            }
        };
        const proc = name => new TextDecoder().decode(GLib.file_get_contents(`/proc/${pid()}/${name}`)[1]);
        const mode = path => (Gio.File.new_for_path(path).query_info('unix::mode', 0, null)
            .get_attribute_uint32('unix::mode') & 0o777).toString(8);
        const type = async (...keys) => {
            for (const key of keys)
                await this._press(key);
            await sleep(150);
        };
        const [A, B, E, F, H, L, R, Z] = [30, 48, 18, 33, 35, 38, 19, 44];

        await until(() => pid() > 0, 'D-Bus starts the daemon');
        const data = `${GLib.get_user_data_dir()}/vstack`;
        check(mode(data) === '700' && mode(`${data}/history.db`) === '600', 'only the user can read the history');

        const exact = '\tzebra crossing\r\n\t  مرحبا 🎉  \n';
        copy(exact);
        for (let i = 0; i < 250; i++)
            copy(`number ${i}`);
        await until(idle, 'everything is stored');
        check(texts().length === 200 && !texts().includes(exact), 'the first copy is no longer in memory');

        const {_popup: popup} = vstack;
        await this._move(700, 300);
        await open();
        await type(Z, E, B, A, R);  // typo for "zebra"
        check(popup._items.length === 1 && popup._items[0].text.includes('zebra'), `finds an old copy despite a typo, got ${popup._items.length}`);
        await this._shot('search-full', Main.layoutManager.primaryMonitor);
        await this._press(ESC);
        await open();
        await type(L, V, P, F, H);  // the keys of the Arabic word
        check(popup._items.length === 1 && popup._items[0].text.includes('zebra'), `finds it in the wrong layout, got ${popup._items.length}`);

        const {monitors: [monitor]} = Main.layoutManager;
        await this._press(LEFTCTRL, E);
        await until(() => popup._editor.visible, 'an old copy is loaded into the editor');
        check(popup._field.text === exact && !popup._list.visible && !popup._header.visible, `with its whole text: ${popup._field.text}`);
        await this._press(ESC);
        check(popup.isOpen && !popup._editor.visible && popup._items.length === 1 && popup._entry.visible, 'Esc goes back to the search');
        await this._press(ENTER);
        await until(() => texts()[0] === exact, 'an old copy is loaded and moves to the top');
        check(new TextDecoder().decode(vstack._history.items[0].formats.get(TEXT).toArray()) === exact, 'its bytes are exact');
        check(texts().length === 200, 'still 200 in memory');
        vstack._history.togglePin(vstack._history.items[5]);
        const before = texts();
        await until(idle, 'stored');

        await lock();
        const began = GLib.get_monotonic_time();
        await until(() => vstack._history.items.length === 200, 'history is back after the screen was locked');
        this._log(`200 items loaded in ${((GLib.get_monotonic_time() - began) / 1000 + 100).toFixed(0)} ms or less`);
        check(texts().join('|') === before.join('|') && vstack._history.items[5].pinned, 'same order and pins');

        const cpu = () => proc('stat').split(' ').slice(13, 15).reduce((sum, ticks) => sum + Number(ticks), 0);
        const ticks = cpu();
        await sleep(5000);
        const used = cpu() - ticks;
        this._log(`daemon idle: ${proc('status').match(/VmRSS:\s+(.*)/)[1]} RSS, ${proc('smaps_rollup').match(/Pss:\s+(.*)/)[1]} Pss, ` +
            `${used} CPU ticks in 5 s`);
        check(used <= 1, 'the daemon does nothing when idle');

        // Passwords and keys
        const {_popup: shown} = vstack;  // the one from before the lock is gone
        copy('Summer2024!');
        const secret = vstack._history.items[0];
        await until(() => vstack._history.secrets.has(secret.id), 'the daemon finds a password');
        await this._press(LEFTMETA, V);
        const [card] = shown._cards;
        check(!card._label.text.includes('Summer') && !card.accessible_name.includes('Summer') && card._label.text.includes('••••'),
            `it is hidden: ${card._label.text}`);
        check(card.height <= 90, `compact, got ${card.height}`);
        await this._shot('secret', monitor);
        await this._press(LEFTCTRL, E);
        await until(() => shown._editor.visible && shown._field.text === 'Summer2024!', 'the editor shows it');
        check(card._label.text.includes('Looks like'), `it is only a guess: ${card._label.text}`);
        const mark = async label => {
            check(shown._mark.label === label, `the button says ${shown._mark.label}`);
            const [mx, my] = shown._mark.get_transformed_position();
            await this._move(mx + shown._mark.width / 2, my + shown._mark.height / 2);
            await this._click();
            await until(() => !shown._editor.visible, 'back to the list');
        };
        await mark('Not a password');
        check(card._label.text === 'Summer2024!', `it is shown again: ${card._label.text}`);
        await sleep(300);
        check(!vstack._history.secrets.has(secret.id), 'the daemon knows that too');
        await this._press(LEFTCTRL, E);
        await until(() => shown._editor.visible, 'the editor opens again');
        await mark('It\'s a password');
        await until(() => card._label.text.includes('deleted soon'), 'now it is certain');
        await sleep(300);
        check(vstack._history.secrets.get(secret.id) === true, 'for the daemon too');
        await this._press(ESC);
        vstack._history.remove(secret);
        await until(idle, 'stored');

        // Down, and it can't come back.
        const link = GLib.getenv('E2E_DAEMON');
        GLib.rename(link, `${link}-away`);
        Gio.Subprocess.new(['kill', '-9', `${pid()}`], Gio.SubprocessFlags.NONE);
        await until(() => pid() === 0, 'daemon is gone');
        copy('private words');
        const [, removed] = vstack._history.items;
        vstack._history.remove(removed);
        await sleep(500);
        check(texts()[0] === 'private words' && texts().length === 199, 'recent items keep working without the daemon');
        const pending = new TextDecoder().decode(GLib.file_get_contents(`${GLib.get_user_state_dir()}/vstack/pending.json`)[1]);
        check(pending.includes(removed.id) && !pending.includes('private'), `the removal is on disk, the copy is not: ${pending}`);
        check(mode(`${GLib.get_user_state_dir()}/vstack/pending.json`) === '600', 'only the user can read it');
        await this._press(LEFTMETA, V);  // open() knows the popup from before the lock
        await type(A);
        check(vstack._popup.isOpen && vstack._popup._items.length === 1, `search still finds recent items, got ${vstack._popup._items.length}`);
        await this._press(ESC);
        await lock();
        await sleep(300);
        check(vstack._daemon._queue.ops.length === 2, 'changes wait through a screen lock');

        GLib.rename(`${link}-away`, link);
        await lock();
        await until(() => idle() && texts().length === 200, 'daemon is back');
        check(texts()[0] === 'private words' && !texts().includes(removed.text), 'the copy arrived, the removed one stays gone');
        await sleep(300);
        check(!GLib.file_test(`${GLib.get_user_state_dir()}/vstack/pending.json`, GLib.FileTest.EXISTS), 'nothing left waiting on disk');

        vstack._history.clear();
        await until(() => idle() && texts().length === 1, 'clear');
        await lock();
        await sleep(500);
        check(texts().length === 1 && vstack._history.items[0].pinned, 'clear keeps only the pinned one');
    }

    /** Paste several copies one after another into a real app. */
    async _testOrder(vstack, open, check) {
        const {HTML, makeItem} = await import(`file://${vstack.path}/history.js`);
        const {_history: history, _popup: popup, _pill: pill, _sequence: sequence, _clipboard: clipboard} = vstack;
        const file = `${GLib.getenv('E2E_OUT')}/app.json`;
        const until = async (test, message) => {
            for (let i = 0; i < 60 && !test(); i++)
                await sleep(50);
            check(test(), message);
        };
        let view = '';
        const paste = async (text, message) => {
            await this._press(LEFTCTRL, V);
            await until(() => GLib.file_test(file, GLib.FileTest.EXISTS), `${message}: nothing was pasted`);
            const got = JSON.parse(new TextDecoder().decode(GLib.file_get_contents(file)[1]));
            GLib.unlink(file);
            view += text;
            check(got.view === view && got[TEXT] === text, `${message}: got ${JSON.stringify(got).slice(0, 400)}`);
            return got;
        };
        const pillSays = (text, count) => pill.actor.visible && pill._text.text === text && pill._count.text === count;
        const click = async actor => {
            const [x, y] = actor.get_transformed_position();
            await this._move(x + actor.width / 2, y + actor.height / 2);
            await this._click();
        };
        const card = index => popup._cards.find(c => c.visible && c.index === index);
        const labels = () => popup._cards.filter(c => c.visible).map(c => c._order.label).join('');
        const monitor = Main.layoutManager.primaryMonitor;

        Gio.Subprocess.new(['gjs', '-m', `${this.path}/app.js`], Gio.SubprocessFlags.NONE);
        for (let i = 0; i < 100 && !global.display.focus_window; i++)
            await sleep(100);
        check(global.display.focus_window, 'test app opens');
        const app = global.display.focus_window;
        // Leaving the corner where the pointer starts can open the overview.
        await this._move(monitor.x + 960, monitor.y + 540);
        await this._move(monitor.x + 700, monitor.y + 300);
        await sleep(500);
        Main.overview.hide();
        await until(() => !Main.overview.visible, 'the overview is closed');
        await sleep(500);
        const bytes = value => new GLib.Bytes(new TextEncoder().encode(value));
        const rich = '\tمرحبا 🎉\r\n  two\n';
        const long = `long ${'ab '.repeat(33000)}`;
        for (const [text, html] of [['four'], [long], [rich, '<b>two</b>'], ['one']])
            history.add(makeItem(text, new Map(html ? [[TEXT, bytes(text)], [HTML, bytes(html)]] : [[TEXT, bytes(text)]])));

        await open();
        check(!popup._footer.visible && labels() === '++++', 'no order at first');
        await this._press(LEFTCTRL, ENTER);
        check(popup.isOpen && labels() === '1+++' && popup._start.label === 'Paste 1 in order' && popup._footer.visible, `Ctrl+Enter adds: ${labels()}`);
        await this._press(LEFTCTRL, ENTER);
        check(labels() === '++++' && !popup._footer.visible, 'and takes out again');
        await this._press(LEFTCTRL, ENTER);
        await this._press(ESC);
        await open();
        check(labels() === '++++', 'closing without a start forgets the order');

        await click(card(3)._order);
        check(popup._tip.text === 'Take out of the paste order', `the tip follows: ${popup._tip.text}`);
        await click(card(0)._order);
        await click(card(1)._order);
        await click(card(2)._order);
        check(popup.isOpen && labels() === '2341', `a click on the number adds: ${labels()}`);
        await click(card(3)._delete);
        check(!popup._tip.visible, 'no tip without its icon');
        check(labels() === '123' && popup._start.label === 'Paste 3 in order', `a deleted copy leaves the order: ${labels()}`);
        check(popup.panel.height <= 420, `panel height ${popup.panel.height}`);
        await this._shot('order', monitor);
        await this._press(ENTER);
        check(!popup.isOpen && !sequence.isWaiting(0) && pillSays('one', '1 of 3'), `Enter starts it: ${pill._text.text}, ${pill._count.text}`);
        await sleep(600);
        check(!GLib.file_test(file, GLib.FileTest.EXISTS) && pillSays('one', '1 of 3'), 'nothing is pasted or skipped by itself');
        check(global.display.focus_window === app && !Main.modalCount,
            `the pill leaves the focus alone: ${global.display.focus_window?.title}, ${app.title}, ${Main.modalCount}`);
        await this._shot('pill', monitor);
        const {x, width, y} = pill.actor;
        check(Math.abs(x + width / 2 - monitor.x - monitor.width / 2) <= 1 && y > monitor.y && y < monitor.y + 60,
            `the pill is at the top centre: ${x},${y} ${width}`);

        await paste('one', 'first');
        await until(() => pillSays('مرحبا 🎉 two', '2 of 3'), 'the second one is next');
        await sleep(300);
        const got = await paste(rich, 'second');
        check(got[HTML] === '<b>two</b>', `with its formats: ${got[HTML]}`);
        await until(() => pill._count.text === '3 of 3', 'the third one is next');
        await this._shot('pill-long', monitor);
        await sleep(300);
        await paste(long, 'third');
        await until(() => pill._text.text === 'All 3 pasted' && pill.actor.visible, 'says that all are pasted');
        await this._shot('done', monitor);
        check(!sequence.running && !sequence.length, 'the order is over');
        await sleep(1400);
        check(!pill.actor.visible, 'and goes away');
        check(history.items.map(item => item.text.slice(0, 4)).join() === `long,${rich.slice(0, 4)},one`, 'pasting moves to the top, adds nothing');

        // Opened again while it runs, by a click on the pill.
        const [longItem, richItem, oneItem] = history.items;
        const start = async (...items) => {
            await open();
            items.forEach(item => sequence.toggle(item));
            await click(popup._start);
            check(!popup.isOpen && sequence.running, 'the button starts it');
            await until(() => clipboard._watched?.since < Infinity, 'it is on the clipboard');
            await sleep(200);
        };
        await start(oneItem, longItem, richItem);
        await paste('one', 'first of the second order');
        await until(() => pill._count.text === '2 of 3', 'next');
        await sleep(300);
        await click(pill._button);
        check(popup.isOpen && labels() === '+23' && popup._start.label === 'Paste 2 in order', `what is left is shown: ${labels()}`);
        await this._shot('left', monitor);
        await click(card(1)._delete);
        await until(() => pillSays('مرحبا 🎉 two', '2 of 2'), 'deleting the next one offers the one after it');
        await this._press(ESC);
        check(sequence.running, 'closing keeps an order that runs');
        await sleep(300);
        await paste(rich, 'after the deleted one');
        await until(() => pill._text.text === 'All 2 pasted', 'done without the deleted one');

        // What cancels it.
        await start(oneItem, richItem);
        await this._press(65);  // F7, the app copies
        await until(() => !sequence.running && !pill.actor.visible, 'a new copy cancels it');
        await until(() => history.items[0].text === 'only & html', 'and is saved');
        history.remove(history.items[0]);
        await start(oneItem, richItem);
        await click(pill._cancel);
        check(!sequence.running && !pill.actor.visible && !popup.isOpen, 'the x cancels it');
        await start(oneItem, richItem);
        await open();
        await this._press(LEFTSHIFT, ENTER);
        await until(() => GLib.file_test(file, GLib.FileTest.EXISTS), 'a normal paste');
        view = JSON.parse(new TextDecoder().decode(GLib.file_get_contents(file)[1])).view;
        GLib.unlink(file);
        check(!sequence.running && !pill.actor.visible, 'cancels it');

        // Copies that are only in the full history, and one that is gone from there.
        await until(() => vstack._daemon._queue.ops.length === 0, 'everything is stored');
        await start({id: 'gone', text: 'gone', pinned: false}, {id: oneItem.id, text: 'one', pinned: false});
        await until(() => pillSays('one', '1 of 1'), 'a copy that is gone is left out');
        await paste('one', 'loaded from the full history');
        await until(() => pill._text.text === 'Pasted', 'done');

        // The helper stops.
        await start(oneItem, richItem);
        clipboard._helper.force_exit();
        await until(() => !sequence.running && !pill.actor.visible, 'cancelled without the helper');
        await start(oneItem, richItem);
        await paste('one', 'works again');

        await until(() => pill._count.text === '2 of 2', 'and goes on');
        const settings = new Gio.Settings({schema_id: 'org.gnome.desktop.interface'});
        settings.set_string('color-scheme', 'prefer-light');
        await sleep(1200);
        await click(pill._button);
        await this._shot('light', monitor);
        await this._press(ESC);
        Main.extensionManager.disableExtension(UUID);
        await sleep(300);
        check(!Main.uiGroup.get_children().some(c => c.style_class?.includes('vstack')), 'disable cleans up');
        check(clipboard._helper === null && clipboard._timeouts.size === 0, 'disable stops the helper and timers');
    }

    async _testClipboard(vstack, open, check) {
        const out = GLib.getenv('E2E_OUT');
        const {_history: history, _popup: popup} = vstack;
        const read = name => {
            try {
                return new TextDecoder().decode(GLib.file_get_contents(`${out}/${name}`)[1]);
            } catch {
                return '';
            }
        };
        const until = async (test, message) => {
            for (let i = 0; i < 60 && !test(); i++)
                await sleep(50);
            check(test(), message);
        };
        const start = async (argv, message) => {
            const before = global.display.focus_window;
            Gio.Subprocess.new(argv, Gio.SubprocessFlags.NONE);
            for (let i = 0; i < 100 && [before, null].includes(global.display.focus_window); i++)
                await sleep(100);
            check(![before, null].includes(global.display.focus_window), message);
            await sleep(500);
        };
        const [F5, F7, F8] = [63, 65, 66];
        const expected = {
            'text/plain;charset=utf-8': '\tif (x)\r\n\t  مرحبا 🎉  \n', 'text/html': '<b>\tمرحبا</b>\n ', 'text/rtf': '{\\rtf1 hi}',
        };
        const text = expected['text/plain;charset=utf-8'];
        const pasted = async (message, rich) => {
            await until(() => read('app.json'), `${message}: nothing was pasted`);
            const got = JSON.parse(read('app.json'));
            GLib.unlink(`${out}/app.json`);
            check(got['text/plain;charset=utf-8'] === text, `${message}: text is exact, got ${JSON.stringify(got)}`);
            for (const mime of ['text/html', 'text/rtf'])
                check(got[mime] === (rich ? expected[mime] : undefined), `${message}: ${mime} got ${JSON.stringify(got[mime])}`);
            return got;
        };

        await start(['gjs', '-m', `${this.path}/app.js`], 'test app opens');
        const app = global.display.focus_window;
        // Leaving the corner where the pointer starts can open the overview.
        await this._move(960, 540);
        await this._move(700, 300);
        await sleep(500);
        Main.overview.hide();
        await until(() => !Main.overview.visible, 'the overview is closed');
        await sleep(500);
        await this._press(F5);
        await until(() => history.items.length === 1, 'a copy is captured');
        check(history.items[0].text === text && history.items[0].rich && history.items[0].formats.size === 3, 'captured with all formats');
        // GTK apps can't send the password marker (its name has no slash), so stand in for the clipboard.
        const {_selection: selection} = vstack._clipboard;
        for (const [hint, saved] of [['secret', false], ['public', true]]) {
            const read_ = [];
            vstack._clipboard._selection = {
                get_mimetypes: () => ['text/plain;charset=utf-8', 'x-kde-passwordManagerHint'],
                transfer_async: async (_type, mime, _size, stream) => {
                    read_.push(mime);
                    stream.write_all(new TextEncoder().encode(mime.startsWith('x-kde') ? hint : `hunter2 ${hint}`), null);
                },
            };
            await vstack._clipboard._capture();
            check(history.items.some(i => i.text === `hunter2 ${hint}`) === saved, `password marker "${hint}"`);
            check(read_[0] === 'x-kde-passwordManagerHint' && (saved || read_.length === 1), 'a secret itself is never read');
        }
        // What Chromium offers for a copy from Bitwarden's extension, and from its web page
        for (const [text_, address, secret] of [
            ['moonlight', 'chrome-extension://nngceckbapebfimnlniiiahkandclblb/popup/index.html', true],
            ['daylight', 'https://example.com/nngceckbapebfimnlniiiahkandclblb', false],
        ]) {
            vstack._clipboard._selection = {
                get_mimetypes: () => ['text/plain;charset=utf-8', 'chromium/x-source-url'],
                transfer_async: async (_type, mime, size, stream) => {
                    const bytes = new TextEncoder().encode(mime.startsWith('chromium') ? address : text_);
                    stream.write_all(size < 0 ? bytes : bytes.slice(0, size), null);
                },
            };
            await vstack._clipboard._capture();
            await sleep(500);
            check(history.items[0].text === text_ && history.secrets.has(history.items[0].id) === secret, `${text_}: a password is ${secret}`);
            history.remove(history.items[0]);
        }
        await until(() => history.secrets.size === 0, 'they are gone');
        vstack._clipboard._selection = selection;
        check(vstack._clipboard._focus.includes('io.github.vstack.TestApp'), `the app of a copy: ${vstack._clipboard._focus}`);
        check(history.secrets.size === 0, 'nothing is a password so far');
        // The same app under the name of a password manager
        await start(['env', 'E2E_APP=org.keepassxc.KeePassXC', 'gjs', '-m', `${this.path}/app.js`], 'password manager opens');
        await this._press(F7);
        await until(() => history.items[0].text === 'only & html', 'its copy is noticed');
        await until(() => history.secrets.get(history.items[0].id), 'and is a password');
        global.display.focus_window.delete(global.get_current_time());
        await until(() => global.display.focus_window === app, 'it is closed');
        history.remove(history.items[0]);
        await sleep(700);
        history.remove(history.items[0]);
        await this._press(F8);
        await sleep(300);
        check(history.items.length === 1, 'a copy over the limit is not saved');
        await this._press(F7);
        await until(() => history.items.length === 2 && history.items[0].text === 'only & html', 'HTML only gets readable text');
        await this._press(F5);
        await until(() => history.items[0].text === text, 'copying again moves to the top');
        check(history.items.length === 2, 'no duplicate');

        for (const layout of [0, 1]) {
            const name = ['US', 'Arabic'][layout];
            getInputSourceManager().inputSources[layout].activate(true);
            await sleep(500);
            await this._press(F7);
            await until(() => history.items[0].text === 'only & html', 'other copy on top');
            await open();
            await this._press(DOWN);
            const began = GLib.get_monotonic_time();
            await this._press(ENTER);
            await pasted(`${name}: normal paste`, true);
            this._log(`${name}: Enter to pasted, read back in three formats: ${((GLib.get_monotonic_time() - began) / 1000).toFixed(0)} ms or less`);
            check(history.items[0].text === text && history.items.length === 2, 'pasting moves to the top, adds nothing');

            await open();
            await this._press(LEFTSHIFT, ENTER);
            await pasted(`${name}: plain paste`, false);
            await sleep(200);
            check(history.items.length === 2, 'plain paste adds nothing');
        }

        // Changed before it is pasted
        getInputSourceManager().inputSources[0].activate(true);
        await sleep(300);
        await open();
        await this._press(LEFTCTRL, 18);
        await until(() => popup._editor.visible, 'Ctrl+E opens the editor');
        check(popup._field.text === text, `with the text: ${popup._field.text}`);
        for (const key of [45, 21])  // x and y
            await this._press(key);
        await this._press(LEFTSHIFT, ENTER);
        const monitor = Main.layoutManager.primaryMonitor;
        await this._shot('editor', monitor);
        await this._press(ENTER);
        await until(() => read('app.json'), 'the edited text is pasted');
        const got = JSON.parse(read('app.json'));
        GLib.unlink(`${out}/app.json`);
        check(got['text/plain;charset=utf-8'] === `xy\n${text}` && !got['text/html'], `as text: ${JSON.stringify(got)}`);
        check(history.items.length === 3 && history.items[0].text === `xy\n${text}` && history.items[1].text === text, 'and saved beside the original');
        history.remove(history.items[0]);
        await open();
        const edit = popup._cards[0]._edit;
        const [ex, ey] = edit.get_transformed_position();
        await this._move(ex + edit.width / 2, ey + edit.height / 2);
        await this._click();
        await until(() => popup._editor.visible, 'the icon opens it too');
        await this._press(ENTER);
        await pasted('without a change', true);
        check(history.items.length === 2, 'nothing new without a change');

        // The helper is gone: formatted items still paste, as text.
        const helper = vstack._clipboard._helper;
        const spawn = vstack._clipboard._startHelper;
        this._log(`helper memory: ${read(`../../../../../../../../proc/${helper.get_identifier()}/status`).match(/VmRSS:\s+(.*)/)?.[1]}, ` +
            `its share: ${read(`../../../../../../../../proc/${helper.get_identifier()}/smaps_rollup`).match(/Pss:\s+(.*)/)?.[1]} (Pss)`);
        helper.force_exit();
        await sleep(300);
        vstack._clipboard._startHelper = () => {};
        await open();
        await this._press(ENTER);
        await pasted('without helper', false);
        vstack._clipboard._startHelper = spawn;

        const crlf = text.replaceAll('\r\n', '\r').replaceAll('\n', '\r');  // what Enter sends in a terminal
        for (const [command, name] of [['ptyxis', 'Ptyxis'], ['gnome-terminal', 'GNOME Terminal']]) {
            const file = `term-${command}`;
            const run = `stty raw -echo; cat > "${out}/${file}"`;
            await start(command === 'ptyxis' ? ['ptyxis', '-s', '--', 'sh', '-c', run] : ['gnome-terminal', '--', 'sh', '-c', run], `${name} opens`);
            await sleep(700);
            for (const layout of [0, 1]) {
                getInputSourceManager().inputSources[layout].activate(true);
                await sleep(300);
                await open();
                await this._press(ENTER);
                await sleep(600);
                check(read(file) === crlf.repeat(layout + 1), `${name}, layout ${layout}: pasted exactly once, got ${JSON.stringify(read(file))}`);
            }
        }

        // GNOME offers a quitting app's last copy again, as text only. Not a new copy.
        app.activate(global.get_current_time());
        await sleep(300);
        await this._press(F5);
        await sleep(300);
        const count = history.items.length;
        app.delete(global.get_current_time());
        await sleep(800);
        check(history.items.length === count && history.items[0].rich, 'closing the app adds nothing');

        const left = vstack._clipboard;
        Main.extensionManager.disableExtension(UUID);
        await sleep(300);
        check(left._helper === null && left._timeouts.size === 0, 'disable stops the helper and timers');
        check(!popup.isOpen, 'closed');
    }
}
