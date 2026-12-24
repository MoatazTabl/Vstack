//! The honey drop: the shape of the preview window while it opens.
//! A direct port of honey.js. No dependencies, so it can be unit tested alone.
//!
//! Coordinates: x = 0 is the right edge of the clip list; y = 0 is 20 px above
//! the top of the list. At p = 1 the shape is the finished window:
//! x 16..432, y 20..568, corner radius 28.

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Seg {
    Move(f32, f32),
    Line(f32, f32),
    Cubic(f32, f32, f32, f32, f32, f32),
    Close,
}

/// Monotone cubic interpolation through `(position, value)` keys.
fn mix(keys: &[(f32, f32)], p: f32) -> f32 {
    let last = keys.len() - 1;
    let mut i = 0;
    while i < last - 1 && p > keys[i + 1].0 {
        i += 1;
    }
    let slope = |k: usize| -> f32 {
        if k == 0 || k == last {
            return 0.0;
        }
        let a = (keys[k].1 - keys[k - 1].1) / (keys[k].0 - keys[k - 1].0);
        let b = (keys[k + 1].1 - keys[k].1) / (keys[k + 1].0 - keys[k].0);
        if a * b <= 0.0 { 0.0 } else { 2.0 * a * b / (a + b) }
    };
    let ((x0, y0), (x1, y1)) = (keys[i], keys[i + 1]);
    let h = x1 - x0;
    let t = ((p - x0) / h).clamp(0.0, 1.0);
    let (t2, t3) = (t * t, t * t * t);
    y0 * (2.0 * t3 - 3.0 * t2 + 1.0)
        + slope(i) * h * (t3 - 2.0 * t2 + t)
        + y1 * (3.0 * t2 - 2.0 * t3)
        + slope(i + 1) * h * (t3 - t2)
}

/// `p`: progress 0..=1. `y0`: centre of the clip the drop leaves from.
/// Fill the result with the non-zero rule: the parts overlap on purpose.
pub fn honey(p: f32, y0: f32) -> Vec<Seg> {
    use Seg::*;
    const SNAP: f32 = 0.64;
    const K: f32 = 0.5523;

    let right = mix(&[(0.0, 0.0), (0.24, 78.0), (0.6, 398.0), (0.8, 438.0), (1.0, 432.0)], p);
    let left = mix(&[(0.0, -30.0), (0.24, 4.0), (0.48, 66.0), (0.62, 62.0), (1.0, 16.0)], p);
    let half = mix(&[(0.0, 10.0), (0.24, 36.0), (0.56, 205.0), (0.82, 280.0), (1.0, 274.0)], p);
    let cy = y0 + (294.0 - y0) * mix(&[(0.0, 0.0), (0.2, 0.02), (0.58, 0.9), (0.8, 1.0), (1.0, 1.0)], p);
    let width = (right - left).max(1.0);
    let square = mix(&[(0.0, 0.0), (0.5, 0.0), (1.0, 1.0)], p);
    let full = half.min(width / 2.0);
    let r = full + (28.0 - full) * square;
    let c = r * K;
    let (l, t, b) = (left, cy - half, cy + half);
    let rt = right;

    // The body.
    let mut out = vec![
        Move(l + r, t),
        Line(rt - r, t),
        Cubic(rt - r + c, t, rt, t + r - c, rt, t + r),
        Line(rt, b - r),
        Cubic(rt, b - r + c, rt - r + c, b, rt - r, b),
        Line(l + r, b),
        Cubic(l + r - c, b, l, b - r + c, l, b - r),
        Line(l, t + r),
        Cubic(l, t + r - c, l + r - c, t, l + r, t),
        Close,
    ];

    let ya = (cy - half + r).max((cy + half - r).min(y0));
    let e = mix(&[(0.0, 14.0), (0.24, 64.0), (0.5, 56.0), (0.64, 40.0), (0.86, 0.0), (1.0, 0.0)], p);
    let xa = (l + 34.0).min(rt - 4.0);
    let dip = (xa - l).max(0.0);
    let swell = if dip < r { (r * r - (r - dip) * (r - dip)).max(0.0).sqrt() + half - r } else { half };
    let g = mix(&[(0.0, 8.0), (0.24, 34.0), (0.42, 58.0), (0.64, 50.0), (0.86, 0.0), (1.0, 0.0)], p)
        .min(swell * 0.92);
    let ym = (y0 + ya) / 2.0;

    if p < SNAP && xa > 0.0 {
        // The thread that still joins the drop to the list.
        let m = mix(&[(0.0, 10.0), (0.24, 36.0), (0.4, 23.0), (0.54, 10.0), (0.64, 2.4)], p)
            .min(g * 0.74)
            .min(e * 0.74);
        let xm = xa * 0.46;
        out.extend([
            Move(0.0, y0 - e),
            Cubic(xa * 0.05, y0 - m * 1.3, xa * 0.2, ym - m, xm, ym - m),
            Cubic(xa * 0.72, ym - m, xa * 0.9, ya - m * 1.3, xa, ya - g),
            Line(xa, ya + g),
            Cubic(xa * 0.9, ya + m * 1.3, xa * 0.72, ym + m, xm, ym + m),
            Cubic(xa * 0.2, ym + m, xa * 0.05, y0 + m * 1.3, 0.0, y0 + e),
            Close,
        ]);
    } else if (SNAP..0.86).contains(&p) {
        // Just snapped: both ends pull back and one tiny droplet is left.
        let q = (p - SNAP) / (0.86 - SNAP);
        let n = (1.0 - q) * (1.0 - q);
        let (a, tip, s) = (30.0 * n, xa - 54.0 * n, 8.5 * (1.0 - q));
        out.extend([
            Move(0.0, y0 - e),
            Cubic(a * 0.15, y0 - 3.0, a * 0.5, y0, a, y0),
            Cubic(a * 0.5, y0, a * 0.15, y0 + 3.0, 0.0, y0 + e),
            Close,
            Move(xa, ya - g),
            Line(xa, ya + g),
            Cubic(xa - 6.0 * n, ya + 3.0, tip + 6.0 * n, ya, tip, ya),
            Cubic(tip + 6.0 * n, ya, xa - 6.0 * n, ya - 3.0, xa, ya - g),
            Close,
        ]);
        let (x, k) = (30.0 + (l - 30.0) * q * 0.8, s * K);
        out.extend([
            Move(x - s, ym),
            Cubic(x - s, ym - k, x - k, ym - s, x, ym - s),
            Cubic(x + k, ym - s, x + s, ym - k, x + s, ym),
            Cubic(x + s, ym + k, x + k, ym + s, x, ym + s),
            Cubic(x - k, ym + s, x - s, ym + k, x - s, ym),
            Close,
        ]);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finishes_as_the_window() {
        let path = honey(1.0, 137.0);
        assert_eq!(path.len(), 10, "only the body is left at the end");
        assert_eq!(path[0], Seg::Move(44.0, 20.0));
        assert_eq!(path[3], Seg::Line(432.0, 540.0));
    }

    #[test]
    fn never_produces_a_broken_number() {
        for row in 0..10 {
            for step in 0..=200 {
                for seg in honey(step as f32 / 200.0, 137.0 + row as f32 * 50.0) {
                    let ok = match seg {
                        Seg::Move(x, y) | Seg::Line(x, y) => x.is_finite() && y.is_finite(),
                        Seg::Cubic(a, b, c, d, e, f) => [a, b, c, d, e, f].iter().all(|v| v.is_finite()),
                        Seg::Close => true,
                    };
                    assert!(ok);
                }
            }
        }
    }
}
