// Run: gjs -m tests/position.test.js
import {placePopup} from '../extension/position.js';

const size = {width: 360, height: 420};
const gap = 12;
const areas = [
    {x: 0, y: 32, width: 1920, height: 1048},
    {x: 1920, y: 0, width: 1920, height: 1080},
    {x: -1536, y: -100, width: 1536, height: 864},
    {x: 0, y: 0, width: 600, height: 1000},  // too narrow for left or right
];
const check = (ok, message) => {
    if (!ok)
        throw new Error(message);
};

for (const area of areas) {
    for (let px = area.x; px <= area.x + area.width; px += 10) {
        for (let py = area.y; py <= area.y + area.height; py += 10) {
            const {x, y} = placePopup({x: px, y: py}, size, area, gap);
            const where = `pointer ${px},${py} popup ${x},${y}`;
            check(x >= area.x && y >= area.y &&
                x + size.width <= area.x + area.width &&
                y + size.height <= area.y + area.height, `outside work area: ${where}`);
            check(px < x || px >= x + size.width || py < y || py >= y + size.height,
                `under pointer: ${where}`);
        }
    }
}

const at = (x, y) => JSON.stringify(placePopup({x, y}, size, areas[0], gap));
check(at(500, 300) === '{"x":512,"y":300}', 'opens right of the pointer');
check(at(1900, 300) === '{"x":1528,"y":300}', 'flips left near the right edge');
check(at(500, 1070) === '{"x":512,"y":660}', 'moves up near the bottom edge');
print('position: ok');
