//! Where the popup goes. Same rules as `extension/position.js`.

/// Place a popup beside the pointer, inside a screen that starts at 0,0 and never under the pointer.
pub fn place(pointer: (f64, f64), size: (i32, i32), screen: (i32, i32), gap: i32) -> (i32, i32) {
    let (px, py) = (pointer.0.round() as i32, pointer.1.round() as i32);
    let (max_x, max_y) = (screen.0 - size.0, screen.1 - size.1);
    let (right, left) = (px + gap, px - gap - size.0);
    let (below, above) = (py + gap, py - gap - size.1);
    let (x, y) = if right <= max_x {
        (right, py)
    } else if left >= 0 {
        (left, py)
    } else {
        (right, if below <= max_y { below } else { above }) // too narrow for either side
    };
    (x.min(max_x).max(0), y.min(max_y).max(0))
}

#[cfg(test)]
mod tests {
    use super::place;

    const SIZE: (i32, i32) = (360, 300);
    const SCREEN: (i32, i32) = (1280, 720);

    #[test]
    fn stays_beside_the_pointer_and_on_the_screen() {
        assert_eq!(place((100.0, 100.0), SIZE, SCREEN, 8), (108, 100));
        assert_eq!(place((1279.0, 719.0), SIZE, SCREEN, 8), (911, 420));
        assert_eq!(place((0.0, 719.0), SIZE, SCREEN, 8), (8, 420));
        assert_eq!(place((200.0, 100.0), SIZE, (400, 720), 8), (40, 108));
        assert_eq!(place((200.0, 700.0), SIZE, (400, 720), 8), (40, 392));
    }
}
