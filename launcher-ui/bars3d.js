// The mark in three dimensions: the seven bars of the logo as solid blocks. No library and no graphics card needed.
// frame(scene, t) returns two smooth shapes for each bar, back to front: the body with one continuous gradient, and the coloured front.
const Bars3D = (() => {
  // x, y, width, height on the 28 unit grid of the logo. The last one is the accent bar.
  const LOGO = [[8, 2, 13, 3], [4, 7, 7, 3], [4, 12, 7, 3], [4, 17, 7, 3], [17, 17, 7, 3], [8, 22, 14, 3], [14, 12, 10, 3]];
  const ORDER = [0, 1, 2, 6, 3, 4, 5], ACCENT = 6; // top to bottom, as rows in a list of layers
  const INDENT = [0, 1, 1, 2, 1, 2, 0], ROWLEN = [15, 11, 13, 10, 12, 9, 14];
  // every colour as [in the shade, front, in the light]
  const MAT = {
    ochre: ['#7E5A20', '#BD8E45', '#DDBC84'], rose: ['#75435A', '#B07389', '#D3A9B8'], brick: ['#6E2F24', '#A8574A', '#CF9284'], plum: ['#453A6B', '#73659E', '#A79CC6'],
    steel: ['#274C60', '#4C7C95', '#8FB2C4'], moss: ['#2F5341', '#5E8770', '#9DBBA9'], ivory: ['#A7A294', '#EFEBE1', '#FFFFFF'],
    ink: ['#0B0B0E', '#26272E', '#4C4E59'], old: ['#6F6E6A', '#A8A6A0', '#CFCDC7'],
  };
  const BAR_COLOR = ['ochre', 'rose', 'brick', 'plum', 'steel', 'moss', 'ivory']; // same order as LOGO
  // backgrounds: shadow (colour, opacity), text on it, and the body of a bar [shade, middle, light]
  const STAGE = {
    paper: { shadow: ['#3A3326', 0.24], text: '#17171B', body: ['#958D7D', '#D3CCBD', '#FFFFFF'] },
    ink: { shadow: ['#000000', 0.55], text: '#F5F2EB', body: ['#0C0C0E', '#2D2D32', '#626167'] },
  };
  const clamp = (v, a = 0, b = 1) => Math.min(b, Math.max(a, v)), mix = (a, b, t) => a + (b - a) * t, seg = (t, a, b) => clamp((t - a) / (b - a));
  const out = (t) => 1 - (1 - t) ** 3, inOut = (t) => (t < 0.5 ? 4 * t ** 3 : 1 - (-2 * t + 2) ** 3 / 2), back = (t) => 1 + 2.4 * (t - 1) ** 3 + 1.4 * (t - 1) ** 2;
  const rgb = (h) => [1, 3, 5].map((i) => parseInt(h.slice(i, i + 2), 16)), hex = (c) => '#' + c.map((v) => Math.round(clamp(v, 0, 255)).toString(16).padStart(2, '0')).join('').toUpperCase();
  const ramp = (m, t) => { const [a, b, c] = m.map(rgb), k = t < 0.5 ? [a, b, t * 2] : [b, c, t * 2 - 1]; return hex(k[0].map((v, i) => mix(v, k[1][i], k[2]))); };
  const rot = ([x, y, z], ax, ay) => { let c = Math.cos(ax), s = Math.sin(ax); [y, z] = [y * c - z * s, y * s + z * c]; c = Math.cos(ay); s = Math.sin(ay); return [x * c + z * s, y, -x * s + z * c]; };
  const LIGHT = (() => { const v = [-0.45, 0.75, 0.62], n = Math.hypot(...v); return v.map((a) => a / n); })();
  const SLIM = 2.1, DEEP = 5.2; // height and depth of a bar
  const N = 28; // points on each round end, enough to look like a true curve at full screen
  const outline = (w, h) => { const r = h / 2, p = []; for (let i = 0; i <= N; i++) { const a = -Math.PI / 2 + (Math.PI * i) / N; p.push([w / 2 - r + Math.cos(a) * r, Math.sin(a) * r]); } for (let i = 0; i <= N; i++) { const a = Math.PI / 2 + (Math.PI * i) / N; p.push([-w / 2 + r + Math.cos(a) * r, Math.sin(a) * r]); } return p; };
  const hull = (pts) => { const p = [...pts].sort((a, b) => a[0] - b[0] || a[1] - b[1]), cr = (o, a, b) => (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0]), half = (l) => { const h = []; for (const q of l) { while (h.length > 1 && cr(h[h.length - 2], h[h.length - 1], q) <= 0) h.pop(); h.push(q); } h.pop(); return h; }; return [...half(p), ...half(p.reverse())]; };
  const home = (i) => { const [x, y, w, h] = LOGO[i]; return { x: x + w / 2 - 14, y: 13.5 - (y + h / 2), z: 0, rx: 0, ry: 0, w, h: SLIM, d: DEEP, o: 1, mat: BAR_COLOR[i] }; };
  const row = (i) => { const n = ORDER.indexOf(i), w = ROWLEN[n], left = -9 + INDENT[n] * 2.4; return { ...home(i), x: left + w / 2, y: 12 - n * 4, w }; };
  const blend = (a, b, t) => { const o = { ...a, mat: t > 0.5 ? b.mat : a.mat }; for (const k of ['x', 'y', 'z', 'rx', 'ry', 'w', 'h', 'd', 'o']) o[k] = mix(a[k], b[k], t); return o; };

  /** Where every bar is. t runs from 0 to 1. */
  const SCENES = {
    // rows of a layer list fly in, slide into the letter, the letter turns once and the rows come back
    loader: (t) => { const turn = inOut(seg(t, 0.42, 0.86)) * Math.PI * 2; return { yaw: mix(-0.62, -0.5, inOut(seg(t, 0.2, 0.42))) + turn, pitch: 0.36, zoom: 1, bars: LOGO.map((_, i) => { const n = ORDER.indexOf(i), r = row(i), q = { ...r, z: r.z - 26, x: r.x - 10, o: 0 }, a = out(seg(t, n * 0.022, 0.13 + n * 0.022)), b = i === ACCENT ? back(seg(t, 0.3, 0.42)) : inOut(seg(t, 0.17 + n * 0.012, 0.34 + n * 0.012)), c = inOut(seg(t, 0.88 + n * 0.008, 0.94 + n * 0.008)); const s = blend(blend(q, r, a), home(i), b); s.z += c * 26; s.o *= 1 - c; return s; }) }; },
    // one bar lands for every seventh of the work
    install: (t) => ({ yaw: -0.52 + 0.1 * Math.sin(t * Math.PI * 2), pitch: 0.34, zoom: 1, bars: LOGO.map((_, i) => { const n = ORDER.indexOf(i), h = home(i), k = seg(t * 7, n, n + 0.75), a = back(k); return { ...blend({ ...h, z: 22, y: h.y + 9, rx: -1.5, o: 0 }, h, a), o: clamp(k * 4) }; }) }),
    // slow floating, for the sign-in screens; px and py follow the pointer (-1 to 1)
    idle: (t, px = 0, py = 0) => ({ yaw: -0.5 + 0.16 * Math.sin(t * Math.PI * 2) + px * 0.25, pitch: 0.32 + 0.05 * Math.cos(t * Math.PI * 2) + py * 0.15, zoom: 1, bars: LOGO.map((_, i) => { const h = home(i), p = t * Math.PI * 2 + i * 0.9; return { ...h, z: Math.sin(p) * 1.5 + (i === ACCENT ? 2.4 : 0) }; }) }),
    // rows stream in from a file on the left, one after another, and queue up as layers
    import: (t) => ({ yaw: -0.66, pitch: 0.42, zoom: 0.94, bars: LOGO.map((_, i) => { const n = ORDER.indexOf(i), r = row(i), k = inOut(seg(t, 0.04 + n * 0.1, 0.34 + n * 0.1)); return { ...blend({ ...r, x: -34, y: 2, z: -14, ry: -1.3, w: 9 }, r, k), o: clamp(k * 5), sh: seg(k, 0.6, 1) }; }) }),
    // a wave turns every bar once: the old version goes round, the new one comes up
    update: (t) => ({ yaw: -0.5, pitch: 0.34, zoom: 1, bars: LOGO.map((_, i) => { const n = ORDER.indexOf(i), k = inOut(seg(t, 0.08 + n * 0.08, 0.36 + n * 0.08)), h = home(i); return { ...h, rx: k * Math.PI * 2, z: Math.sin(k * Math.PI) * 5, mat: k < 0.5 ? 'old' : h.mat }; }) }),
    // the accent bar comes from outside and plugs into the letter
    connect: (t) => { const k = back(seg(t, 0.2, 0.62)), hit = Math.sin(seg(t, 0.56, 0.8) * Math.PI) * 1.1; return { yaw: mix(-0.72, -0.46, inOut(seg(t, 0.1, 0.7))), pitch: 0.3, zoom: 1, bars: LOGO.map((_, i) => { const h = home(i); return i === ACCENT ? { ...blend({ ...h, x: h.x + 19, z: 9, ry: 0.5 }, h, k) } : { ...h, x: h.x - hit * (h.x < -4 ? 1 : 0.4) }; }) }; },
  };

  /** One moment: { shadows: [{ points, o }], bars: [{ points, grad, face: { points, grad }, o }] }, centred on 0,0, about 28 units wide.
   *  grad: { from: [x, y], to: [x, y], stops: [[0..1, colour], ...] } in the same units. */
  const frame = (scene, t, o = {}) => {
    const stage = STAGE[o.stage ?? 'ink'], light = stage.text !== '#F5F2EB', paint = (m) => (light && m === 'ivory' ? 'ink' : m), s = SCENES[scene](t, o.px, o.py), D = 74, wall = -9, shadows = [], bars = [];
    const cam = ([x, y, z]) => { const k = (D / (D - z)) * s.zoom; return [x * k, -y * k]; }, dot = (a, b) => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    const HALF = (() => { const v = [LIGHT[0], LIGHT[1], LIGHT[2] + 1], n = Math.hypot(...v); return v.map((x) => x / n); })();
    s.bars.forEach((b) => {
      if (b.o < 0.02) return;
      const pts = outline(b.w, b.h), n = pts.length, r = b.h / 2, turn = (v) => rot(rot(v, b.rx, b.ry), s.pitch, s.yaw);
      const put = ([x, y], z) => { const p = rot([x, y, z], b.rx, b.ry); return rot([p[0] + b.x, p[1] + b.y, p[2] + b.z], s.pitch, s.yaw); };
      const f = pts.map((p) => put(p, b.d / 2)), k = pts.map((p) => put(p, -b.d / 2)), F2 = f.map(cam), K2 = k.map(cam), m = MAT[paint(b.mat)], body = stage.body;
      const normal = pts.map(([x, y]) => { const c = x > 0 ? b.w / 2 - r : -b.w / 2 + r; return turn([(x - c) / r, y / r, 0]); });
      const shade = (v) => clamp(0.34 + 0.66 * dot(v, LIGHT) + 0.22 * Math.max(0, dot(v, HALF)) ** 18);
      const area = (p) => p.reduce((q, a, j) => { const c = p[(j + 1) % p.length]; return q + a[0] * c[1] - c[0] * a[1]; }, 0);
      const seen = pts.map((_, j) => { const q = (j + 1) % n; return area([F2[j], K2[j], K2[q], F2[q]]) < 0; });
      // the visible part of the side is one run of points; its light changes evenly across the direction of depth
      let grad = null; const mean = (q) => [0, 1].map((c) => q.reduce((x, p) => x + p[c], 0) / n), cf = mean(F2), ck = mean(K2), e = [ck[0] - cf[0], ck[1] - cf[1]], len = Math.hypot(...e), first = seen.findIndex((v, j) => v && !seen[(j + n - 1) % n]);
      if (first >= 0 && len > 0.05) {
        const u = [-e[1] / len, e[0] / len], list = []; for (let j = first, c = 0; c <= n; c++, j = (j + 1) % n) { list.push(j); if (!seen[j]) break; }
        const at = (j) => ((F2[j][0] + K2[j][0]) * u[0] + (F2[j][1] + K2[j][1]) * u[1]) / 2; let st = list.map((j) => [at(j), ramp(body, shade(normal[j]))]).sort((x, y) => x[0] - y[0]);
        const lo = st[0][0], hi = st[st.length - 1][0], c = [(cf[0] + ck[0]) / 2, (cf[1] + ck[1]) / 2], c0 = c[0] * u[0] + c[1] * u[1], on = (v) => [c[0] + u[0] * (v - c0), c[1] + u[1] * (v - c0)];
        if (hi - lo > 0.01) { st = st.map(([v, x]) => [(v - lo) / (hi - lo), x]); const keep = []; for (const q of st) if (!keep.length || q[0] - keep[keep.length - 1][0] > 0.035 || q === st[st.length - 1]) keep.push(q); keep[keep.length - 1][0] = 1; grad = { from: on(lo), to: on(hi), stops: keep }; }
      }
      if (!grad) grad = { from: cf, to: ck, stops: [[0, body[1]], [1, body[1]]] };
      const front = area(F2) < 0, P = front ? F2 : K2, nz = turn([0, 0, front ? 1 : -1]), g = clamp(0.46 + 0.2 * dot(nz, LIGHT)), top = turn([0, r, 0]), mid = front ? cf : ck, up = [top[0], -top[1]];
      bars.push({ z: (dot([0, 0, 1], f.reduce((q, p) => [q[0], q[1], q[2] + p[2]], [0, 0, 0])) + k.reduce((q, p) => q + p[2], 0)) / (2 * n), o: b.o, points: hull([...F2, ...K2]), grad,
        face: { points: P, grad: { from: [mid[0] + up[0], mid[1] + up[1]], to: [mid[0] - up[0], mid[1] - up[1]], stops: [[0, ramp(m, clamp(g + 0.12))], [1, ramp(m, clamp(g - 0.06))]] } } });
      shadows.push({ points: hull([...f, ...k].map(([x, y, z]) => { const q = z - wall; return cam([x + q * 0.3, y - q * 0.55, wall]); })), o: b.o * (b.sh ?? 1) });
    });
    bars.sort((x, y) => x.z - y.z);
    return { shadows, bars };
  };
  return { STAGE, frame };
})();
