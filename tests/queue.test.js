// Run: gjs -m tests/queue.test.js
import {Queue, Rejected} from '../extension/queue.js';

const check = (ok, message) => {
    if (!ok)
        throw new Error(message);
};
const add = (id, pinned = false) => ({type: 'add', id, item: {pinned}});
const names = ops => ops.map(({type, id}) => `${type} ${id ?? ''}`.trim()).join();

const queue = new Queue([]);
let sent = [];
let up = false;
const send = async op => {
    if (!up)
        throw new Error('down');
    sent.push(op);
};
const flush = () => queue.flush(send).catch(() => {});

[add('a'), add('b', true), {type: 'touch', id: 'a'}, {type: 'pin', id: 'a', pinned: true}].forEach(op => queue.push(op));
await flush();
check(queue.ops.length === 4 && !sent.length, 'waits while the daemon is down');
queue.push({type: 'remove', id: 'a'});
check(names(queue.ops) === 'add b,remove a', `a removed item is never sent: ${names(queue.ops)}`);
queue.push(add('c'));
queue.push({type: 'clear'});
queue.push(add('d'));
up = true;
await flush();
check(names(sent) === 'add b,remove a,clear,add d' && !queue.ops.length, `replays in order: ${names(sent)}`);

sent = [];
queue.push(add('e'));
const flushing = flush();
queue.push({type: 'remove', id: 'e'});  // while its add is on the way
await Promise.all([flushing, flush()]);
check(names(sent) === 'add e,remove e', `removal still follows: ${names(sent)}`);

queue.push({type: 'remove', id: 'x'});
for (let i = 0; i < 2000; i++)
    queue.push(add(`n${i}`));
check(queue.ops.length === 1000 && queue.ops[0].id === 'x', 'the limit drops old copies, never removals');

// Changes the daemon rejects while it is running
let time = 0;
let bad = [];
const picky = new Queue([], () => time);
const flushPicky = async () => {
    sent = [];
    await picky.flush(async op => {
        if (bad.includes(names([op])))
            throw new Rejected('no');
        sent.push(op);
    });
};
const expect = (wantSent, wantWaiting, message) => check(names(sent) === wantSent && names(picky.ops) === wantWaiting,
    `${message}: sent ${names(sent)}, waiting ${names(picky.ops)}`);

bad = ['add a'];
[add('a'), {type: 'touch', id: 'a'}, add('b'), {type: 'remove', id: 'x'}].forEach(op => picky.push(op));
await flushPicky();
expect('add b,remove x', 'add a,touch a', 'a rejected change only holds up its own item');
bad = [];
picky.push(add('c'));
await flushPicky();
expect('add c', 'add a,touch a', 'a rejected change is not retried at once');
time += 60 * 1000;
await flushPicky();
expect('add a,touch a', '', 'it is retried after a minute, in order');

bad = ['clear'];
[{type: 'clear'}, add('d')].forEach(op => picky.push(op));
await flushPicky();
expect('', 'clear,add d', 'nothing overtakes a rejected clear, or it would delete newer copies');
bad = [];
picky.retry();
await flushPicky();
expect('clear,add d', '', 'retry() does not wait');

bad = ['pin e'];
[{type: 'pin', id: 'e', pinned: true}, {type: 'clear'}].forEach(op => picky.push(op));
await flushPicky();
expect('', 'pin e,clear', 'a clear waits for pins, or it would delete pinned copies');

const waitingFor = ops => new Queue(ops).apply(['p', 'q', 'r'].map(id => ({id, pinned: id === 'r'})))
    .map(({id, pinned}) => id + (pinned ? '*' : '')).join();
const newer = {type: 'add', id: 'n', item: {id: 'n', pinned: false}};
check(waitingFor([]) === 'p,q,r*', 'nothing waiting, nothing changed');
check(waitingFor([newer, {type: 'remove', id: 'p'}]) === 'n,q,r*', 'unsaved copies are shown, removed ones are not');
check(waitingFor([{type: 'pin', id: 'q', pinned: true}, {type: 'clear'}, newer]) === 'n,q*,r*', 'pins and clears are applied in order');
check(waitingFor([{type: 'touch', id: 'q'}, {type: 'touch', id: 'gone'}]) === 'q,p,r*', 'used copies move up');

// Undo
check(waitingFor([{type: 'remove', id: 'q'}, {type: 'restore', id: 'q'}]) === 'p,q,r*', 'an undone removal changes nothing');
check(waitingFor([{type: 'clear'}, newer, {type: 'unclear'}]) === 'n,p,q,r*', 'nor does an undone clear');
const unsaved = new Queue([], () => time);
[add('u'), {type: 'touch', id: 'u'}, {type: 'remove', id: 'u'}, {type: 'restore', id: 'u'}].forEach(op => unsaved.push(op));
check(names(unsaved.ops) === 'remove u,restore u,add u,touch u', `an unsaved copy is saved after all: ${names(unsaved.ops)}`);
unsaved.push({type: 'clear'});
check(names(unsaved.ops) === 'remove u,restore u,touch u,clear', 'cleared');
unsaved.push({type: 'unclear'});
check(names(unsaved.ops.slice(-2)) === 'unclear,add u', 'all of them after an undone clear');
unsaved.push({type: 'remove', id: 'u'});
time += 11 * 1000;
unsaved.push({type: 'restore', id: 'u'});
check(!names(unsaved.ops).includes('add'), 'too late');
bad = ['restore e'];
[{type: 'restore', id: 'e'}, {type: 'clear'}].forEach(op => picky.push(op));
await flushPicky();
check(names(picky.ops).endsWith('restore e,clear'), 'a clear waits for an undo, or the item would survive it');
print('queue: ok');
