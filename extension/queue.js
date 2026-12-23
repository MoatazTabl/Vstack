// Changes on their way to the daemon, in order. While it is down they wait here.
const MAX_OPS = 1000;
const RETRY_MS = 60 * 1000;

/** Changes that must survive a logout, or removed items would come back. They hold no clipboard contents. */
export const lasting = op => ['remove', 'pin', 'clear'].includes(op.type);

/** The daemon is running but can't apply this change. Others may still work. */
export class Rejected extends Error {}

/** Whether `later` would do something else if it overtook `earlier`. */
const blocks = (earlier, later) => earlier.type === 'clear' || earlier.id === later.id ||
    (later.type === 'clear' && earlier.type === 'pin');

export class Queue {
    /**
     * @param {object[]} ops still waiting: {type: 'add', id, item}, {type: 'pin', id, pinned}, ...
     * @param {Function} now the time in ms
     */
    constructor(ops, now = Date.now) {
        this.ops = ops;
        this._now = now;
        this.retry();
    }

    /** Try rejected changes again on the next flush, instead of a minute after they were rejected. */
    retry() {
        this._rejectedAt = new WeakMap();
    }

    push(op) {
        if (op.type === 'remove')
            this._drop(other => other.id === op.id);
        else if (op.type === 'clear')
            this._drop(other => other.type === 'add' && !other.item.pinned);
        this.ops.push(op);
        if (this.ops.length > MAX_OPS) {
            const oldest = this.ops.findIndex(other => !lasting(other));
            this.ops.splice(Math.max(oldest, 0), 1);
        }
    }

    /**
     * Send everything, oldest first. A rejected change is set aside for a while, with the later ones
     * that depend on it. Any other error stops the flush, and the rest waits for the next one.
     *
     * @param {Function} send throws Rejected, or anything else if the daemon can't be reached
     */
    flush(send) {
        this._flushing ??= this._flush(send).finally(() => (this._flushing = null));
        return this._flushing;
    }

    async _flush(send) {
        for (let op; (op = this.ops.find((other, i) => this._ready(other, i)));) {
            try {
                await send(op);
                this._drop(other => other === op);  // it may have been dropped meanwhile
            } catch (error) {
                if (!(error instanceof Rejected))
                    throw error;
                this._rejectedAt.set(op, this._now());
            }
        }
    }

    _ready(op, index) {
        return this._now() - (this._rejectedAt.get(op) ?? -Infinity) >= RETRY_MS &&
            !this.ops.slice(0, index).some(earlier => blocks(earlier, op));
    }

    /** What the daemon's items, newest first, will be once it has the waiting changes too. */
    apply(items) {
        for (const op of this.ops) {
            const item = op.item ?? items.find(({id}) => id === op.id);
            if (op.type === 'clear')
                items = items.filter(({pinned}) => pinned);
            else if (op.type === 'pin' && item)
                item.pinned = op.pinned;
            else if (op.type !== 'pin')
                items = items.filter(({id}) => id !== op.id);
            if (['add', 'touch'].includes(op.type) && item)
                items = [item, ...items];
        }
        return items;
    }

    _drop(test) {
        // In place: the array outlives this queue when the screen locks.
        for (let i = this.ops.length - 1; i >= 0; i--) {
            if (test(this.ops[i]))
                this.ops.splice(i, 1);
        }
    }
}
