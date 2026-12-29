// Reading and picking colours. A paint is what Engine.shape() gives: {type: 'solid' | 'linear' | 'radial' | 'image', …}.
// Whatever a paint carries that is not known here stays with it: a new one is always the old one spread and changed.
const Color = (() => {
  const inside = (n, low = 0, high = 1) => Math.min(high, Math.max(low, n)), same = (a, b) => Math.abs(a - b) < 1e-4;

  // ---- Numbers: rgb is 0–255, hue is 0–360, everything else is 0–1 ---------------------------------------------------
  const rgb = (hex) => { const n = parseInt(hex.slice(1), 16); return [n >> 16 & 255, n >> 8 & 255, n & 255]; };
  const hex = (c) => '#' + c.map((n) => Math.round(inside(n, 0, 255)).toString(16).padStart(2, '0')).join('');
  function hueOf([r, g, b], top, span) { const x = !span ? 0 : top === r ? ((g - b) / span) % 6 : top === g ? (b - r) / span + 2 : (r - g) / span + 4; return (x * 60 + 360) % 360; }
  const wheel = (hue, chroma, add) => { const x = chroma * (1 - Math.abs((hue / 60) % 2 - 1)); return [[chroma, x, 0], [x, chroma, 0], [0, chroma, x], [0, x, chroma], [x, 0, chroma], [chroma, 0, x]][Math.floor(hue / 60) % 6].map((n) => (n + add) * 255); };
  const toHsv = (c) => { const top = Math.max(...c), span = top - Math.min(...c); return [hueOf(c, top, span), top ? span / top : 0, top / 255]; };
  const fromHsv = ([hue, s, v]) => wheel(hue, v * s, v - v * s);
  const toHsl = (c) => { const top = Math.max(...c), low = Math.min(...c), l = (top + low) / 510; return [hueOf(c, top, top - low), top === low ? 0 : (top - low) / 255 / (1 - Math.abs(2 * l - 1)), l]; };
  const fromHsl = ([hue, s, l]) => { const chroma = (1 - Math.abs(2 * l - 1)) * s; return wheel(hue, chroma, l - chroma / 2); };

  let pen = null; // the canvas of the browser knows every way to write a colour
  /** 'F80', '#ff8800cc', 'rgb(255 136 0 / 80%)', 'hsl(…)' or 'tomato' → {color: '#rrggbb', opacity?}, null when it is no colour. */
  function parse(text) {
    let t = String(text).trim().toLowerCase().replace(/^#/, '');
    if (/^[0-9a-f]+$/.test(t) && [1, 2, 3, 4, 6, 8].includes(t.length)) {
      if (t.length < 3) t = t.repeat(6 / t.length); else if (t.length < 5) t = [...t].map((c) => c + c).join('');
      return { color: '#' + t.slice(0, 6), ...(t.length === 8 ? { opacity: +(parseInt(t.slice(6), 16) / 255).toFixed(2) } : {}) };
    }
    pen ??= document.createElement('canvas').getContext('2d'); if (!pen) return null;
    const read = (start) => { pen.fillStyle = start; pen.fillStyle = t; return pen.fillStyle; }, got = read('#010203'); if (got !== read('#030201')) return null; // what it cannot read leaves the old colour
    if (got[0] === '#') return { color: got }; const n = got.match(/^rgba?\((.+)\)$/)?.[1].split(/[\s,/]+/).map(Number); return n ? { color: hex(n.slice(0, 3)), opacity: n[3] ?? 1 } : null;
  }

  // ---- Showing ------------------------------------------------------------------------------------------------------
  const BOARD = 'repeating-conic-gradient(#fff 0 25%, #cfcfd3 0 50%) 0 0/8px 8px';
  const clear = (color, opacity = 1) => (opacity >= 1 ? color : `rgba(${rgb(color)},${+opacity.toFixed(3)})`);
  const inOrder = (stops) => [...stops].sort((a, b) => a.at - b.at);
  const across = (stops, o = 1, turn = 'to right', place = (at) => at) => `${turn}, ${inOrder(stops).map((s) => `${clear(s.color, s.opacity * o)} ${+(place(s.at) * 100).toFixed(2)}%`).join(', ')}`;
  /** A paint as a CSS background. What is see-through lies on a small checkerboard. */
  function css(p) {
    if (!p?.type) return 'var(--bg3)'; const o = p.opacity ?? 1, lies = (image, solid) => (solid ? image : `${image}, ${BOARD}`);
    if (p.type === 'solid') { const c = clear(p.color, o); return lies(o >= 1 ? c : `linear-gradient(${c},${c})`, o >= 1); }
    if (p.type === 'image') { const url = Engine.imageUrl?.(p.image); return url ? `url(${JSON.stringify(url)}) center/cover, ${BOARD}` : BOARD; } const solid = o >= 1 && p.stops.every((s) => s.opacity >= 1), [fx, fy] = p.from, [tx, ty] = p.to, dx = tx - fx, dy = ty - fy, long = Math.hypot(dx, dy) || 0.001;
    if (p.type === 'radial') { const wide = long * (p.width ?? 1) * 100, tall = long * 100, lying = Math.abs(dx) > Math.abs(dy); return lies(`radial-gradient(${across(p.stops, o, `${+(lying ? tall : wide).toFixed(1)}% ${+(lying ? wide : tall).toFixed(1)}% at ${fx * 100}% ${fy * 100}%`)})`, solid); }
    const full = (Math.abs(dx) + Math.abs(dy)) / long, start = ((fx - 0.5) * dx + (fy - 0.5) * dy) / long / full + 0.5; // CSS measures from corner to corner, the engine from point to point
    return lies(`linear-gradient(${across(p.stops, o, `${+(Math.atan2(dx, -dy) * 180 / Math.PI).toFixed(1)}deg`, (at) => start + at * long / full)})`, solid);
  }
  const NAMES = { linear: 'Linear', radial: 'Radial', image: 'Image' };
  /** 'F4F7F6', 'Linear', 'Radial', 'Image' or 'Mixed'. */
  const label = (p) => (!p?.type ? 'Mixed' : NAMES[p.type] ?? p.color.slice(1).toUpperCase());

  // ---- From one kind to another --------------------------------------------------------------------------------------
  const FORM = { linear: { from: [0.5, 0], to: [0.5, 1], width: 1 }, radial: { from: [0.5, 0.5], to: [0.5, 1], width: 1 } };
  function as(p, type) {
    if (p.type === type) return p; if (type === 'solid') { const all = inOrder(p.stops ?? [{ color: '#d9d9d9', opacity: 1, at: 0 }]), s = all.find((x) => x.opacity > 0) ?? all[0]; return { ...p, type, color: s.color, opacity: +((p.opacity ?? 1) * s.opacity).toFixed(2), library: null, file: null }; }
    const color = p.type === 'solid' ? p.color : '#d9d9d9'; return { ...p, type, ...FORM[type], opacity: p.opacity ?? 1, library: null, file: null, stops: (p.type !== 'solid' && p.stops) || [{ color, opacity: 1, at: 0 }, { color, opacity: 0, at: 1 }] };
  }
  /** The colour a gradient has at a place. */
  function mix(stops, at) {
    const all = inOrder(stops), after = all.find((s) => s.at >= at) ?? all[all.length - 1], before = [...all].reverse().find((s) => s.at <= at) ?? all[0], t = after.at > before.at ? (at - before.at) / (after.at - before.at) : 0;
    const a = rgb(before.color), b = rgb(after.color); return { color: hex(a.map((n, i) => n + (b[i] - n) * t)), opacity: +(before.opacity + (after.opacity - before.opacity) * t).toFixed(2), at };
  }

  // ---- The parts of the picker that are dragged -----------------------------------------------------------------------
  /** A field with one knob: the square and the sliders. data: {x, y, back, fill, title, set(x, y)}. */
  function plane(node) {
    const knob = document.createElement('span'), edge = () => (node.data.y == null ? 8 : 0); knob.className = 'knob'; node.append(knob);
    const put = (x, y) => { knob.style.left = `calc(${edge()}px + ${x} * (100% - ${2 * edge()}px))`; knob.style.top = (y ?? 0.5) * 100 + '%'; };
    const where = (e) => { const b = node.getBoundingClientRect(); return [inside((e.clientX - b.left - edge()) / (b.width - 2 * edge())), inside((e.clientY - b.top) / b.height)]; };
    node.sync = (d) => { node.data = d; node.style.background = d.back; knob.style.background = d.fill; put(d.x, d.y); };
    const show = (e) => { const [x, y] = where(e); put(x, node.data.y == null ? null : y); }; // the knob is under the pointer at once, the layer follows
    node.addEventListener('pointermove', (e) => { if (e.buttons & 1 && node.hasPointerCapture(e.pointerId)) show(e); });
    Kit.drag(node, { start: (e) => { show(e); return {}; }, move: (_, dx, dy, e) => node.data.set(...where(e)), click: (e) => node.data.set(...where(e)) });
  }
  /** The bar with the stops of a gradient. data: {stops, on, back, pick(i), add(at) → i, move(i, at) → i, remove(i)}. */
  function ramp(node) {
    const where = (e) => { const b = node.getBoundingClientRect(); return +inside((e.clientX - b.left - 8) / (b.width - 16)).toFixed(3); }, focus = (i) => node.children[i]?.focus({ preventScroll: true }); let hit = false, calm = 0; const later = () => { calm ? clearTimeout(calm) : Engine.begin(); calm = setTimeout(() => { calm = 0; Engine.end(); }, 500); };
    node.sync = (d) => { node.data = d; node.style.background = d.back; Kit.draw(node, d.stops.map((s, i) => h('span', { class: Kit.cls('stop', i === d.on && 'on'), tabindex: 0, role: 'slider', 'aria-label': 'Color stop', 'aria-valuenow': Math.round(s.at * 100), 'data-keys': '', 'data-i': i, style: `left:calc(8px + ${s.at} * (100% - 16px));background:${clear(s.color)}` }))); };
    Kit.drag(node, {
      start: (e) => { const stop = e.target.closest('.stop'), i = stop ? +stop.dataset.i : -1; hit = !!stop; if (hit) { node.data.pick(i); focus(i); } return { i }; },
      move: (m, dx, dy, e) => { m.i = m.i < 0 ? node.data.add(where(e)) : node.data.move(m.i, where(e)); focus(m.i); }, click: (e) => { if (!hit) focus(node.data.add(where(e))); },
    });
    node.addEventListener('keydown', (e) => {
      const d = node.data, i = d.on, step = { ArrowLeft: -0.01, ArrowRight: 0.01 }[e.key], z = (e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'z';
      if (e.key === 'Delete' || e.key === 'Backspace') d.remove(i); else if (step) { later(); focus(d.move(i, inside(d.stops[i].at + step * (e.shiftKey ? 10 : 1)))); } else if (z) Engine.act(e.shiftKey ? 'redo' : 'undo'); else if (e.key === 'Escape') e.target.blur(); else return;
      e.preventDefault(); e.stopPropagation();
    });
  }

  // ---- The colours near the chosen layers ----------------------------------------------------------------------------
  /** Walks at most 600 layers, a little at a time, and gives the colours that are used most. Returns a function that stops it. */
  function collect(done) {
    const chosen = Engine.selection().slice(0, 50), queue = [...new Set([...chosen.map((id) => Engine.parents(id).pop() ?? id), ...Engine.children().slice(0, 600)])], /* the frames that are worked in come first */ seen = new Map(); let left = 600, i = 0, timer = 0;
    const count = (p) => { for (const c of p.type === 'solid' ? [p] : p.stops ?? []) { const k = c.color.toLowerCase() + '|' + +(c.opacity ?? 1).toFixed(2); seen.set(k, (seen.get(k) ?? 0) + 1); } };
    const go = () => {
      for (const t = performance.now(); i < queue.length && left > 0 && performance.now() - t < 6; i++, left--) { const s = Engine.shape(queue[i]); if (!s) continue; for (const l of [s.fills, s.strokes]) if (Array.isArray(l)) l.forEach(count); if (queue.length < 700) queue.push(...Engine.children(queue[i]).slice(0, 600)); }
      if (i < queue.length && left > 0) timer = setTimeout(go, 12); else done([...seen].sort((a, b) => b[1] - a[1]).slice(0, 21).map(([k]) => { const [color, o] = k.split('|'); return { type: 'solid', color, opacity: +o }; }));
    };
    timer = setTimeout(go, 150); return () => clearTimeout(timer);
  }

  // ---- The picker -----------------------------------------------------------------------------------------------------
  const MODES = [{ value: 'hex', label: 'Hex' }, { value: 'rgb', label: 'RGB' }, { value: 'hsl', label: 'HSL' }], MOST = 16, OF_PAINT = ['type', 'color', 'opacity', 'library', 'file', 'from', 'to', 'width', 'stops', 'image', '_']; let mode = 'hex';
  const HUES = `linear-gradient(to right, ${[0, 60, 120, 180, 240, 300, 360].map((d) => `${hex(fromHsv([d % 360, 0.92, 0.96]))} calc(8px + ${d / 360} * (100% - 16px))`).join(', ')})`;
  const bare = (p) => JSON.stringify(p, (k, v) => (k === '_' ? undefined : v));
  /**
   * The picker without a window. {paint: a paint or () => paint, kinds, alpha, onset(paint), redraw(), gone()} → {view, follow, stop}.
   * `follow()` reads the paint again after a change from outside; `gone` runs when there is none any more.
   */
  function part({ paint, kinds = ['solid', 'linear', 'radial'], alpha = true, onset, redraw, gone }) {
    const read = () => (typeof paint === 'function' ? paint() : p); let p = typeof paint === 'function' ? paint() : paint, on = 0, hsv = [0, 0, 0], found = null, mine = 0, late = 0, kept = {}; // kept: the other kinds as they were, until the colour is changed
    const stop = collect((list) => { found = list; redraw(); }), now = () => (p.stops && p.type !== 'solid' ? p.stops[on = Math.min(on, p.stops.length - 1)] : p);
    /** The hue and saturation stay where they are when the colour cannot tell them: grey has no hue, black has neither. */
    function look() { const c = now()?.color; if (!c || hex(fromHsv(hsv)) === c.toLowerCase()) return; const [a, s, v] = toHsv(rgb(c)); hsv = [s && v ? a : hsv[0], v ? s : hsv[1], v]; }
    const give = (next, keep) => { const same = bare(next) === bare(p); p = next; if (!same) { if (!keep) kept = {}; mine = performance.now(); onset(next); } look(); redraw(); }; // the hue of a grey is only ours: nothing to tell
    const tint = (o) => give(p.type === 'solid' ? { ...p, ...o } : p.type === 'image' ? { ...p, opacity: o.opacity ?? p.opacity } : { ...p, stops: p.stops.map((s, i) => (i === on ? { ...s, ...o } : s)) });
    const colour = (next) => { hsv = next; tint({ color: hex(fromHsv(next)) }); }, typed = (t) => { const c = parse(t); if (c) tint(alpha ? c : { color: c.color }); };
    function follow() {
      clearTimeout(late); const wait = 260 - (performance.now() - mine); if (wait > 0) { late = setTimeout(follow, wait); return; } // the engine answers a drag a moment later
      const next = read(); if (!next?.type) return gone?.(); if (bare(next) !== bare(p)) { p = next; look(); redraw(); } else p = next;
    }
    const kind = (type) => { kept[p.type] = Object.fromEntries(OF_PAINT.filter((k) => k in p).map((k) => [k, p[k]])); on = 0; give(kept[type] ? { ...p, ...kept[type] } : as(p, type), true); }; // a stroke has a weight too, which may have changed since
    const sorted = (stops, moved) => { stops = inOrder(stops); on = stops.indexOf(moved); give({ ...p, stops }); return on; };
    const remove = (i) => { if (p.stops.length > 2) { on = Math.max(0, i - 1); give({ ...p, stops: p.stops.filter((_, j) => j !== i) }); } };
    /** The gradient for whoever draws it: the bar in the picker and the line on the canvas. */
    const line = { get: () => (p?.type === 'linear' || p?.type === 'radial' ? { paint: p, on } : null), set: (next) => give(next), pick: (i) => { on = i; look(); redraw(); }, remove,
      add: (at) => { if (p.stops.length >= MOST) return on; const s = mix(p.stops, at); return sorted([...p.stops, s], s); }, move: (i, at) => { const s = { ...p.stops[i], at }; return sorted(p.stops.map((t, j) => (j === i ? s : t)), s); } };
    const turned = ([x, y]) => [+(1 - y).toFixed(4), +x.toFixed(4)], glyph = (t) => h('span', { class: 'glyph ' + t });
    const eye = async () => { try { const c = parse((await new EyeDropper().open()).sRGBHex); if (c) tint({ color: c.color }); } catch { /* closed without choosing */ } };
    const plain = (title, value, by, max, set) => Kit.number({ id: title, title, value, by, max, min: 0, digits: 0, onset: set });
    const values = (color) => {
      if (mode === 'hex') return Kit.text({ id: 'hex', title: 'Hex', mono: true, value: color.slice(1).toUpperCase(), onset: typed });
      const c = rgb(color), l = toHsl(c); if (!l[1] || same(l[2], 1) || !l[2]) l[0] = hsv[0];
      return mode === 'rgb' ? ['Red', 'Green', 'Blue'].map((n, i) => plain(n, c[i], 1, 255, (v) => tint({ color: hex(c.map((o, j) => (j === i ? v : o))) }))) : ['Hue', 'Saturation', 'Lightness'].map((n, i) => plain(n, l[i], i ? 100 : 1, i ? 1 : 360, (v) => { const next = l.map((o, j) => (j === i ? v : o)), [a, s, b] = toHsv(fromHsl(next)); colour([next[0] % 360, b ? s : hsv[1], b]); }));
    };
    function view() {
      if (!p?.type) return null; const c = now(), grade = p.type === 'linear' || p.type === 'radial', color = c.color ?? '#d9d9d9', o = c.opacity ?? 1, pure = hex(fromHsv([hsv[0], 1, 1]));
      return h('div', { class: 'picker' }, kinds.length > 1 && h('div', { class: 'line', key: 'kind' }, Kit.segments(kinds.map((k) => ({ value: k, label: glyph(k), title: { solid: 'Solid', linear: 'Linear gradient', radial: 'Radial gradient' }[k] })), p.type, (k) => k !== p.type && kind(k), { title: 'Kind of paint' }),
        grade && Kit.iconButton('flip-h', 'Reverse', () => { on = p.stops.length - 1 - on; give({ ...p, stops: p.stops.map((s) => ({ ...s, at: +(1 - s.at).toFixed(4) })).reverse() }); }), grade && Kit.iconButton('rotate', 'Turn 90°', () => give({ ...p, from: turned(p.from), to: turned(p.to) }))),
      grade && h('div', { class: 'ramp', key: 'ramp', use: ramp, data: { stops: p.stops, on, back: css({ ...p, type: 'linear', opacity: 1, from: [0, 0.5], to: [1, 0.5] }), ...line } }),
      grade && h('div', { class: 'line', key: 'stop' }, h('span', { class: 'soft grow' }, `Stop ${on + 1} of ${p.stops.length}`), h('div', { class: 'small' }, Kit.number({ id: 'at', title: 'Position', value: c.at, by: 100, unit: '%', min: 0, max: 1, digits: 0, ids: 'stop' + on, onset: (at) => { const s = { ...p.stops[on], at }; sorted(p.stops.map((t, j) => (j === on ? s : t)), s); } })), Kit.iconButton('minus', 'Remove stop', () => remove(on), { off: p.stops.length < 3 })),
      p.type === 'image' ? h('p', { class: 'soft', key: 'image' }, 'A picture fills this layer. Choose a color or a gradient to replace it.') : [h('div', { class: 'shade', key: 'shade', use: plane, data: { x: hsv[1], y: 1 - hsv[2], back: `linear-gradient(to top, #000, transparent), linear-gradient(to right, #fff, ${pure})`, fill: color, set: (s, y) => colour([hsv[0], s, 1 - y]) } }),
        h('div', { class: 'slide', key: 'hue', use: plane, data: { x: hsv[0] / 360, back: HUES, fill: pure, set: (x) => colour([Math.min(359.9, x * 360), hsv[1], hsv[2]]) } })],
      alpha && h('div', { class: 'slide', key: 'opacity', use: plane, data: { x: o, back: `linear-gradient(to right, ${clear(color, 0)} 8px, ${color} calc(100% - 8px)), ${BOARD}`, fill: `linear-gradient(${clear(color, o)}, ${clear(color, o)}), ${BOARD}`, set: (x) => tint({ opacity: +x.toFixed(2) }) } }),
      h('div', { class: Kit.cls('line', 'values', mode !== 'hex' && 'three'), key: 'values' }, p.type !== 'image' && [Kit.select({ id: 'mode', title: 'Color values', value: mode, options: MODES, onset: (m) => { mode = m; redraw(); } }), h('div', { class: 'parts', key: mode }, values(color))], alpha && h('div', { class: 'opacity' }, Kit.number({ id: 'o', title: 'Opacity', value: o, by: 100, unit: '%', min: 0, max: 1, digits: 0, ids: 'o' + on, onset: (v) => tint({ opacity: v }) })), p.type !== 'image' && window.EyeDropper && Kit.iconButton('eyedropper', 'Pick from the screen', eye)),
      found?.length !== 0 && h('div', { class: 'found', key: 'found' }, h('b', null, 'Colors on this page'), h('div', null, (found ?? []).map((f) => h('button', { type: 'button', key: f.color + f.opacity, class: f.color === color.toLowerCase() && same(f.opacity, o) ? 'on' : '', style: 'background:' + css(f), 'data-tip': label(f) + (f.opacity < 1 ? ` ${Math.round(f.opacity * 100)}%` : ''), 'aria-label': label(f), onclick: () => { const o = alpha ? { color: f.color, opacity: f.opacity } : { color: f.color }; p.type === 'image' ? give({ ...as(p, 'solid'), ...o }) : tint(o); } })))));
    }
    look(); return { view, follow, line, stop: () => { stop(); clearTimeout(late); } };
  }

  /**
   * Opens the picker next to the panel; the same button closes it again. Give `paint` as a function and the picker
   * follows undo and other people, and closes when the function has nothing to give any more.
   * {at, paint, kinds: ['solid', 'linear', 'radial'], alpha, title, onset(paint), closed()} → {redraw, close}
   * `layer` is the id of the layer the paint is on: a gradient then has its line on the canvas as well.
   * With `styles` it has a second tab with the colour styles of all libraries: for paints that can follow one. `tab`: 'custom' or 'libraries', the one to begin with.
   */
  function open({ at, paint, kinds, alpha, title = 'Color', onset, closed, styles, layer, tab = 'custom' }) {
    if (Kit.float?.at === at) { Kit.float.close(); return null; } let box = null, off = null, over = null;
    const inner = part({ paint, kinds, alpha, onset, redraw: () => { box?.redraw(); over?.redraw(); }, gone: () => box.close() });
    const shelf = styles && Component.styles({ kind: 'color', now: () => (typeof paint === 'function' ? paint() : paint), set: onset, redraw: () => box?.redraw() }), listed = () => !!shelf && tab === 'libraries';
    const head = shelf && (() => h('nav', { class: 'tabs-of', role: 'tablist' }, [['custom', 'Custom'], ['libraries', 'Libraries']].map(([k, label]) => h('button', { type: 'button', role: 'tab', class: k === tab ? 'on' : '', 'aria-selected': String(k === tab), onclick: () => { tab = k; box.redraw(); } }, label))));
    box = Kit.popover({ at, title, width: 256, head, view: () => (listed() ? shelf.view() : inner.view()), closed: () => { off?.(); over?.close(); inner.stop(); closed?.(); } }); if (layer) over = Handles.gradient(layer, inner.line);
    if (typeof paint === 'function') off = Engine.on('shapes selection page background' + (shelf ? ' library' : ''), () => { inner.follow(); if (listed() && Kit.float === box) box.redraw(); }); return box;
  }
  return { css, label, parse, open, part, rgb, toHsl };
})();
