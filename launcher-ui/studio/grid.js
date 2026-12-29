// The grid of an auto layout, and the layout guides of a frame. In Design: the lines for columns and rows, the section "Cell"
// and the section "Layout guide", which `Right` puts between its own. On the canvas: the bar and the right-click menus while
// the cells of a grid are edited there. The engine draws that editor and does the dragging in it.
// `by` is what the sections share with the panel: {edit, key, here, line, part, empty, note, paint, within, float, now}.
const Grid = (() => {
  const G = Engine.grid, M = Engine.MIXED, { iconButton: ib, button, cls } = Kit, MANY = { column: 'columns', row: 'rows' }, FEW = 12;
  const count = (n, one, many = one + 's') => `${n} ${n === 1 ? one : many}`, named = (id, label, ...fields) => h('div', { class: 'named', key: id }, h('span', { class: 'soft' }, label), fields), one = (all, fn) => (all.every((x) => fn(x) === fn(all[0])) ? fn(all[0]) : M);

  // ---- Columns and rows -----------------------------------------------------------------------------------------------------
  const UNITS = { flex: 'Fraction', auto: 'Auto', fixed: 'Pixels', percent: 'Percent' };
  /** What is typed over "Auto": a plain number is in pixels, and '2fr' and '50%' are understood too. */
  function typed(id, axis, i, text) { const n = Kit.sum(text.replace(/(px|fr|%)\s*$/i, '')); if (n > 0) G.size(id, axis, i, { type: /fr\s*$/i.test(text) ? 'flex' : /%\s*$/.test(text) ? 'percent' : 'fixed', value: n }); }
  /** Its layers go to other cells. When there are none free they can only be deleted with it, so that is asked. */
  async function drop(id, axis, i) {
    if (G.room(id, axis, i)) return G.remove(id, axis, i); if (G.inCopy(id)) return Kit.toast(`There is no other place for the layers in this ${axis}, and an instance cannot lose layers.`, { bad: true }); return dropAll(id, axis, i);
  }
  async function dropAll(id, axis, i) {
    const its = G.layersIn(id, axis, i), some = count(its.length, 'layer'); if (!(await Kit.ask({ title: `Delete ${axis} ${i + 1}?`, body: `${its.length === 1 ? 'The layer' : `The ${some}`} in it will be deleted too. You can undo this.`, yes: `Delete ${axis} and ${some}`, danger: true }))) return;
    if (G.layersIn(id, axis, i).join() === its.join()) G.remove(id, axis, i, true); else Kit.toast('The grid has changed in the meantime. Nothing was deleted.', { bad: true });
  }
  function shift(id, axis, from, to) { if (from === to) return true; if (G.canMove(id, axis, from, to)) return G.move(id, axis, from, to); Kit.toast(`A cell that covers several ${MANY[axis]} is in the way. Split it first.`, { bad: true }); return false; }
  /** What can be done with a column or a row, for a right click on it. `press`: the engine's own menu is behind ours. */
  function trackItems(id, axis, i, press) {
    const g = G.read(id), all = g?.[MANY[axis]] ?? [], side = axis === 'column', its = G.layersIn(id, axis, i).length; if (!all[i] || !Engine.canEdit()) return null;
    return [press && !G.inCopy(id) && { label: `Duplicate ${axis}`, run: () => G.press('duplicate') }, { label: side ? 'Add column on the left' : 'Add row above', run: () => G.add(id, axis, i) }, { label: side ? 'Add column on the right' : 'Add row below', run: () => G.add(id, axis, i + 1) }, '-',
      { label: side ? 'Move left' : 'Move up', off: !i, run: () => shift(id, axis, i, i - 1) }, { label: side ? 'Move right' : 'Move down', off: i === all.length - 1, run: () => shift(id, axis, i, i + 1) }, '-',
      { label: `Delete ${axis}`, off: all.length < 2, danger: true, run: () => drop(id, axis, i) }, its > 0 && !G.inCopy(id) && { label: `Delete ${axis} and ${count(its, 'layer')}`, off: all.length < 2, danger: true, run: () => dropAll(id, axis, i) }];
  }
  /** The lines one below the other. They are dragged at the dots in front of them; with the keyboard the arrow keys move a line. */
  function lanes(node) {
    let d = null; const step = 32; node.sync = (next) => { d = next; Kit.draw(node, next.rows); };
    Kit.drag(node, { free: true, start: (e) => { const n = e.target.closest('.dots')?.parentNode; if (!n || d.off) return null; const all = [...node.children], from = all.indexOf(n); return { n, all, from, to: from, id: d.id, axis: d.axis }; },
      move: (s, dx, dy) => { const far = Math.max(-s.from * step, Math.min((s.all.length - 1 - s.from) * step, dy)); s.to = s.from + Math.round(far / step); s.all.forEach((n, i) => { n.classList.toggle('held', n === s.n); n.style.transform = `translateY(${n === s.n ? far : i > s.from && i <= s.to ? -step : i < s.from && i >= s.to ? step : 0}px)`; }); },
      end: (s) => { for (const n of s.all) { n.classList.remove('held'); n.style.transform = ''; } shift(s.id, s.axis, s.from, s.to); } });
    node.addEventListener('keydown', (e) => { const n = e.target.closest('.dots')?.parentNode, by = { ArrowUp: -1, ArrowDown: 1 }[e.key]; if (!n || !by || d.off) return; e.preventDefault(); e.stopPropagation(); const all = [...node.children], from = all.indexOf(n), to = from + by; if (to >= 0 && to < all.length && shift(d.id, d.axis, from, to)) all[to].querySelector('.dots').focus(); });
  }
  function lane(g, axis, i, by) {
    const t = g[MANY[axis]][i], name = `${upper(axis)} ${i + 1}`, off = !by.edit, size = (type, value) => G.size(g.id, axis, i, { type, value }), types = ['flex', 'auto', 'fixed', ...(t.type === 'percent' ? ['percent'] : [])];
    return h('div', { class: 'prop lane', key: i, oncontextmenu: (e) => { const items = trackItems(g.id, axis, i); if (!items) return; e.preventDefault(); Kit.menu({ x: e.clientX, y: e.clientY }, items, { width: 208 }); } },
      by.edit && h('button', { type: 'button', class: 'dots', key: 'dots', 'data-keys': '', 'aria-label': `Move ${axis} ${i + 1}`, 'data-tip': 'Drag to move' }, Kit.icon('drag')),
      t.type === 'auto' ? Kit.text({ id: 'auto', title: name, tip: name, lead: String(i + 1), value: 'Auto', off, onset: (text) => typed(g.id, axis, i, text) }) : Kit.number({ id: t.type, label: String(i + 1), title: name, value: t.value ?? G.START[t.type], min: t.type === 'flex' ? 0.1 : 0, step: t.type === 'flex' ? 0.1 : 1, unit: t.type === 'percent' ? '%' : '', ids: `${g.id} ${axis} ${i} ${t.type}`, off, onset: (v) => size(t.type, v) }),
      Kit.select({ id: 'unit', title: `${name}: how large`, off, value: t.type, options: types.map((value) => ({ value, label: UNITS[value] })), onset: (type) => type !== t.type && size(type, type === 'fixed' ? G.pixels(g.id, axis, i) : null) }),
      by.edit && ib('minus', `Delete ${axis}`, () => drop(g.id, axis, i), { off: g[MANY[axis]].length < 2 }));
  }
  const upper = (t) => t[0].toUpperCase() + t.slice(1);
  /** The columns or the rows with their caption. Of very many only the first are shown until one asks for all. */
  function tracks(g, axis, by) {
    const all = g[MANY[axis]], some = all.length > FEW + 2 && !by.here[axis] ? all.slice(0, FEW) : all, name = upper(MANY[axis]);
    return [by.line('caption ' + axis, h('span', { class: 'soft grow' }, name), by.edit && ib('plus', `Add ${axis}`, () => G.add(g.id, axis))), h('div', { key: 'lanes ' + axis, use: lanes, data: { id: g.id, axis, off: !by.edit, rows: some.map((_, i) => lane(g, axis, i, by)) } }),
      some !== all && h('div', { class: 'across', key: 'all ' + axis }, button(`Show all ${all.length} ${MANY[axis]}`, () => { by.here[axis] = true; by.now(); }, { wide: true }))];
  }

  // ---- Where things sit --------------------------------------------------------------------------------------------------------
  const STEPS = ['start', 'center', 'end'], LINES = ['text-left', 'text-center', 'text-right'], calm = (v) => (v === 'stretch' ? 'start' : v);
  const SPREAD = [['stretch', 'Stretch'], ['start', 'Packed'], ['center', 'Center'], ['end', 'End'], ['space-between', 'Space between'], ['space-around', 'Space around'], ['space-evenly', 'Space evenly']];
  /** Where layers sit in their cells, as nine places. */
  function nine(ids, items, by) {
    return h('div', { class: 'nine', role: 'radiogroup', 'aria-label': 'Align in cells' }, [0, 1, 2].flatMap((y) => [0, 1, 2].map((x) => {
      const on = STEPS[x] === calm(items.h) && STEPS[y] === calm(items.v), name = `${['Top', 'Middle', 'Bottom'][y]} ${['left', 'center', 'right'][x]}`; return h('button', { type: 'button', role: 'radio', 'aria-checked': String(on), 'aria-label': name, 'data-tip': name, disabled: !by.edit, class: on ? 'on' : '', onclick: () => G.set(ids, { items: { h: STEPS[x], v: STEPS[y] } }) }, on ? Kit.icon(LINES[x], 14) : null);
    })));
  }
  function more(ids) {
    const g = G.shared(ids); if (!g) return null; const spread = (id, title, value, put) => named(id, title, Kit.select({ title: `Space between ${title.toLowerCase()}`, value, options: SPREAD.map(([v, label]) => ({ value: v, label })), onset: put }));
    return [spread('h', 'Columns', g.content.h, (h1) => G.set(ids, { content: { h: h1 } })), spread('v', 'Rows', g.content.v, (v) => G.set(ids, { content: { v } })), named('dir', 'Order', Kit.select({ title: 'Which cells are filled first', value: g.dir, options: [{ value: 'row', label: 'Row by row' }, { value: 'column', label: 'Column by column' }], onset: (dir) => G.set(ids, { dir }) }))];
  }
  /** What stands in Layout while all chosen frames are grids. `gaps`: the two fields of the panel, for columns and for rows. */
  function layout(ids, by, gaps) {
    const g = G.shared(ids); if (!g) return null; return h('div', { class: 'prop tall', key: 'place' }, nine(ids, g.items, by), h('div', { class: 'stack' }, gaps), by.edit && ib('sliders', 'More grid settings', (n) => by.float(n, 'Grid settings', () => more(ids))));
  }
  /** The columns and rows of one grid, and the way into its cells. */
  function lines(id, by) {
    const g = G.read(id); if (!g) return null; const inside = G.editing() === id;
    return [tracks(g, 'column', by), tracks(g, 'row', by), by.edit && h('div', { class: 'across', key: 'cells' }, button(inside ? 'Done editing cells' : 'Edit cells on canvas', () => (inside ? G.leave() : G.edit(id) || Kit.toast('Unlock and show this frame first. Its cells cannot be edited while it is locked or hidden.')), { wide: true }))];
  }

  // ---- The section "Cell" ---------------------------------------------------------------------------------------------------------
  const WAYS = [['auto', 'Automatic'], ['manual', 'By hand'], ['area', 'Named area']], ACROSS = [['start', 'align-left', 'Left'], ['center', 'align-hcenter', 'Center'], ['end', 'align-right', 'Right']], DOWN = [['start', 'align-top', 'Top'], ['center', 'align-vcenter', 'Middle'], ['end', 'align-bottom', 'Bottom']];
  /** Which cells it is about: those of the chosen layers or, while a grid is edited, those that are chosen in it. */
  function about(ids) { const id = G.editing(); if (!id || ids.length !== 1 || ids[0] !== id) return G.cellsOf(ids); const chosen = new Set(G.chosen()), cells = chosen.size ? G.read(id).cells.filter((c) => chosen.has(c.id)) : []; return cells.length ? { grid: id, cells, chosen: true } : null; }
  function cell(s, by) {
    const a = about(s.ids); if (!a) return null; const { grid, cells } = a, g = G.read(grid), ids = [...new Set(cells.map((c) => c.id))], c = ids.length === 1 && cells[0], off = !by.edit, wide = g.columns.length, high = g.rows.length;
    const n = (id, label, title, value, max, put) => Kit.number({ id, label, title, value, min: 1, max: Math.max(1, max), digits: 0, ids: `${c.id} ${id}`, off, late: true, onset: (v) => G.place(grid, c.id, put(Math.round(v))) });
    const side = (key, all, title) => { const own = one(cells, (x) => x[key]), now = own === 'auto' ? calm(g.items[key]) : own; return Kit.segments(all.map(([value, icon, t]) => ({ value, icon, title: t })), now, (v) => G.cell(grid, ids, { [key]: v === own ? 'auto' : v }), { off, title }); }, apart = cells.some((x) => x.h !== 'auto' || x.v !== 'auto');
    const way = one(cells, (x) => x.mode), split = cells.some((x) => x.rows > 1 || x.columns > 1), merge = a.chosen && ids.length > 1 && G.canMerge(grid, ids);
    return by.part(c ? 'Cell' : `${ids.length} cells`, null, c && [by.line('at', n('column', 'C', 'Column', c.column, wide - c.columns + 1, (column) => ({ column })), n('row', 'R', 'Row', c.row, high - c.rows + 1, (row) => ({ row }))), by.line('span', n('columns', '↔', 'Columns it covers', c.columns, wide - c.column + 1, (columns) => ({ columns })), n('rows', '↕', 'Rows it covers', c.rows, high - c.row + 1, (rows) => ({ rows })))],
      by.line('sit', side('h', ACROSS, 'Align horizontally'), side('v', DOWN, 'Align vertically'), apart && by.edit && ib('undo', 'Align as the grid does', () => G.cell(grid, ids, { h: 'auto', v: 'auto' }))),
      by.line('way', h('div', { class: 'both' }, Kit.select({ id: 'way', title: 'How it finds its place', off, value: way, options: WAYS.map(([value, label]) => ({ value, label, off: value !== way && ((value === 'area' && !c && !merge) || (value === 'auto' && !G.canAuto(grid, ids))) })), onset: (v) => v !== way && G.mode(grid, ids, v) }))),
      c && c.mode === 'area' && by.line('name', h('div', { class: 'both' }, Kit.text({ id: 'name', title: 'Name of the area', tip: 'Name of the area', placeholder: 'Name', value: c.name, off, onset: (t) => G.name(grid, c.id, t) }))),
      by.edit && (merge || split) && h('div', { class: 'across', key: 'join' }, merge ? button('Merge cells', () => G.merge(grid, ids), { wide: true }) : button(c ? 'Split cell' : 'Split cells', () => G.split(grid, ids), { wide: true })));
  }

  // ---- The section "Layout guide" -----------------------------------------------------------------------------------------------------
  const KINDS = { square: 'Squares', column: 'Columns', row: 'Rows' }, SIDES = { column: [['stretch', 'Stretch'], ['left', 'Left'], ['center', 'Center'], ['right', 'Right']], row: [['stretch', 'Stretch'], ['left', 'Top'], ['center', 'Center'], ['right', 'Bottom']] };
  const say = (g) => (g.type === 'square' ? `Squares of ${+g.size.toFixed(2)}` : g.count ? count(g.count, g.type) : KINDS[g.type]), look = (g) => ({ type: 'solid', color: g.color, opacity: g.opacity });
  /** All settings of one guide, in a window beside the panel. */
  function settings(node, ids, i, by) {
    const total = G.guides.read(ids)?.length, find = () => { const l = G.guides.read(ids); return Array.isArray(l) && l.length === total ? l[i] ?? null : null; }, put = (v) => G.guides.set(ids, i, v); let picker = null, box = null; const again = () => Kit.float?.at === node && Kit.float.redraw();
    const toggle = () => { if (picker) { picker.stop(); picker = null; } else picker = Color.part({ paint: () => { const g = find(); return g && look(g); }, kinds: ['solid'], onset: (p) => put({ color: p.color, opacity: p.opacity }), redraw: again }); again(); };
    const n = (id, title, value, key, more) => Kit.number({ id, title, value, min: 0, ids: `${by.key} guide ${i} ${key}`, onset: (v) => put({ [key]: v }), ...more }), open = (id, title, value, key, more, begin) => by.within(n(id, title, value, key, more), value == null ? 'Auto' : null, `${title}: ${value == null ? 'automatic' : 'a number'}`, [{ label: 'Automatic', checked: value == null, run: () => put({ [key]: null }) }, { label: 'A number', checked: value != null, run: () => value == null && put({ [key]: begin }) }]);
    by.float(node, 'Layout guide', () => {
      const g = find(); if (!g) return null; picker?.follow(); const side = g.type !== 'square' && SIDES[g.type];
      return [g.type === 'square' ? named('size', 'Size', n('size', 'Size', g.size, 'size', { min: 0.01 })) : named('count', 'Count', open('count', 'Count', g.count, 'count', { min: 1, max: 1000, digits: 0 }, 12)),
        named('color', 'Color', h('div', { class: 'paint' }, h('button', { type: 'button', class: 'swatch', key: 'swatch', style: 'background:' + Color.css(look(g)), 'aria-label': 'Color of the guide', 'aria-expanded': String(!!picker), 'data-tip': 'Choose a color', onclick: toggle }), Kit.text({ id: 'hex', title: 'Hex', mono: true, value: g.color.slice(1).toUpperCase(), onset: (t) => { const c = Color.parse(t); if (c) put({ color: c.color, ...(c.opacity != null && c.opacity !== 1 ? { opacity: c.opacity } : {}) }); } }), Kit.number({ id: 'opacity', title: 'Opacity', value: g.opacity, by: 100, unit: '%', min: 0, max: 1, digits: 0, ids: `${by.key} guide ${i} opacity`, onset: (opacity) => put({ opacity }) }))), picker && h('div', { key: 'picker', class: 'under' }, picker.view()),
        side && [named('side', 'Type', Kit.select({ title: 'Where they stand', value: g.side, options: side.map(([value, label]) => ({ value, label })), onset: (v) => put({ side: v }) })), named('width', g.type === 'row' ? 'Height' : 'Width', open('width', g.type === 'row' ? 'Height' : 'Width', g.width, 'width', { min: 0.01 }, 60)), g.side !== 'center' && named('margin', 'Margin', n('margin', 'Margin', g.margin, 'margin')), named('gutter', 'Gutter', n('gutter', 'Gutter', g.gutter, 'gutter'))]];
    }, { width: 256, closed: () => picker?.stop() });
  }
  function guides(s, by) {
    if (!s.types.every((t) => t === 'frame')) return null; const ids = s.ids, all = G.guides.read(ids); if (!all) return null;
    const add = () => { G.guides.add(ids); if (!Engine.option('display-guides')) Engine.setOption('display-guides', true); }; if (all !== M && !all.length) return by.empty('Layout guide', 'Add layout guide', add);
    return by.part('Layout guide', by.edit && ib('plus', 'Add layout guide', add), all === M ? by.note('These frames have different layout guides.') : all.map((g, i) => h('div', { class: cls('prop', !g.shown && 'pale'), key: 'guide' + i },
      Kit.select({ title: 'Layout guide', off: !by.edit, value: g.type, shown: say(g), options: Object.entries(KINDS).map(([value, label]) => ({ value, label })), onset: (type) => type !== g.type && G.guides.set(ids, i, { type }) }),
      by.edit && h('div', { class: 'end' }, ib('sliders', 'Settings of this guide', (n) => settings(n, ids, i, by)), ib(g.shown ? 'eye' : 'eye-off', g.shown ? 'Hide' : 'Show', () => G.guides.set(ids, i, { shown: !g.shown })), ib('minus', 'Remove', () => G.guides.remove(ids, i))))));
  }

  // ---- While cells are edited on the canvas ----------------------------------------------------------------------------------------------
  const strip = document.createElement('div'); let on = false; strip.className = 'viewing'; strip.setAttribute('role', 'status');
  /** A bar in the place of the toolbar. It is also what ends the editing when another layer is chosen, or when this person may not change the file any more. */
  function bar(names) {
    let id = G.editing(); if (id && (!Engine.canEdit() || (names?.has('selection') && Engine.selection().length && !Engine.selection().includes(id)))) { G.leave(); id = null; }
    if (!id) { if (on) { on = false; Shell.ui.classList.remove('cells'); strip.remove(); } return; } on = true; Shell.ui.classList.add('cells');
    Kit.draw(strip, [h('span', { key: 'what', class: 'cut' }, `Editing the cells of "${Engine.row(id)?.name ?? ''}"`), h('span', { key: 'does', class: 'does' }, button('Done', () => G.leave()))]); if (!strip.isConnected) Shell.ui.append(strip);
  }
  Engine.on('edition shapes selection rights', bar);
  /** Our menu for a right click on a column, a row or a cell. `closed` runs when it is gone; false when there is nothing to offer. */
  function menu(at, closed) {
    const m = G.menu(), items = m && Engine.canEdit() && (m.kind === 'track' ? trackItems(m.id, m.axis, m.index, true) : cellItems(m.id, m.cells)); if (!items) return false; Kit.menu(at, items, { width: 232, closed }); return true;
  }
  function cellItems(id, ids) {
    const cells = G.read(id)?.cells.filter((c) => ids.includes(c.id)) ?? [], its = cells.reduce((n, c) => n + c.layers.length, 0), many = cells.length > 1, copy = G.inCopy(id); if (!cells.length) return null;
    return [many && { label: 'Merge cells', off: !G.canMerge(id, ids), run: () => G.merge(id, ids) }, cells.some((c) => c.rows > 1 || c.columns > 1) && { label: many ? 'Split cells' : 'Split cell', run: () => G.split(id, ids) }, !copy && { label: many ? 'Create frame in these cells' : 'Create frame in this cell', off: many && !G.canMerge(id, ids), run: () => G.press('frame') },
      cells.some((c) => c.mode !== 'auto') && { label: 'Place automatically', off: !G.canAuto(id, ids), run: () => G.mode(id, ids, 'auto') }, '-', its > 0 && !copy && { label: `Delete ${count(its, 'layer')}`, key: 'del', danger: true, run: () => G.empty(id, ids) }];
  }
  /** Delete empties the chosen cells. To the engine the grid itself is the chosen layer, and it would delete that. */
  function key(k) { const cut = k === 'mod+x', id = (cut || k === 'delete' || k === 'backspace') && G.editing(); if (!id) return false; if (cut) { Kit.toast('Cells cannot be cut. Press Done first, then cut the layer.'); return true; } const ids = G.chosen(); if (ids.length && G.inCopy(id)) Kit.toast('An instance cannot lose layers.', { bad: true }); else if (ids.length) G.empty(id, ids); return true; }

  return { layout, lines, cell, guides, menu, key };
})();
