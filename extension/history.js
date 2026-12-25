import GLib from 'gi://GLib';

import {UNDO_MS} from './queue.js';

export const TEXT = 'text/plain;charset=utf-8';
export const HTML = 'text/html';
export const RTF = 'text/rtf';
export const MAX_ITEMS = 200;
export const HIDDEN = '•'.repeat(12);  // instead of a password or key

/** Readable text for a copy that came with HTML only. */
export function htmlToText(html) {
    const entities = {amp: '&', lt: '<', gt: '>', quot: '"', apos: "'", nbsp: '\u00a0'};
    return html
        .replace(/<!--[\s\S]*?-->|<(style|script|head)\b[\s\S]*?<\/\1>/gi, '')
        .replace(/<br\b[^>]*>|<\/(p|div|li|tr|h[1-6]|pre)>/gi, '\n')
        .replace(/<[^>]*>/g, '')
        .replace(/&(?:#(\d+)|#x([\da-f]+)|(\w+));/gi, (all, dec, hex, name) => {
            const code = dec ? parseInt(dec) : parseInt(hex, 16);
            if (name)
                return entities[name] ?? all;
            return code <= 0x10ffff ? String.fromCodePoint(code) : all;
        })
        .replace(/\n$/, '');
}

export const isRich = mimes => mimes.includes(HTML) || mimes.includes(RTF);

/**
 * One copy. `formats` maps MIME types to GLib.Bytes, exactly as the app offered them.
 * `text` is for display, search and plain paste.
 */
export const makeItem = (text, formats) => ({
    id: GLib.uuid_string_random(),
    kind: 'text',
    text,
    formats,
    rich: isRich([...formats.keys()]),
    pinned: false,
});

const identical = (a, b) => a.formats.size === b.formats.size &&
    [...a.formats].every(([mime, bytes]) => b.formats.get(mime)?.equal(bytes));

/**
 * The latest items, newest first. Calls onChange after every change, with what the daemon has to
 * do to its full history, or null if the change came from there.
 */
export class History {
    constructor(onChange, now = Date.now) {
        this.items = [];
        /** What shouldn't be shown: the ids of passwords and keys, and whether that is certain. Then it is deleted soon. */
        this.secrets = new Map();
        this._onChange = onChange;
        this._now = now;
        this._removals = [];
    }

    /** `source` is the ids of the app it comes from, if that matters. */
    add(item, source = '') {
        item = this.items.find(old => identical(old, item)) ?? item;
        this._toTop(item);
        this._onChange({type: 'add', id: item.id, item});
        if (source)
            this._onChange({type: 'source', id: item.id, source});
    }

    /** It was pasted. */
    touch(item) {
        this._toTop(item);
        this._onChange({type: 'touch', id: item.id, at: Math.floor(Date.now() / 1000)});
    }

    remove(item) {
        this._keep(other => other !== item, {type: 'restore', id: item.id});
        this._onChange({type: 'remove', id: item.id});
    }

    togglePin(item) {
        item.pinned = !item.pinned;
        this._onChange({type: 'pin', id: item.id, pinned: item.pinned});
    }

    clear() {
        this._keep(item => item.pinned, {type: 'unclear'});
        this._onChange({type: 'clear'});
    }

    /** Bring back what was removed last, if that was only seconds ago. Returns whether it was. */
    undo() {
        this._forgetRemovals();
        const removal = this._removals.pop();
        if (!removal)
            return false;
        const {before, gone, op} = removal;
        const added = this.items.filter(item => !before.includes(item));
        // If the same was copied again meanwhile, they become one, at the later place. The daemon does the same.
        const twice = new Map();
        for (const old of gone) {
            const again = this.items.find(item => identical(item, old));
            if (again) {
                old.pinned ||= again.pinned;
                twice.set(again, old);
            }
        }
        const merged = new Set(twice.values());
        this.items = [...added, ...before.filter(item => this.items.includes(item) || (gone.has(item) && !merged.has(item)))]
            .map(item => twice.get(item) ?? item);
        this._onChange(op);
        for (const [again, old] of twice) {
            // It may still wait, and would stay in the history if the old one is removed again.
            this._onChange({type: 'remove', id: again.id});
            if (old.pinned)
                this._onChange({type: 'pin', id: old.id, pinned: true});
        }
        return true;
    }

    /** Keep only some items, and remember the others for a while, with the change that undoes it. */
    _keep(test, op) {
        this._forgetRemovals();
        const before = this.items;
        this.items = before.filter(test);
        const gone = new Set(before.filter(item => !test(item)));
        this._removals.push({before, gone, op, time: this._now()});
    }

    _forgetRemovals() {
        this._removals = this._removals.filter(({time}) => this._now() - time <= UNDO_MS);
    }

    /** Take over what the daemon has. Items we already know stay the same objects. */
    load(items) {
        const known = new Map(this.items.map(item => [item.id, item]));
        this.items = items.map(item => Object.assign(known.get(item.id) ?? item, {pinned: item.pinned}));
        this._onChange(null);
    }

    /** The daemon knows which items these are. */
    setSecrets(certain, guessed) {
        const secrets = new Map([...guessed.map(id => [id, false]), ...certain.map(id => [id, true])]);
        if (secrets.size === this.secrets.size && [...secrets].every(([id, sure]) => this.secrets.get(id) === sure))
            return;
        this.secrets = secrets;
        this._onChange(null);
    }

    /** The user says whether an item is a password or key. */
    mark(item, secret) {
        if (secret)
            this.secrets.set(item.id, true);
        else
            this.secrets.delete(item.id);
        this._onChange({type: 'secret', id: item.id, secret});
    }

    /** The daemon removed these. One that is pinned by now is kept here, and can still be pasted. */
    expire(ids) {
        const gone = new Set(ids);
        this.items = this.items.filter(item => item.pinned || !gone.has(item.id));
        this._onChange(null);
    }

    /** The daemon knew this item and it was pinned. */
    setPinned(item) {
        item.pinned = true;
        this._onChange(null);
    }

    _toTop(item) {
        this._forgetRemovals();
        this.items = [item, ...this.items.filter(other => other !== item)];
        const oldest = this.items.findLastIndex(old => !old.pinned);
        if (this.items.length > MAX_ITEMS && oldest > 0)
            this.items.splice(oldest, 1);
    }
}
