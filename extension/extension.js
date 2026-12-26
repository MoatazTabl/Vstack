import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import Meta from 'gi://Meta';
import Shell from 'gi://Shell';

import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';

import {Clipboard} from './clipboard.js';
import {Daemon} from './daemon.js';
import {History, TEXT, makeItem} from './history.js';
import {Look} from './look.js';
import {Pill} from './pill.js';
import {Popup} from './popup.js';
import {Sequence} from './sequence.js';

export default class VstackExtension extends Extension {
    enable() {
        this._settings = this.getSettings();
        this._look = new Look(this._settings);
        this._history = new History(op => {
            this._popup.refresh();
            if (!op)
                return;
            this._daemon.push(op);
            if (op.type === 'remove')
                this._sequence.keep(item => item.id !== op.id);
            else if (op.type === 'clear')
                this._sequence.keep(item => item.pinned);
        });
        this._sequence = new Sequence(() => this._onSequenceChanged());
        this._pill = new Pill(this._look, () => this._popup.toggle(), () => this._sequence.cancel());  // below the popup
        this._popup = new Popup(this._look, this._history, this._sequence, (item, plain) => this._paste(item, plain).catch(logError),
            query => this._daemon.search(query), item => this._load(item),
            (item, text) => this._pasteEdited(item, text).catch(logError));
        this._daemon = new Daemon(items => this._history.load(items), item => this._history.setPinned(item),
            () => Main.notify('Vstack', 'Some changes could not be saved. Vstack will keep trying.'),
            path => this._onDamaged(path), ids => this._history.expire(ids),
            (certain, guessed) => this._history.setSecrets(certain, guessed),
            () => Main.notify('Vstack', 'This history was made by a newer Vstack. Update Vstack to open it.'));
        this._clipboard = new Clipboard(`${this.path}/helper.js`, (item, source) => this._history.add(item, source),
            number => this._onPasted(number), number => {
                if (this._sequence.isWaiting(number))
                    this._sequence.cancel();
            });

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

    /** The item with its contents, or null after telling the user. */
    async _load(item) {
        if (item.formats)
            return item;
        // Found in the full history: its contents are still in the daemon.
        const loaded = await this._daemon.get(item.id).catch(() => null);
        if (!loaded && this._clipboard)
            Main.notify('Vstack', 'That copy could not be loaded.');
        return loaded;
    }

    async _paste(item, plain) {
        this._sequence.cancel();
        item = await this._load(item);
        if (!item || !this._clipboard)
            return;
        this._history.touch(item);
        await this._clipboard.paste(item, plain);
    }

    /** Paste what the user made of an item, which stays as it was. */
    async _pasteEdited(item, text) {
        if (text === item.text) {
            await this._paste(item, false);
            return;
        }
        this._sequence.cancel();
        this._history.add(makeItem(text, new Map([[TEXT, new GLib.Bytes(new TextEncoder().encode(text))]])));
        const [edited] = this._history.items;
        if (this._history.secrets.get(item.id))
            this._history.mark(edited, true);  // what became of a password is one too
        await this._clipboard.paste(edited, true);
    }

    // Pasting in order

    _onSequenceChanged() {
        const {running, next} = this._sequence;
        this._popup.refresh();
        if (this._sequence.length)
            this._clipboard.prepare();
        if (!running) {
            this._pill.hide();
            return;
        }
        if (!next.item)
            return;  // the last one was pasted
        this._pill.showNext(next, this._history.secrets.has(next.item.id));
        if (this._sequence.needsOffer)
            this._offerNext().catch(logError);
    }

    async _offerNext() {
        const {number, item} = this._sequence.offer();
        const loaded = await this._load(item);
        if (!this._clipboard || !this._sequence.isWaiting(number))
            return;
        if (!loaded) {
            this._sequence.keep(other => other.id !== item.id);
            return;
        }
        this._sequence.complete(loaded);
        const offered = await this._clipboard.offer(loaded, number);
        if (offered || !this._clipboard || !this._sequence.isWaiting(number))
            return;
        this._sequence.cancel();
        Main.notify('Vstack', 'Pasting in order did not work. You can still paste copies one by one.');
    }

    _onPasted(number) {
        const {place, count} = this._sequence.next;
        const item = this._sequence.pasted(number);
        if (!item)
            return;
        this._history.touch(this._history.items.find(({id}) => id === item.id) ?? item);
        if (place < count)
            return;
        this._sequence.cancel();
        this._pill.showDone(count);
    }

    disable() {
        Main.wm.removeKeybinding('toggle-popup');
        this._giveShortcutsBack();
        this._daemon.destroy();
        this._clipboard.destroy();
        this._popup.destroy();
        this._pill.destroy();
        this._look.destroy();
        this._daemon = null;
        this._clipboard = null;
        this._popup = null;
        this._pill = null;
        this._look = null;
        this._sequence = null;
        this._history = null;
        this._settings = null;
    }
}
