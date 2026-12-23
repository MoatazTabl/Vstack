import Meta from 'gi://Meta';
import Shell from 'gi://Shell';

import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';

import {Clipboard} from './clipboard.js';
import {History} from './history.js';
import {Popup} from './popup.js';

export default class VstackExtension extends Extension {
    enable() {
        this._settings = this.getSettings();
        this._history = new History(() => this._popup.refresh());
        this._popup = new Popup(this._history, (item, plain) => {
            this._history.touch(item);
            this._clipboard.paste(item, plain).catch(logError);
        });
        this._clipboard = new Clipboard(`${this.path}/helper.js`, item => this._history.add(item));

        // POPUP lets the same hotkey close the popup while it holds the grab.
        Main.wm.addKeybinding('toggle-popup', this._settings,
            Meta.KeyBindingFlags.IGNORE_AUTOREPEAT,
            Shell.ActionMode.NORMAL | Shell.ActionMode.OVERVIEW | Shell.ActionMode.POPUP,
            () => this._popup.toggle());
    }

    disable() {
        Main.wm.removeKeybinding('toggle-popup');
        this._clipboard.destroy();
        this._popup.destroy();
        this._clipboard = null;
        this._popup = null;
        this._history = null;
        this._settings = null;
    }
}
