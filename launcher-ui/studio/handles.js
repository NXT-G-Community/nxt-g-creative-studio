// The line of a gradient over the layer it belongs to: start, end and the stops can be dragged, of a radial one also the other
// radius. It is there as long as the picker that shows the gradient. The picker holds the gradient, this only draws and changes it.
const Handles = (() => {
  const AWAY = 18, WAIT = 50, node = document.createElement('section'), { cls } = Kit; node.className = 'handles'; // AWAY: how far the stops lie beside the line; WAIT: the engine is told at most this often
  let shown = null, offs = [], due = 0, held = null, near = false, view = null, edge = null; // shown: {id, of}; held: what is being dragged; near: a stop was touched last, so Delete is about that
  const on = () => offs.length > 0 && !!shown && Engine.canEdit();

  /**
   * Shows the line over a layer. `of` is the gradient in the picker: {get() → {paint, on: the chosen stop} | null, set(paint), pick(i), move(i, at) → i, add(at) → i, remove(i)}.
   * Returns {redraw, close}.
   */
  function gradient(id, of) { stopDrag?.(); const me = (shown = { id, of }); near = false; draw(); return { redraw: () => { if (shown === me) redraw(); }, close: () => { if (shown !== me) return; stopDrag?.(); shown = null; draw(); } }; }

  const spot = (p) => { const s = Engine.toScreen(p, view); return [s.x - edge.left, s.y - edge.top]; };
  function draw() {
    if (due) cancelAnimationFrame(due); due = 0; const g = on() ? shown.of.get() : null, room = g && Engine.space(shown.id); view = room && Engine.view(); if (!view) return Kit.draw(node, null); edge = node.getBoundingClientRect();
    const p = held?.paint ?? g.paint, a = spot(room.out(p.from)), b = spot(room.out(p.to)), dx = b[0] - a[0], dy = b[1] - a[1], long = Math.hypot(dx, dy) || 1, wide = p.type === 'radial' ? spot(room.wide(p.from, p.to, p.width ?? 1)) : null;
    const side = wide && (wide[0] - a[0]) * -dy + (wide[1] - a[1]) * dx > 0 ? -1 : 1, off = [(-dy / long) * AWAY * side, (dx / long) * AWAY * side]; // the stops lie on the other side than the second radius
    const line = (key, from, to) => h('i', { key, class: 'reach', 'data-part': key === 'line' ? 'line' : null, style: `left:${from[0]}px;top:${from[1]}px;width:${Math.hypot(to[0] - from[0], to[1] - from[1])}px;transform:rotate(${Math.atan2(to[1] - from[1], to[0] - from[0])}rad)` });
    const end = (part, at, label) => h('i', { key: part, class: cls('end', part), 'data-part': part, 'aria-label': label, style: `left:${at[0]}px;top:${at[1]}px` }), chosen = held?.part === 'stop' ? held.i : g.on;
    Kit.draw(node, [wide && line('second', a, wide), line('line', a, b), end('from', a, 'Start'), end('to', b, 'End'), wide && end('wide', wide, 'Width'), p.stops.map((s, i) => h('i', { key: 'stop' + i, class: cls('at-stop', i === chosen && 'on'), 'data-part': 'stop', 'data-i': i, 'aria-label': `Stop ${i + 1}`, style: `left:${a[0] + dx * s.at + off[0]}px;top:${a[1] + dy * s.at + off[1]}px;background:${Color.css({ type: 'solid', color: s.color, opacity: 1 })}` }))]);
  }
  const redraw = () => { if (offs.length && shown && !due) due = requestAnimationFrame(() => { due = 0; try { draw(); } catch (e) { console.warn('[Studio]', e); } }); };

  /** With Shift a line keeps its direction, or takes the nearest eighth of a turn when it is drawn far from it. */
  function straight(fixed, p, turn) { const dx = p.x - fixed.x, dy = p.y - fixed.y, now = Math.atan2(dy, dx), far = (a) => Math.abs(Math.atan2(Math.sin(now - a), Math.cos(now - a))), way = far(turn) < Math.PI / 16 ? turn : Math.round(now / (Math.PI / 4)) * (Math.PI / 4), long = Math.max(0, dx * Math.cos(way) + dy * Math.sin(way)); return { x: fixed.x + long * Math.cos(way), y: fixed.y + long * Math.sin(way) }; }
  let stopDrag = null;
  function grab(e) {
    const hit = e.target.closest?.('[data-part]'), g = hit && on() ? shown.of.get() : null; if (!g || e.button) return; e.preventDefault(); const { id, of } = shown, room = Engine.space(id), start = Engine.toPage({ x: e.clientX, y: e.clientY }); if (!room || !start) return;
    let { part } = hit.dataset, i = +(hit.dataset.i ?? -1), was = g.paint; near = part === 'stop' || part === 'line'; const A = room.out(was.from), B = room.out(was.to), vx = B.x - A.x, vy = B.y - A.y, square = vx * vx + vy * vy || 1, along = (p) => ((p.x - A.x) * vx + (p.y - A.y) * vy) / square, inside = (n) => +Math.min(1, Math.max(0, n)).toFixed(3);
    let moved = false, open = false, timer = 0, last = 0; const begin = () => { if (!open) { open = true; Engine.begin(); } };
    if (part === 'line') { begin(); i = of.add(inside(along(start))); part = 'stop'; const now = of.get()?.paint ?? was; if (now.stops.length === was.stops.length) return Engine.end(); was = now; } else if (part === 'stop') of.pick(i); // a press on the line itself makes a stop there
    const from = part === 'stop' ? was.stops[i].at : 0, first = along(start), anchor = { from: A, to: B, wide: part === 'wide' ? room.wide(was.from, was.to, was.width ?? 1) : A }[part] ?? A, slip = { x: anchor.x - start.x, y: anchor.y - start.y }, tidy = (uv) => uv.map((n) => +n.toFixed(4));
    /** What the gradient is with the pointer at p. */
    function next(p, shift) {
      if (part === 'stop') return { ...was, stops: was.stops.map((s, j) => (j === held.i ? { ...s, at: inside(from + along(p) - first) } : s)) }; let q = { x: p.x + slip.x, y: p.y + slip.y };
      if (part === 'wide') return { ...was, width: Math.max(0.01, +room.width(was.from, was.to, q).toFixed(4)) }; if (part === 'to') return { ...was, to: tidy(room.in(shift ? straight(A, q, Math.atan2(vy, vx)) : q)) };
      if (was.type === 'radial') { const u = room.in(q); return { ...was, from: tidy(u), to: tidy([was.to[0] + u[0] - was.from[0], was.to[1] + u[1] - was.from[1]]) }; } return { ...was, from: tidy(room.in(shift ? straight(B, q, Math.atan2(-vy, -vx)) : q)) }; // the middle of a radial one takes all of it along
    }
    const tell = () => { timer = 0; last = performance.now(); if (!held?.paint) return; if (part !== 'stop') return of.set(held.paint); held.i = of.move(held.i, held.paint.stops[held.i].at); was = of.get()?.paint ?? was; held.paint = null; }; // the stops may stand in another order now
    const move = (m) => {
      m.preventDefault(); m.stopPropagation(); if (!moved) { if (Math.hypot(m.clientX - e.clientX, m.clientY - e.clientY) < 3) return; moved = true; begin(); } const p = Engine.toPage({ x: m.clientX, y: m.clientY }); if (!p) return; held.paint = next(p, m.shiftKey); draw(); if (!timer) timer = setTimeout(tell, Math.max(0, WAIT - (performance.now() - last)));
    };
    const click = (c) => { c.preventDefault(); c.stopPropagation(); }, first0 = g.paint;
    const over = (u) => {
      for (const [t, f] of WATCH) removeEventListener(t, f, true); stopDrag = null; clearTimeout(timer); if (u) u.stopPropagation(); if (moved) { if (u?.type === 'pointerup') tell(); else { held.paint = null; of.set(first0); } addEventListener('click', click, true); setTimeout(() => removeEventListener('click', click, true)); } if (open) Engine.end(); held = null; draw();
    }, WATCH = [['pointermove', move], ['pointerup', over], ['pointercancel', over]];
    held = { part, i, paint: null }; for (const [t, f] of WATCH) addEventListener(t, f, true); stopDrag = over; draw();
  }
  /** For Tools: Escape gives up a drag, Delete takes out the stop that was touched last. True when the key was for us. */
  function key(k) {
    if (!on() || Engine.editing()) return false; if (stopDrag) { if (k === 'escape') { stopDrag(); Engine.giveUp(); } return k === 'escape'; } if (!near || (k !== 'delete' && k !== 'backspace')) return false; const g = shown.of.get(); if (!g) return false; shown.of.remove(g.on); return true;
  }

  node.addEventListener('pointerdown', grab); node.addEventListener('wheel', (e) => { e.preventDefault(); Engine.talk.wheel(e); }, { passive: false });
  const beside = (e) => { if (!e.composedPath().includes(node)) near = false; };
  function start() { if (offs.length) return; offs = [Engine.on('view zoom live shapes rights panels', redraw)]; addEventListener('pointerdown', beside, true); draw(); }
  function stop() { stopDrag?.(); for (const off of offs) off(); offs = []; removeEventListener('pointerdown', beside, true); if (due) cancelAnimationFrame(due); due = 0; Kit.draw(node, null); }
  return { node, name: 'handles', now: draw, redraw, start, stop, gradient, key };
})();
