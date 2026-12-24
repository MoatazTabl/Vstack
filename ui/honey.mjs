// The honey drop: the shape of the preview while it opens. From the design, but for a window of any size.
// x = 0 is the right edge of the list and y = 0 is 20 px above its top. At p = 1 it is the finished
// window, from x 16 and y 20. y0 is the centre of the clip it leaves from.
const mix = (keys, p) => {
  let i = 0; while (i < keys.length - 2 && p > keys[i + 1][0]) i++;
  const slope = (k) => { if (k <= 0 || k >= keys.length - 1) return 0; const a = (keys[k][1] - keys[k - 1][1]) / (keys[k][0] - keys[k - 1][0]), b = (keys[k + 1][1] - keys[k][1]) / (keys[k + 1][0] - keys[k][0]); return a * b <= 0 ? 0 : (2 * a * b) / (a + b); };
  const [x0, y0] = keys[i], [x1, y1] = keys[i + 1], h = x1 - x0, t = Math.max(0, Math.min(1, (p - x0) / h)), t2 = t * t, t3 = t2 * t;
  return y0 * (2 * t3 - 3 * t2 + 1) + slope(i) * h * (t3 - 2 * t2 + t) + y1 * (3 * t2 - 2 * t3) + slope(i + 1) * h * (t3 - t2);
};
export const honey = (p, y0, width, height, radius) => {
  const f = (n) => n.toFixed(1);
  const R = mix([[0, 0], [.24, 78], [.6, width - 18], [.8, width + 22], [1, width + 16]], p), L = mix([[0, -30], [.24, 4], [.48, 66], [.62, 62], [1, 16]], p);
  const H = mix([[0, 10], [.24, 36], [.56, .374 * height], [.82, height / 2 + 6], [1, height / 2]], p), cy = y0 + (20 + height / 2 - y0) * mix([[0, 0], [.2, .02], [.58, .9], [.8, 1], [1, 1]], p);
  const W = Math.max(1, R - L), k = mix([[0, 0], [.5, 0], [1, 1]], p), full = Math.min(H, W / 2), r = full + (radius - full) * k, c = r * .5523;
  const T = cy - H, B = cy + H;
  let d = `M${f(L + r)} ${f(T)}L${f(R - r)} ${f(T)}C${f(R - r + c)} ${f(T)} ${f(R)} ${f(T + r - c)} ${f(R)} ${f(T + r)}L${f(R)} ${f(B - r)}C${f(R)} ${f(B - r + c)} ${f(R - r + c)} ${f(B)} ${f(R - r)} ${f(B)}L${f(L + r)} ${f(B)}C${f(L + r - c)} ${f(B)} ${f(L)} ${f(B - r + c)} ${f(L)} ${f(B - r)}L${f(L)} ${f(T + r)}C${f(L)} ${f(T + r - c)} ${f(L + r - c)} ${f(T)} ${f(L + r)} ${f(T)}Z`;
  const ya = Math.max(cy - H + r, Math.min(cy + H - r, y0)), snap = .64, e = mix([[0, 14], [.24, 64], [.5, 56], [.64, 40], [.86, 0], [1, 0]], p);
  const xa = Math.min(L + 34, R - 4), dip = Math.max(0, xa - L), swell = dip < r ? Math.sqrt(Math.max(0, r * r - (r - dip) * (r - dip))) + H - r : H;
  const g = Math.min(mix([[0, 8], [.24, 34], [.42, 58], [.64, 50], [.86, 0], [1, 0]], p), swell * .92);
  if (p < snap && xa > 0) {
    const m = Math.min(mix([[0, 10], [.24, 36], [.4, 23], [.54, 10], [.64, 2.4]], p), g * .74, e * .74), xm = xa * .46, ym = (y0 + ya) / 2;
    d += `M0 ${f(y0 - e)}C${f(xa * .05)} ${f(y0 - m * 1.3)} ${f(xa * .2)} ${f(ym - m)} ${f(xm)} ${f(ym - m)}C${f(xa * .72)} ${f(ym - m)} ${f(xa * .9)} ${f(ya - m * 1.3)} ${f(xa)} ${f(ya - g)}L${f(xa)} ${f(ya + g)}C${f(xa * .9)} ${f(ya + m * 1.3)} ${f(xa * .72)} ${f(ym + m)} ${f(xm)} ${f(ym + m)}C${f(xa * .2)} ${f(ym + m)} ${f(xa * .05)} ${f(y0 + m * 1.3)} 0 ${f(y0 + e)}Z`;
  } else if (p >= snap && p < .86) {
    const q = (p - snap) / (.86 - snap), n = Math.pow(1 - q, 2), ym = (y0 + ya) / 2, a = 30 * n, b = xa - 54 * n, s = 8.5 * (1 - q);
    d += `M0 ${f(y0 - e)}C${f(a * .15)} ${f(y0 - 3)} ${f(a * .5)} ${f(y0)} ${f(a)} ${f(y0)}C${f(a * .5)} ${f(y0)} ${f(a * .15)} ${f(y0 + 3)} 0 ${f(y0 + e)}Z`;
    d += `M${f(xa)} ${f(ya - g)}L${f(xa)} ${f(ya + g)}C${f(xa - 6 * n)} ${f(ya + 3)} ${f(b + 6 * n)} ${f(ya)} ${f(b)} ${f(ya)}C${f(b + 6 * n)} ${f(ya)} ${f(xa - 6 * n)} ${f(ya - 3)} ${f(xa)} ${f(ya - g)}Z`;
    const x = 30 + (L - 30) * q * .8; d += `M${f(x - s)} ${f(ym)}a${f(s)} ${f(s)} 0 1 1 ${f(2 * s)} 0a${f(s)} ${f(s)} 0 1 1 ${f(-2 * s)} 0Z`;
  }
  return d;
};
