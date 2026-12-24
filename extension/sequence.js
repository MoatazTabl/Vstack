// Several copies that are pasted one after another, for example to fill in a form.
// The KDE program follows the same rules.

// Programs that watch the clipboard read a new offer at once. Nobody pastes that fast.
export const TOO_FAST_MS = 100;
// One paste may read several formats, or the same one twice. Wait for that before the next offer.
export const REST_MS = 150;

/** Whether reading an offer this long after it was made is a paste. */
export const isPaste = ms => ms >= TOO_FAST_MS;

/** Calls onChange after every change. */
export class Sequence {
    constructor(onChange) {
        this._onChange = onChange;
        this._offers = 0;  // only grows, so late news about an earlier offer can be told apart
        this._reset();
    }

    _reset() {
        this._left = [];
        this._pasted = 0;
        this._offer = null;  // what waits on the clipboard: {number, id}
        this.running = false;
    }

    get length() {
        return this._left.length;
    }

    /** The place of an item, from 1, or 0 if it isn't in there. */
    place(id) {
        const index = this._left.findIndex(item => item.id === id);
        return index < 0 ? 0 : this._pasted + index + 1;
    }

    /** The next one, its place, and how many there are with those that were pasted. */
    get next() {
        return {item: this._left[0] ?? null, place: this._pasted + 1, count: this._pasted + this._left.length};
    }

    /** Add an item at the end, or take it out. */
    toggle(item) {
        if (this.place(item.id)) {
            this.keep(other => other.id !== item.id);
        } else {
            this._left.push(item);
            this._onChange();
        }
    }

    /** Keep only some items. Nothing left ends it. */
    keep(test) {
        const left = this._left.filter(test);
        if (left.length === this._left.length)
            return;
        this._left = left;
        if (!left.length)
            this._reset();
        this._onChange();
    }

    /** The contents of an item from the full history arrived. */
    complete(item) {
        this._left = this._left.map(other => other.id === item.id ? item : other);
    }

    start() {
        if (!this._left.length)
            return;
        this.running = true;
        this._onChange();
    }

    /** Whether the next item still has to be put on the clipboard. */
    get needsOffer() {
        return this.running && this._left.length > 0 && this._offer?.id !== this._left[0].id;
    }

    /** Take the next item to put on the clipboard, with a number for that offer. */
    offer() {
        const [item] = this._left;
        this._offer = {number: ++this._offers, id: item.id};
        return {number: this._offers, item};
    }

    isWaiting(number) {
        return this._offer?.number === number;
    }

    /**
     * The offer with this number was pasted. Returns its item, or null if that is old news.
     * After the last one, `next.item` is null until cancel().
     */
    pasted(number) {
        if (!this.isWaiting(number))
            return null;
        this._offer = null;
        this._pasted++;
        const item = this._left.shift();
        this._onChange();
        return item;
    }

    cancel() {
        if (!this._left.length && !this.running)
            return;
        this._reset();
        this._onChange();
    }
}
