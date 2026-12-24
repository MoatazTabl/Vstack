import GLib from 'gi://GLib';

export const TEXT = 'text/plain;charset=utf-8';
export const HTML = 'text/html';
export const RTF = 'text/rtf';
export const MAX_ITEMS = 200;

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
    constructor(onChange) {
        this.items = [];
        this._onChange = onChange;
    }

    add(item) {
        item = this.items.find(old => identical(old, item)) ?? item;
        this._toTop(item);
        this._onChange({type: 'add', id: item.id, item});
    }

    touch(item) {
        this._toTop(item);
        this._onChange({type: 'touch', id: item.id});
    }

    remove(item) {
        this.items = this.items.filter(other => other !== item);
        this._onChange({type: 'remove', id: item.id});
    }

    togglePin(item) {
        item.pinned = !item.pinned;
        this._onChange({type: 'pin', id: item.id, pinned: item.pinned});
    }

    clear() {
        this.items = this.items.filter(item => item.pinned);
        this._onChange({type: 'clear'});
    }

    /** Take over what the daemon has. Items we already know stay the same objects. */
    load(items) {
        const known = new Map(this.items.map(item => [item.id, item]));
        this.items = items.map(item => Object.assign(known.get(item.id) ?? item, {pinned: item.pinned}));
        this._onChange(null);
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
        this.items = [item, ...this.items.filter(other => other !== item)];
        const oldest = this.items.findLastIndex(old => !old.pinned);
        if (this.items.length > MAX_ITEMS && oldest > 0)
            this.items.splice(oldest, 1);
    }
}
