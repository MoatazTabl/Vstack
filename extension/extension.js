import Meta from 'gi://Meta';
import Shell from 'gi://Shell';

import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';

import {fakeItems} from './fakeItems.js';
import {Popup} from './popup.js';

export default class VstackExtension extends Extension {
    enable() {
        this._settings = this.getSettings();
        this._popup = new Popup();
        this._popup.setItems(fakeItems());

        // POPUP lets the same hotkey close the popup while it holds the grab.
        Main.wm.addKeybinding('toggle-popup', this._settings,
            Meta.KeyBindingFlags.IGNORE_AUTOREPEAT,
            Shell.ActionMode.NORMAL | Shell.ActionMode.OVERVIEW | Shell.ActionMode.POPUP,
            () => this._popup.toggle());
    }

    disable() {
        Main.wm.removeKeybinding('toggle-popup');
        this._popup.destroy();
        this._popup = null;
        this._settings = null;
    }
}
