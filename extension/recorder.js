// Takes all keys for a moment, so the user can press a new shortcut. The ones of GNOME do nothing until then.
import Clutter from 'gi://Clutter';
import GLib from 'gi://GLib';
import Shell from 'gi://Shell';
import St from 'gi://St';

import * as Main from 'resource:///org/gnome/shell/ui/main.js';

const TIMEOUT_S = 30;
const MODIFIERS = new Set(['Shift_L', 'Shift_R', 'Control_L', 'Control_R', 'Alt_L', 'Alt_R', 'Meta_L', 'Meta_R', 'Super_L',
    'Super_R', 'Hyper_L', 'Hyper_R', 'ISO_Level3_Shift', 'Caps_Lock', 'Num_Lock'].map(name => Clutter[`KEY_${name}`]));
const HELD = Clutter.ModifierType.SHIFT_MASK | Clutter.ModifierType.CONTROL_MASK | Clutter.ModifierType.MOD1_MASK;

export class Recorder {
    constructor() {
        // What the key gives, its place in the numbers of X11, and what is held. All 0 if the user gave up.
        this.keys = new Promise(resolve => (this._resolve = resolve));
        this._actor = new St.Widget({reactive: true, can_focus: true, width: 0, height: 0});
        Main.uiGroup.add_child(this._actor);
        this._actor.connect('key-press-event', (_actor, event) => this._onKey(event));
        this._grab = Main.pushModal(this._actor, {actionMode: Shell.ActionMode.NONE});
        // A click gives up.
        this._click = global.stage.connect('captured-event', (_stage, event) => {
            if (event.type() === Clutter.EventType.BUTTON_PRESS)
                this.stop();
            return Clutter.EVENT_PROPAGATE;
        });
        this._timeout = GLib.timeout_add_seconds_once(GLib.PRIORITY_DEFAULT, TIMEOUT_S, () => {
            this._timeout = 0;
            this.stop();
        });
    }

    _onKey(event) {
        const key = event.get_key_symbol();
        if (MODIFIERS.has(key))
            return Clutter.EVENT_STOP;
        const state = event.get_state();
        // Super is written in two ways.
        const isSuper = state & (Clutter.ModifierType.SUPER_MASK | Clutter.ModifierType.MOD4_MASK);
        const held = state & HELD | (isSuper ? Clutter.ModifierType.MOD4_MASK : 0);
        this._finish(key === Clutter.KEY_Escape && !held ? [0, 0, 0] : [key, event.get_key_code(), held]);
        return Clutter.EVENT_STOP;
    }

    stop() {
        this._finish([0, 0, 0]);
    }

    _finish(keys) {
        if (!this._actor)
            return;
        if (this._timeout)
            GLib.source_remove(this._timeout);
        global.stage.disconnect(this._click);
        Main.popModal(this._grab);
        this._actor.destroy();
        this._actor = null;
        this._resolve(keys);
    }
}
