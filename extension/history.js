export const TEXT = 'text/plain;charset=utf-8';
export const HTML = 'text/html';
export const RTF = 'text/rtf';
const MAX_ITEMS = 200;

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

/**
 * One copy. `formats` maps MIME types to GLib.Bytes, exactly as the app offered them.
 * `text` is for display, search and plain paste.
 */
export const makeItem = (text, formats) => ({
    kind: 'text',
    text,
    formats,
    rich: formats.has(HTML) || formats.has(RTF),
    pinned: false,
});

const identical = (a, b) => a.formats.size === b.formats.size &&
    [...a.formats].every(([mime, bytes]) => b.formats.get(mime)?.equal(bytes));

/** Newest first. Calls onChange after every change. */
export class History {
    constructor(onChange) {
        this.items = [];
        this._onChange = onChange;
    }

    add(item) {
        this._toTop(this.items.find(old => identical(old, item)) ?? item);
        const oldest = this.items.findLastIndex(old => !old.pinned);
        if (this.items.length > MAX_ITEMS && oldest > 0)
            this.items.splice(oldest, 1);
        this._onChange();
    }

    touch(item) {
        this._toTop(item);
        this._onChange();
    }

    remove(item) {
        this.items = this.items.filter(other => other !== item);
        this._onChange();
    }

    togglePin(item) {
        item.pinned = !item.pinned;
        this._onChange();
    }

    clear() {
        this.items = this.items.filter(item => item.pinned);
        this._onChange();
    }

    _toTop(item) {
        this.items = [item, ...this.items.filter(other => other !== item)];
    }
}
