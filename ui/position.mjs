const clamp = (value, min, max) => Math.max(min, Math.min(value, max));

/**
 * Place a popup beside the pointer, inside the work area and never under the pointer.
 *
 * @param {{x: number, y: number}} pointer
 * @param {{width: number, height: number}} size
 * @param {{x: number, y: number, width: number, height: number}} area work area
 * @param {number} gap distance from the pointer
 */
export function placePopup(pointer, size, area, gap) {
    const maxX = area.x + area.width - size.width;
    const maxY = area.y + area.height - size.height;
    const right = pointer.x + gap;
    const left = pointer.x - gap - size.width;
    const below = pointer.y + gap;
    const above = pointer.y - gap - size.height;

    let x = right;
    let y = pointer.y;
    if (right > maxX && left >= area.x)
        x = left;
    else if (right > maxX)  // too narrow for either side
        y = below <= maxY ? below : above;

    return {
        x: Math.round(clamp(x, area.x, maxX)),
        y: Math.round(clamp(y, area.y, maxY)),
    };
}
