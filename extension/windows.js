// Puts the windows of Vstack where they belong, and knows which other window had the focus before.
import GLib from 'gi://GLib';
import Meta from 'gi://Meta';
import Mtk from 'gi://Mtk';
import Shell from 'gi://Shell';
import St from 'gi://St';

import {Blur} from './blur.js';

// The screen, the place and the size there, and whether it gets the keys. See ui/gnome.cpp.
const TITLE = /^Vstack:(.+):(-?\d+),(-?\d+),(\d+),(\d+):(keys)?$/;
// How long a window may take to get the focus back, and an app to notice that. The same as on KDE, see focus.rs.
const PATIENCE_MS = 1500;
const SETTLE_MS = 40;

export const sleep = ms => new Promise(resolve => GLib.timeout_add_once(GLib.PRIORITY_DEFAULT, ms, resolve));

/** What is known about the app of a window: its name, and its ids. */
export const appOf = window => {
    const app = window && Shell.WindowTracker.get_default().get_window_app(window);
    const ids = [app?.get_id()?.replace(/\.desktop$/, ''), window?.wm_class].filter(id => id && !id.startsWith('window:'));
    return {name: app?.get_name() ?? ids[0] ?? '', ids: [...new Set(ids)]};
};

export class Windows {
    /** @param {number} pid the program whose windows these are */
    constructor(pid) {
        this._pid = pid;
        this._before = null;  // the window that had the focus before ours
        this._focused = 0;  // since when it has that again
        this._areas = new Map();  // what to blur, by the title of the window
        this._blurs = new Map();
        global.display.connectObject('window-created', (_display, window) => this._onCreated(window),
            'notify::focus-window', () => this._onFocus(), this);
        this._onFocus();
    }

    destroy() {
        for (const blur of this._blurs.values())
            blur.destroy();
        this._blurs.clear();
        global.display.disconnectObject(this);
        for (const window of global.display.list_all_windows())
            window.disconnectObject(this);
        this._before = null;
    }

    /** What the title says, or null if the window isn't one of these. */
    _read(window) {
        const place = window.get_pid() === this._pid ? TITLE.exec(window.title ?? '') : null;
        if (!place)
            return null;
        const [, screen, x, y, width, height, keys] = place;
        return {screen, rect: [x, y, width, height].map(Number), keys: keys !== undefined};
    }

    _onFocus() {
        const window = global.display.focus_window;
        const ours = window && this._read(window);
        if (ours) {
            if (!ours.keys)
                this._before?.focus(global.get_current_time());
            return;
        }
        this._focused = GLib.get_monotonic_time();
        this._before = window;
    }

    /** Where it belongs, in the coordinates of GNOME. */
    _rect({screen, rect}) {
        const monitor = global.backend.get_monitor_manager().get_monitor_for_connector(screen);
        if (monitor < 0)
            return null;
        const area = global.display.get_monitor_geometry(monitor);
        const {scale_factor: scale} = St.ThemeContext.get_for_stage(global.stage);  // 1 if GNOME counts like the program
        const [x, y, width, height] = rect.map(value => value * scale);
        // GNOME draws its top bar over every window. What would start under it starts below, unless it covers all.
        const top = height < area.height
            ? global.workspace_manager.get_active_workspace().get_work_area_for_monitor(monitor).y : area.y;
        return new Mtk.Rectangle({x: area.x + x, y: Math.max(area.y + y, top), width, height});
    }

    _onCreated(window) {
        // The program sets the title first, and then asks for the size.
        window.connectObject('configure', (_window, config) => {
            const place = config.get_is_initial() ? this._read(window) : null;
            const rect = place && this._rect(place);
            if (!rect)
                return;
            // Such windows are above all others and on all workspaces, and nowhere in a list. GNOME doesn't animate
            // them, and never gives them the focus by itself.
            window.set_type(Meta.WindowType.DOCK);
            window.hide_from_window_list();
            window.stick();
            config.set_position(rect.x, rect.y);  // set_rect() gives the program a random size
            config.set_size(rect.width, rect.height);
        }, 'unmanaging', () => {
            this._blurs.get(window)?.destroy();
            this._blurs.delete(window);
        }, 'shown', () => {
            const place = this._read(window);
            this._blur(window);
            if (!place)
                return;
            window.make_above();
            this._put(window);
            if (place.keys)
                window.activate(global.get_current_time());
            // The popup follows the mouse to another screen.
            window.connectObject('notify::title', () => this._put(window), this);
        }, this);
    }

    /** The popup has the empty title here, because its own changes. */
    _titleOf(window) {
        if (window.get_pid() !== this._pid)
            return null;
        const place = this._read(window);
        return !place ? window.title : place.keys ? '' : null;
    }

    _blur(window) {
        this._blurs.get(window)?.destroy();
        this._blurs.delete(window);
        const areas = this._areas.get(this._titleOf(window));
        if (areas?.length && window.get_compositor_private())
            this._blurs.set(window, new Blur(window, areas));
    }

    /** Blur what is behind these parts of a window, now or once it is shown. */
    blur(title, areas) {
        this._areas.set(title, areas);
        for (const window of global.display.list_all_windows()) {
            if (this._titleOf(window) === title && window.get_compositor_private()?.visible)
                this._blur(window);
        }
    }

    _put(window) {
        const place = this._read(window);
        const rect = place && this._rect(place);
        if (rect && !rect.equal(window.get_frame_rect()))
            window.move_resize_frame(true, rect.x, rect.y, rect.width, rect.height);
    }

    /** The window that the user works with, also while the popup is open. */
    get current() {
        return this._before;
    }

    /** The name of the screen with the mouse, and the place on that. */
    pointer() {
        const [x, y] = global.get_pointer();
        const {scale_factor: scale} = St.ThemeContext.get_for_stage(global.stage);
        const manager = global.backend.get_monitor_manager();
        const monitor = global.display.get_current_monitor();
        const area = global.display.get_monitor_geometry(monitor);
        // GNOME 50 doesn't expose the logical monitor number on the object.
        const screen = manager.get_logical_monitors().flatMap(logical => logical.get_monitors())
            .find(output => manager.get_monitor_for_connector(output.get_connector()) === monitor);
        return [screen?.get_connector() ?? '', (x - area.x) / scale, (y - area.y) / scale];
    }

    /** Give the focus back to the window from before, unless something else has it already. */
    restore() {
        const window = global.display.focus_window;
        if (this._before && (!window || this._read(window)))
            this._before.focus(global.get_current_time());
    }

    /** Once that window has the focus and noticed it. Null if another one would get the keys. */
    async restored() {
        const window = this._before;
        this.restore();
        const start = GLib.get_monotonic_time();
        while (window && global.get_window_actors().some(({metaWindow}) => metaWindow === window)) {
            const now = GLib.get_monotonic_time();
            if (global.display.focus_window === window && this._before === window &&
                now - Math.max(this._focused, start) >= SETTLE_MS * 1000)
                return window;
            if (now - start > PATIENCE_MS * 1000)
                return null;
            await sleep(10);
        }
        return null;
    }

    /** The ids of the apps that have a window. */
    running() {
        const windows = global.display.list_all_windows().filter(window => !window.skip_taskbar && !this._read(window));
        return windows.map(window => appOf(window).ids[0]).filter(id => id);
    }
}
