// Rulers along the top and the left of the canvas, and the guides of the page. The rulers are drawn on canvas elements: they
// move with every step of scrolling. The guides are the engine's own, kept in the file and used for snapping, but it draws them
// only among its own panels. Numbers are measured from the frame of the chosen layer, those of a guide from its own frame.
const Rulers = (() => {
  const G = Engine.guides, { cls } = Kit, DEEP = 20, STEPS = [1, 2, 5, 10, 25, 50, 100, 250, 500], ROOM = 56; // DEEP: how thick a ruler is; ROOM: the least there is between two numbers
  const node = document.createElement('section'), lines = document.createElement('div'), strips = { x: document.createElement('canvas'), y: document.createElement('canvas') }, corner = document.createElement('i'); node.className = 'rulers'; lines.className = 'lines'; corner.className = 'corner'; node.append(lines, strips.x, strips.y, corner);
  let on = (() => { try { return localStorage.getItem('nx-rulers') === '1'; } catch { return false; } })(), offs = [], due = 0, chosen = null, typing = null, held = null, drawn = {}, tones = null, view = null, edge = null; // held: the guide that is being dragged {id | null, axis, at, frame, out}; edge: where our node is in the window
  const tidy = (n) => String(+n.toFixed(2)), other = (axis) => (axis === 'x' ? 'y' : 'x'), may = () => Engine.canEdit() && Engine.tool() === 'move' && !Engine.editing();
  /** Where a number of the page is on the screen, from the corner of our node. */
  const across = (axis, n) => (axis === 'x' ? (n - view.x) * view.zoom + view.left - edge.left : (n - view.y) * view.zoom + view.top - edge.top);

  // ---- The rulers ----------------------------------------------------------------------------------------------------------
  /** The frame on the page that the chosen layers are in, or that is chosen itself. Null when they are in several, or in none. */
  function home() {
    let out = null; for (const id of Engine.selection().slice(0, 100)) { const top = Engine.parents(id).at(-1) ?? id; if (out && out !== top) return null; out = top; }
    const s = out && Engine.row(out)?.type === 'frame' && Engine.shape(out); return s && typeof s.x === 'number' && !s.rotation ? s : null;
  }
  const colors = () => { const light = Shell.light(); if (tones?.light !== light) { const css = getComputedStyle(node), get = (n) => css.getPropertyValue('--' + n).trim(); tones = { light, back: get('bg'), edge: get('line'), text: get('faint'), tick: get('edge'), band: get('chosen'), said: get('accenttext') }; } return tones; };
  /** One ruler. `zero` is where its numbers begin, `band` the chosen layers as [from, to]. Nothing is done when it looks the same already. */
  function strip(axis, zero, band) {
    const c = strips[axis], long = axis === 'x' ? edge.width : edge.height, dpr = devicePixelRatio || 1, t = colors(), start = across(axis, zero), ends = band?.map((n) => across(axis, n)), same = [long, dpr, t.light, view.zoom, start, ends].join(); if (drawn[axis] === same) return; drawn[axis] = same;
    const [w, h] = axis === 'x' ? [long, DEEP] : [DEEP, long]; if (c.width !== Math.round(w * dpr) || c.height !== Math.round(h * dpr)) { c.width = Math.round(w * dpr); c.height = Math.round(h * dpr); c.style.width = w + 'px'; c.style.height = h + 'px'; }
    const g = c.getContext('2d'); if (!g) return; g.setTransform(dpr, 0, 0, dpr, 0, 0); g.fillStyle = t.back; g.fillRect(0, 0, w, h); g.font = "10px 'NX Sans', 'Segoe UI', sans-serif"; g.textBaseline = 'middle';
    const box = (from, size, deep, thick) => (axis === 'x' ? g.fillRect(from, deep, size, thick) : g.fillRect(deep, from, thick, size));
    /** A number, upright on the left ruler: read from the bottom to the top. `side`: 0 on its place, -1 before it, 1 after it. */
    const write = (text, at, side) => { g.textAlign = side ? ((side > 0) === (axis === 'x') ? 'left' : 'right') : 'center'; if (axis === 'x') return g.fillText(text, at + side * 4, 8.5); g.save(); g.translate(8.5, at + side * 4); g.rotate(-Math.PI / 2); g.fillText(text, 0, 0); g.restore(); };
    let taken = []; if (ends) { const [a, b] = ends, said = band.map((n) => tidy(+(n - zero).toFixed(1))); g.fillStyle = t.band; box(a, Math.max(1, b - a), 0, DEEP); taken = [a - 8 - g.measureText(said[0]).width, b + 8 + g.measureText(said[1]).width]; g.fillStyle = t.said; write(said[0], a, -1); write(said[1], b, 1); }
    let step = STEPS.find((n) => n * view.zoom >= ROOM); for (let k = 1000; !step; k *= 10) step = [k, k * 2.5, k * 5].find((n) => n * view.zoom >= ROOM); const from = Math.floor((DEEP - start) / view.zoom / step), to = Math.ceil((long - start) / view.zoom / step);
    for (let i = from; i <= to; i++) {
      const at = start + i * step * view.zoom, text = String(i * step), half = g.measureText(text).width / 2 + 4; g.fillStyle = t.tick; box(Math.round(at), 1, DEEP - 5, 4); if (ends && at + half > taken[0] && at - half < taken[1]) continue; g.fillStyle = t.text; write(text, at, 0);
    }
    g.fillStyle = t.edge; box(0, long, DEEP - 1, 1);
  }

  // ---- The guides ------------------------------------------------------------------------------------------------------------
  /**
   * A guide as it is drawn: its line, and, when it belongs to a frame, only the part over that frame, with a dotted line beyond. One that lies beside its frame still catches layers, so it is
   * drawn all along. Next to the edge of the chosen layers (`band`) it can only be taken beyond them: the handles of the layer lie there.
   */
  function guide(g, places, band) {
    const live = held?.id === g.id ? held : null, { axis } = g, frame = live ? live.frame : g.frame; if (frame && !places.has(frame)) places.set(frame, G.place(frame)); const b = frame ? places.get(frame) : null; if (frame && !b && !live) return null;
    const at = live ? live.at : g.at + (b ? (axis === 'x' ? b.dx : b.dy) : 0), low = b && (axis === 'x' ? b.x : b.y), cross = other(axis), full = axis === 'x' ? edge.height : edge.width, over = !!b && (!!live || (at >= low && at <= low + (axis === 'x' ? b.w : b.h)));
    const px = Math.round(across(axis, at)); if (!live && (px < DEEP || px > (axis === 'x' ? edge.width : edge.height))) return null; const from = over ? Math.max(0, Math.round(across(cross, cross === 'x' ? b.x : b.y))) : 0, to = over ? Math.min(full, Math.round(across(cross, cross === 'x' ? b.x + b.w : b.y + b.h))) : full; if (to <= from && !live) return null;
    const put = (a, size, line, thick) => (axis === 'x' ? `left:${a}px;top:${line}px;width:${size}px;height:${thick}px` : `top:${a}px;left:${line}px;height:${size}px;width:${thick}px`), value = tidy(at - (low ?? 0)), key = g.id ?? 'new';
    const [e0, e1, c0, c1] = !band || live ? [] : axis === 'x' ? [band.x1, band.x2, band.y1, band.y2] : [band.y1, band.y2, band.x1, band.x2], gap = e0 != null && [e0, e1].some((n) => Math.abs(across(axis, n) - px) < 6), grip = (k, a, z) => z > a && h('i', { key: k, class: 'grip', style: put(0, 9, a - from, z - a) });
    return h('div', { key, class: cls('guide', axis, (chosen === g.id || live) && 'on', live?.out && 'out', gap && 'gap'), 'data-guide': key, style: `${put(px - 4, 9, from, Math.max(0, to - from))}${g.color ? `;--own:${g.color}` : ''}`, onpointerdown: (e) => grab(e, g), ondblclick: () => { if (may()) { typing = chosen = g.id; draw(); } }, oncontextmenu: (e) => { e.preventDefault(); if (Engine.canEdit()) menu(e, g); } },
      gap && [grip('grip0', from, Math.min(to, across(cross, c0) - 10)), grip('grip1', Math.max(from, across(cross, c1) + 10), to)], over && h('i', { key: 'far', class: 'far', style: put(4, 1, -from, full) }), h('i', { key: 'line', class: 'line' }), h('span', { key: 'at', class: 'at', style: axis === 'x' ? `left:9px;top:${DEEP + 4 - from}px` : `top:9px;left:${DEEP + 4 - from}px` },
        typing === g.id && !live ? Kit.text({ id: 'at', title: 'Position', focus: true, value, onset: (t) => { const n = Kit.sum(t.replace(/px$/, '')); if (n != null) G.put({ id: g.id, axis, at: n + (low ?? 0) - (b ? (axis === 'x' ? b.dx : b.dy) : 0), frame: g.frame }); }, onleave: () => { typing = null; redraw(); } }) : value));
  }
  function menu(e, g) { Engine.select([]); chosen = g.id; draw(); Kit.menu({ x: e.clientX, y: e.clientY }, [{ label: 'Set position', run: () => { typing = g.id; draw(); } }, { label: 'Remove guide', key: 'del', run: () => drop(g.id) }, '-', { label: 'Remove all guides', run: () => G.clear() }], { width: 192 }); }
  const drop = (id) => { settle(); chosen = null; G.remove(id); redraw(); };

  /** Dragging a guide, or a new one out of a ruler (without `g.id`). Dropped on its ruler or beside the canvas it is gone. A click chooses it. */
  function grab(e, g) {
    if (e.button || typing || !(g.id ? may() : Engine.canEdit()) || !view) return; const me = e.currentTarget, { axis } = g, p0 = Engine.toPage({ x: e.clientX, y: e.clientY }), place0 = g.frame && G.place(g.frame), was = place0 ? g.at + (axis === 'x' ? place0.dx : place0.dy) : g.at, slip = g.id && p0 ? was - p0[axis] : 0; let moved = false;
    const move = (m) => {
      if (!moved && Math.hypot(m.clientX - e.clientX, m.clientY - e.clientY) < 3) return; const p = Engine.toPage({ x: m.clientX, y: m.clientY }); if (!p) return; moved = true; const x = m.clientX - edge.left, y = m.clientY - edge.top, out = axis === 'x' ? x < DEEP || x > edge.width : y < DEEP || y > edge.height, raw = p[axis] + slip, at = Engine.option('snap-pixel-grid') ? Math.round(raw) : +raw.toFixed(2);
      held = { id: g.id ?? null, axis, at, out, frame: out ? null : G.frameAt({ ...p, [axis]: at }) }; chosen = null; draw(); m.stopPropagation();
    };
    const over = (u) => {
      for (const [t, f] of [['pointermove', move], ['pointerup', over], ['pointercancel', over]]) me.removeEventListener(t, f); const to = held; held = null; stopDrag = null; if (!moved) { if (g.id && u?.type === 'pointerup') { Engine.select([]); chosen = g.id; } } else if (to && u?.type === 'pointerup') { if (!to.out) { const id = G.put({ id: g.id, axis, at: to.at, frame: to.frame }); chosen = Engine.selection().length ? null : id; } /* layers that are chosen keep the keyboard */ else if (g.id) G.remove(g.id); } draw();
    };
    settle(); e.preventDefault(); try { me.setPointerCapture(e.pointerId); } catch { /* the pointer is gone already */ } for (const [t, f] of [['pointermove', move], ['pointerup', over], ['pointercancel', over]]) me.addEventListener(t, f); stopDrag = over;
  }
  let stopDrag = null, calm = 0; const settle = () => { if (calm) { clearTimeout(calm); calm = 0; Engine.end(true); } }; // several presses of an arrow key are one step of undo
  /** For Tools: a key that is meant for the guide that is chosen or being dragged. True when it was. */
  function key(k) {
    if (!offs.length || !on || Engine.editing()) return false; if (calm && !(chosen && /arrow/.test(k))) settle(); if (stopDrag) { if (k === 'escape') stopDrag(); return k === 'escape'; } const g = chosen && G.list().find((x) => x.id === chosen); if (!g) return false;
    if (k === 'delete' || k === 'backspace') { if (Engine.canEdit()) drop(g.id); return true; } if (k === 'escape') { chosen = null; draw(); return true; }
    const m = /^(shift\+)?arrow(left|right|up|down)$/.exec(k), by = m && { left: ['x', -1], right: ['x', 1], up: ['y', -1], down: ['y', 1] }[m[2]]; if (!by || by[0] !== g.axis || !may()) return !!m; calm ? clearTimeout(calm) : Engine.begin(); calm = setTimeout(settle, 500); G.put({ ...g, at: g.at + by[1] * (m[1] ? 10 : 1) }); return true;
  }

  // ---- Keeping up ------------------------------------------------------------------------------------------------------------------
  const wipe = () => { Kit.draw(lines, null); drawn = {}; view = null; };
  function draw() {
    if (due) cancelAnimationFrame(due); due = 0; if (!offs.length || (!on && !view)) return; view = on ? Engine.view() : null; node.classList.toggle('shown', !!view); if (!view) return wipe(); edge = node.getBoundingClientRect(); node.classList.toggle('still', !may());
    const top = home(), band = Engine.extent(); strip('x', top?.x ?? 0, band && [band.x1, band.x2]); strip('y', top?.y ?? 0, band && [band.y1, band.y2]);
    const places = new Map(), all = G.list(); if (typing && !all.some((g) => g.id === typing)) typing = null; const fresh = held && !held.id && !held.out ? [{ ...held, id: null }] : []; Kit.draw(lines, all.length || fresh.length ? [...all, ...fresh].map((g) => guide(g, places, band)) : null);
  }
  const safe = () => { try { draw(); } catch (e) { console.warn('[Studio]', e); } }, redraw = () => { if (offs.length && !due) due = requestAnimationFrame(() => { due = 0; safe(); }); };
  /** Guides catch what is dragged only while they can be seen. The engine wants both of these for it, and draws nothing of its own while its panels are hidden. */
  function snap() { if (!Engine.hasPanels?.()) return; if (on) { for (const n of ['rulers', 'snap-ruler-guides']) if (!Engine.option(n)) Engine.setOption(n, true); } else if (Engine.option('snap-ruler-guides')) Engine.setOption('snap-ruler-guides', false); }
  function toggle(yes = !on) { on = yes; chosen = typing = null; try { localStorage.setItem('nx-rulers', on ? '1' : ''); } catch { /* private window */ } if (offs.length) snap(); draw(); }

  for (const axis of ['x', 'y']) strips[axis].addEventListener('pointerdown', (e) => { if (Engine.canEdit()) grab(e, { axis: other(axis) }); }); // the ruler at the top gives a guide that lies flat
  node.addEventListener('wheel', (e) => { e.preventDefault(); Engine.talk.wheel(e); }, { passive: false }); node.addEventListener('contextmenu', (e) => { if (e.target.tagName === 'CANVAS' || e.target === corner) { e.preventDefault(); const some = G.list().length > 0 && Engine.canEdit(); Kit.menu({ x: e.clientX, y: e.clientY }, [{ label: 'Hide rulers', key: 'shift+r', run: () => toggle(false) }, some && { label: 'Remove all guides', run: () => G.clear() }], { width: 192 }); } });
  /** While something else is dragged across the canvas, the guides are not in the way of the pointer. A press on the canvas lets go of the chosen one. */
  const away = (e) => { if (e.composedPath().includes(node)) return; if (chosen && !Kit.busy()) { chosen = null; redraw(); } node.classList.add('away'); }, back = () => node.classList.remove('away');
  let seen = null, shape = null;
  function start() {
    if (offs.length) return; offs = [Engine.on('view zoom live selection shapes guides page tool edition rights', safe), Engine.on('panels', () => { if (on) snap(); redraw(); }), Engine.on('page file', () => { chosen = typing = null; }), Engine.on('selection', () => { if (chosen && Engine.selection().length) { chosen = null; redraw(); } })];
    seen = new ResizeObserver(redraw); seen.observe(node); shape = new MutationObserver(redraw); shape.observe(node.parentNode ?? node, { attributes: true, attributeFilter: ['class'] }); addEventListener('pointerdown', away, true); addEventListener('pointerup', back, true); addEventListener('pointercancel', back, true); document.fonts?.ready.then(() => { drawn = {}; redraw(); }); snap(); draw();
  }
  function stop() { stopDrag?.(); settle(); for (const off of offs) off(); offs = []; seen?.disconnect(); shape?.disconnect(); removeEventListener('pointerdown', away, true); removeEventListener('pointerup', back, true); removeEventListener('pointercancel', back, true); back(); if (due) cancelAnimationFrame(due); due = 0; chosen = typing = held = null; wipe(); }
  return { node, name: 'rulers', now: draw, redraw, start, stop, toggle, shown: () => on, key };
})();
