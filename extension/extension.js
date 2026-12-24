import Gio from 'gi://Gio';
import Meta from 'gi://Meta';
import Shell from 'gi://Shell';

import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';

import {Clipboard} from './clipboard.js';
import {Daemon} from './daemon.js';
import {History} from './history.js';
import {Popup} from './popup.js';

export default class VstackExtension extends Extension {
    enable() {
        this._settings = this.getSettings();
        this._history = new History(op => {
            this._popup.refresh();
            if (op)
                this._daemon.push(op);
        });
        this._popup = new Popup(this._history, (item, plain) => this._paste(item, plain).catch(logError),
            query => this._daemon.search(query));
        this._daemon = new Daemon(items => this._history.load(items), item => this._history.setPinned(item),
            () => Main.notify('Vstack', 'Some changes could not be saved. Vstack will keep trying.'),
            path => this._onDamaged(path), ids => this._history.expire(ids));
        this._clipboard = new Clipboard(`${this.path}/helper.js`, item => this._history.add(item));

        this._takeShortcuts();
        // POPUP lets the same hotkey close or move the popup while it holds the grab.
        Main.wm.addKeybinding('toggle-popup', this._settings,
            Meta.KeyBindingFlags.IGNORE_AUTOREPEAT,
            Shell.ActionMode.NORMAL | Shell.ActionMode.OVERVIEW | Shell.ActionMode.POPUP,
            () => this._popup.toggle());
    }

    /** GNOME's message list opens with Super+V too. It keeps its other shortcut, Super+M. */
    _takeShortcuts() {
        const shell = new Gio.Settings({schema_id: 'org.gnome.shell.keybindings'});
        const ours = this._settings.get_strv('toggle-popup').map(key => key.toLowerCase());
        const theirs = shell.get_strv('toggle-message-tray');
        const taken = theirs.filter(key => ours.includes(key.toLowerCase()));
        if (!taken.length)
            return;
        this._settings.set_strv('taken-shortcuts', taken);
        shell.set_strv('toggle-message-tray', theirs.filter(key => !taken.includes(key)));
    }

    _giveShortcutsBack() {
        const taken = this._settings.get_strv('taken-shortcuts');
        if (!taken.length)
            return;
        const shell = new Gio.Settings({schema_id: 'org.gnome.shell.keybindings'});
        const theirs = shell.get_strv('toggle-message-tray');
        shell.set_strv('toggle-message-tray', [...taken.filter(key => !theirs.includes(key)), ...theirs]);
        this._settings.reset('taken-shortcuts');
    }

    _onDamaged(path) {
        Main.notify('Vstack', `The history file was damaged, so Vstack started a new one. The old file is kept: ${path}`);
        // The new file is empty, but the latest copies are still here.
        for (const item of this._history.items.toReversed())
            this._daemon.push({type: 'add', id: item.id, item});
    }

    async _paste(item, plain) {
        if (!item.formats) {
            // Found in the full history: its contents are still in the daemon.
            item = await this._daemon.get(item.id).catch(() => null);
            if (!this._clipboard)
                return;
            if (!item) {
                Main.notify('Vstack', 'That copy could not be loaded.');
                return;
            }
        }
        this._history.touch(item);
        await this._clipboard.paste(item, plain);
    }

    disable() {
        Main.wm.removeKeybinding('toggle-popup');
        this._giveShortcutsBack();
        this._daemon.destroy();
        this._clipboard.destroy();
        this._popup.destroy();
        this._daemon = null;
        this._clipboard = null;
        this._popup = null;
        this._history = null;
        this._settings = null;
    }
}
