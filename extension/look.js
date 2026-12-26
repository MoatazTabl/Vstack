import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import St from 'gi://St';

import {readOwnPacks} from './ownPacks.js';
import {css, find, isLight} from './packs.js';

Gio._promisify(Gio.File.prototype, 'replace_contents_bytes_async', 'replace_contents_finish');

/** Light or dark, and the pack of colours, for everything of Vstack in the shell. */
export class Look {
    constructor(settings) {
        this._settings = settings;
        this._system = St.Settings.get();
        this._actors = new Set();
        this._own = [];
        this._sheet = null;  // the loaded one
        this._isPacked = false;
        this._round = 0;
        this._last = Promise.resolve();
        this._cancellable = new Gio.Cancellable();
        this._context = St.ThemeContext.get_for_stage(global.stage);
        this._system.connectObject('notify::color-scheme', () => this._update(), this);
        this._settings.connectObject('changed::theme', () => this._update(), 'changed::pack', () => this._update(), this);
        this._update();
    }

    destroy() {
        this._cancellable.cancel();
        this._system.disconnectObject(this);
        this._settings.disconnectObject(this);
        this._actors.clear();
        this._unload();
    }

    /** Until it is destroyed. */
    add(actor) {
        this._actors.add(actor);
        actor.connect('destroy', () => this._actors.delete(actor));
        this._dress(actor);
    }

    get _wantsLight() {
        const theme = this._settings.get_string('theme');
        return theme === 'system' ? this._system.color_scheme !== St.SystemColorScheme.PREFER_DARK : theme === 'light';
    }

    _update() {
        const round = ++this._round;
        // One at a time, because they write to the same files.
        this._last = this._last.then(() => this._apply(round)).catch(error => {
            if (!this._cancellable.is_cancelled())
                logError(error, 'Vstack: the theme can\'t be used');
        });
    }

    async _apply(round) {
        const isCurrent = () => round === this._round && !this._cancellable.is_cancelled();
        if (!isCurrent())
            return;
        const id = this._settings.get_string('pack');
        if (id.startsWith('own:'))
            this._own = await readOwnPacks(this._cancellable);
        if (!isCurrent())
            return;
        const palette = find(id, this._own, this._wantsLight);
        let sheet = null;
        if (palette) {
            // St only takes styles from files. This folder is in memory. Two names, so that the old one stays whole.
            sheet = Gio.File.new_for_path(GLib.build_filenamev([GLib.get_user_runtime_dir(), `vstack-look-${round % 2}.css`]));
            await sheet.replace_contents_bytes_async(new GLib.Bytes(new TextEncoder().encode(css(palette))), null, false,
                Gio.FileCreateFlags.REPLACE_DESTINATION, this._cancellable);
            if (!isCurrent())
                return;
        }
        this._unload();
        if (sheet)
            this._context.get_theme().load_stylesheet(sheet);
        this._sheet = sheet;
        this._isPacked = palette !== null;
        this._isLight = palette ? isLight(palette) : this._wantsLight;
        for (const actor of this._actors)
            this._dress(actor);
    }

    _unload() {
        if (this._sheet)
            this._context.get_theme().unload_stylesheet(this._sheet);
        this._sheet = null;
    }

    _dress(actor) {
        const set = (name, on) => on ? actor.add_style_class_name(name) : actor.remove_style_class_name(name);
        // Never both: the rules of a pack replace those of the light design.
        set('light', !this._isPacked && (this._isLight ?? this._wantsLight));
        set('packed', this._isPacked);
    }
}
