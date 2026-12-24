// Run: gjs -m tests/sequence.test.js
import {Sequence, isPaste} from '../extension/sequence.js';

const check = (ok, message) => {
    if (!ok)
        throw new Error(message);
};
let changes = 0;
const make = ids => {
    const sequence = new Sequence(() => changes++);
    ids.split(' ').forEach(id => sequence.toggle({id}));
    return sequence;
};
const places = (sequence, ids) => ids.split(' ').map(id => sequence.place(id)).join();

// One after another.
let order = make('a b c');
check(changes === 3 && order.length === 3 && !order.running && !order.needsOffer, 'nothing is offered before the start');
order.start();
check(order.running && order.needsOffer, 'the start asks for the first offer');
const first = order.offer();
check(first.item.id === 'a' && !order.needsOffer && order.isWaiting(first.number), 'the first one waits');
check(order.pasted(first.number).id === 'a' && order.needsOffer, 'the next one follows');
check(order.pasted(first.number) === null, 'one paste reads several formats');
const second = order.offer();
check(order.pasted(first.number) === null && !order.isWaiting(first.number), 'old news');
check(order.next.item.id === 'b' && order.next.place === 2 && order.next.count === 3, '2 of 3');

// Adding while it runs.
order.toggle({id: 'd'});
check(places(order, 'a b c d') === '0,2,3,4' && !order.needsOffer, 'added at the end');
order.pasted(second.number);
for (const id of ['c', 'd'])
    check(order.pasted(order.offer().number).id === id, `${id} follows`);
check(order.next.item === null && order.length === 0 && order.running && !order.needsOffer, 'all pasted');
order.cancel();
check(!order.running && order.next.count === 0, 'over');
const before = changes;
order.cancel();
order.start();
check(changes === before && !order.running, 'nothing to stop or start');

// Taking out.
order = make('a b c a');
check(places(order, 'a b c') === '0,1,2', 'adding twice takes it out');
order.start();
const {number} = order.offer();
order.keep(({id}) => id !== 'c');
check(order.isWaiting(number) && !order.needsOffer, 'taking out a later one leaves the offer');
order.toggle({id: 'e'});
order.keep(({id}) => id !== 'b');
check(order.needsOffer && order.offer().number > number && !order.isWaiting(number), 'without the first one, the next is offered');
order.keep(() => false);
check(!order.running && order.pasted(number + 1) === null, 'nothing left ends it');
order.toggle({id: 'z'});
check(order.place('z') === 1, 'starts from 1 again');
order.start();
check(order.offer().number > number + 1, 'numbers only grow');

// Contents from the full history.
order.complete({id: 'z', text: 'full'});
check(order.next.item.text === 'full' && !order.needsOffer, 'contents arrive later');

check(!isPaste(0) && !isPaste(99) && isPaste(100) && !isPaste(-Infinity), 'reading at once is not a paste');
print('sequence: ok');
