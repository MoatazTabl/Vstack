// Run: gjs -m tests/history.test.js
import GLib from 'gi://GLib';
import {HTML, TEXT, History, htmlToText, makeItem} from '../extension/history.js';

const check = (ok, message) => {
    if (!ok)
        throw new Error(message);
};
const item = (text, html) => {
    const bytes = value => new GLib.Bytes(new TextEncoder().encode(value));
    return makeItem(text, new Map(html ? [[TEXT, bytes(text)], [HTML, bytes(html)]] : [[TEXT, bytes(text)]]));
};
let changes = 0;
const history = new History(() => changes++);
const order = () => history.items.map(({text}) => text).join();

['a', 'b', 'c', 'a'].forEach(text => history.add(item(text)));
check(order() === 'a,c,b', `a repeated copy moves to the top: ${order()}`);
history.add(item('a', '<b>a</b>'));
check(order() === 'a,a,c,b' && history.items[0].rich, 'same text with other formatting is a new item');
history.add(item('a '));
check(history.items.length === 5, 'a trailing space makes a different item');

const b = history.items.at(-1);
history.togglePin(b);
history.add(item('b'));
check(history.items[0] === b && b.pinned, 'a repeated copy keeps its pin');
for (let i = 0; i < 300; i++)
    history.add(item(`n${i}`));
check(history.items.length === 200 && history.items.includes(b), 'limit removes old items, never pinned ones');
history.touch(b);
check(history.items[0] === b, 'touch moves to the top');
history.remove(history.items[1]);
check(history.items.length === 199, 'remove');
history.clear();
check(order() === 'b' && changes > 300, 'clear keeps pinned');

check(htmlToText('<style>x{}</style><p>a &lt;b&gt;&#39;</p><div>  c<br>d&#x41;</div>') === "a <b>'\n  c\ndA", 'html to text');
check(htmlToText('&#99999999;') === '&#99999999;', 'bad entity is left alone');
print('history: ok');
