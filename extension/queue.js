// Changes on their way to the daemon, in order. While it is down they wait here.
const MAX_OPS = 1000;

/** Changes that must survive a logout, or removed items would come back. They hold no clipboard contents. */
export const lasting = op => ['remove', 'pin', 'clear'].includes(op.type);

export class Queue {
    /** @param {object[]} ops still waiting: {type: 'add', id, item}, {type: 'pin', id, pinned}, ... */
    constructor(ops) {
        this.ops = ops;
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
     * Send everything, oldest first. Stops at the first error, and the rest waits for the next flush.
     *
     * @param {Function} send throws if the daemon can't be reached
     */
    flush(send) {
        this._flushing ??= this._flush(send).finally(() => (this._flushing = null));
        return this._flushing;
    }

    async _flush(send) {
        while (this.ops.length) {
            const [op] = this.ops;
            await send(op);
            this._drop(other => other === op);  // it may have been dropped meanwhile
        }
    }

    _drop(test) {
        // In place: the array outlives this queue when the screen locks.
        for (let i = this.ops.length - 1; i >= 0; i--) {
            if (test(this.ops[i]))
                this.ops.splice(i, 1);
        }
    }
}
