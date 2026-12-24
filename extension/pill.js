import Clutter from 'gi://Clutter';
import GLib from 'gi://GLib';
import Pango from 'gi://Pango';
import St from 'gi://St';

import * as Main from 'resource:///org/gnome/shell/ui/main.js';

import {HIDDEN} from './history.js';

const DONE_MS = 1200;
const GAP = 8;  // from the top bar
const TEXT_CHARS = 100;

/** Shows what the next paste gives, at the top of the screen. Never takes the focus. */
export class Pill {
    constructor(onClick, onCancel) {
        this.actor = new St.BoxLayout({style_class: 'vstack-pill', reactive: true, visible: false});
        const label = (styleClass, props) => new St.Label({style_class: styleClass, y_align: Clutter.ActorAlign.CENTER, ...props});
        this._title = label('vstack-pill-title', {text: 'Next to paste'});
        this._text = label('vstack-pill-text', {x_expand: true});
        this._text.clutter_text.ellipsize = Pango.EllipsizeMode.END;
        this._count = label('vstack-pill-count');

        const lines = new St.BoxLayout({
            orientation: Clutter.Orientation.VERTICAL,
            x_expand: true,
            y_align: Clutter.ActorAlign.CENTER,
        });
        lines.add_child(this._title);
        lines.add_child(this._text);
        const content = new St.BoxLayout({style_class: 'vstack-pill-content', x_expand: true});
        content.add_child(new St.Widget({style_class: 'vstack-pill-bar', y_align: Clutter.ActorAlign.CENTER}));
        content.add_child(lines);
        content.add_child(this._count);

        this._button = new St.Button({child: content, can_focus: false, x_expand: true});
        this._button.connect('clicked', () => onClick());
        this._cancel = new St.Button({
            style_class: 'vstack-action',
            icon_name: 'window-close-symbolic',
            accessible_name: 'Stop pasting in order',
            can_focus: false,
            y_align: Clutter.ActorAlign.CENTER,
        });
        this._cancel.connect('clicked', () => onCancel());
        this.actor.add_child(this._button);
        this.actor.add_child(this._cancel);
        Main.uiGroup.add_child(this.actor);

        this._settings = St.Settings.get();
        this._settings.connectObject('notify::color-scheme', () => this._syncStyle(), this.actor);
        this._syncStyle();
    }

    destroy() {
        this._stopTimer();
        this._settings.disconnectObject(this.actor);
        this.actor.destroy();
    }

    showNext({item, place, count}, secret) {
        const text = secret ? HIDDEN : item.text.slice(0, TEXT_CHARS * 4).trim().replace(/\s+/g, ' ').slice(0, TEXT_CHARS).toWellFormed();
        this._show('Next to paste', text, `${place} of ${count}`);
    }

    showDone(count) {
        this._show(null, count === 1 ? 'Pasted' : `All ${count} pasted`, null);
        this._timerId = GLib.timeout_add(GLib.PRIORITY_DEFAULT, DONE_MS, () => {
            this._timerId = 0;
            this.actor.hide();
            return GLib.SOURCE_REMOVE;
        });
    }

    hide() {
        this._stopTimer();
        this.actor.hide();
    }

    _show(title, text, count) {
        this._stopTimer();
        this._title.visible = this._count.visible = this._cancel.visible = title !== null;
        this._button.reactive = title !== null;
        this._text.text = text;
        this._count.text = count ?? '';
        this._button.accessible_name = [title, text, count].filter(part => part).join(', ');
        this.actor.show();

        const area = Main.layoutManager.getWorkAreaForMonitor(Main.layoutManager.currentMonitor.index);
        const [, width] = this.actor.get_preferred_width(-1);
        const gap = GAP * St.ThemeContext.get_for_stage(global.stage).scale_factor;
        this.actor.set_position(Math.round(area.x + (area.width - width) / 2), area.y + gap);
    }

    _stopTimer() {
        if (this._timerId)
            GLib.source_remove(this._timerId);
        this._timerId = 0;
    }

    _syncStyle() {
        if (this._settings.color_scheme === St.SystemColorScheme.PREFER_DARK)
            this.actor.remove_style_class_name('light');
        else
            this.actor.add_style_class_name('light');
    }
}
