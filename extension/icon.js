// The icon in the top bar, with the same menu as the one in the system tray of KDE.
import GLib from 'gi://GLib';
import St from 'gi://St';

import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import * as PanelMenu from 'resource:///org/gnome/shell/ui/panelMenu.js';
import * as PopupMenu from 'resource:///org/gnome/shell/ui/popupMenu.js';

const APP = 'io.github.MoatazTabl.Vstack';

export class Icon {
    /** @param {Function} onPicked called with what was picked, and a token that lets a window come to the front */
    constructor(onPicked) {
        this._button = new PanelMenu.Button(0.5, 'Vstack');
        this._image = new St.Icon({icon_name: `${APP}-symbolic`, style_class: 'system-status-icon'});
        this._button.add_child(this._image);
        const {menu} = this._button;
        this._words = {};
        this._labels = [];  // each with its text in English
        const add = (label, what, to = menu) => {
            const item = to.addAction(label, () => onPicked(what, Icon.token()));
            item.what = what;
            this._labels.push([item.label, label]);
            return item;
        };
        add('Open Vstack', 'open');
        add('Open Toolbelt', 'home');
        add('Open shelf', 'shelf');
        menu.addMenuItem(new PopupMenu.PopupSeparatorMenuItem());
        this._pause = add('Pause for 10 minutes', 'pause');
        this._keep = add('Keep paused', 'keep');
        this._resume = add('Resume', 'resume');
        const clear = new PopupMenu.PopupSubMenuMenuItem('Clear all');
        this._labels.push([clear.label, 'Clear all']);
        add('Delete everything that isn\'t pinned', 'clear', clear.menu);
        menu.addMenuItem(clear);
        menu.addMenuItem(new PopupMenu.PopupSeparatorMenuItem());
        add('Settings…', 'settings');
        this.showPause(-1);
        Main.panel.addToStatusArea(APP, this._button);
    }

    destroy() {
        this._forget();
        this._button.destroy();
        this._button = null;
    }

    _forget() {
        if (this._ends)
            GLib.source_remove(this._ends);
        this._ends = 0;
    }

    /** @param {Object<string, string>} words the texts in the language of the user, by those in English */
    showWords(words) {
        this._words = words;
        for (const [label, text] of this._labels)
            label.text = words[text] ?? text;
        this._nameButton();
    }

    _nameButton() {
        const paused = 'Paused, not saving copies';
        this._button.accessible_name = this._isPaused ? `Vstack: ${this._words[paused] ?? paused}` : 'Vstack';
    }

    /** @param {number} pause how many seconds are left, 0 until the user resumes, below 0 if copies are saved */
    showPause(pause) {
        this._forget();
        const isPaused = pause >= 0;
        this._image.icon_name = isPaused ? `${APP}-paused-symbolic` : `${APP}-symbolic`;
        this._isPaused = isPaused;
        this._nameButton();
        this._pause.visible = !isPaused;
        this._keep.visible = pause > 0;
        this._resume.visible = isPaused;
        if (pause > 0) {
            this._ends = GLib.timeout_add_seconds(GLib.PRIORITY_DEFAULT, pause, () => {
                this._ends = 0;
                this.showPause(-1);
                return GLib.SOURCE_REMOVE;
            });
        }
    }

    /** Lets another program come to the front. */
    static token() {
        // Without a time, a window that is open already would stay where it is.
        return global.create_app_launch_context(global.display.get_current_time_roundtrip(), -1)
            .get_startup_notify_id(null, []) ?? '';
    }
}
