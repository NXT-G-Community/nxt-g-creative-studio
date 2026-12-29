// Auto layout as a grid: `Engine.grid`, and the layout guides of a frame: `Engine.grid.guides`.
//
// A grid is a frame with columns, rows and cells. Columns and rows are counted from 0 here, cells from 1, as the engine
// does. A cell holds one layer at most. Cells that are 'auto' are filled one after the other, in the direction of the grid;
// a 'manual' one keeps its place, and an 'area' is a manual one with a name. Horizontal is always `h` (the engine says
// "justify"), vertical `v` ("align"): `items` is where layers sit in their cells, `content` is where the columns and rows
// go when they do not fill the frame.
//
// Some of the engine's own events live in a part of it that cannot be reached. Moving a column, merging and choosing cells
// are therefore written here with its public pieces; duplicating a column and making a frame in a cell press the entry
// of its own right-click menu, which is there, but hidden, as long as ours is open.
Engine.grid = (() => {
  const { get, S, kw, event, emit, find, core, map, list, word, vec, setOf, uuid, ids, patch, raw, objects, pageOf, now, change, slice, needs, started, say, DW } = Engine._, M = Engine.MIXED;
  const L = 'shape_layout$', MAKE = `${DW}${L}create_layout_from_id`, DROP = `${DW}${L}remove_layout_track`, REST = '$cljs$0core$0IFn$0_invoke$0arity$0variadic$$', PURE = '$app$common$types$shape$layout$', FIT = PURE + 'fix_child_sizing', COPIED = '$app$common$types$container$has_any_copy_parent_QMARK_', DATA = '$potok$v2$core$data_event', PARAMS = '$app$common$types$grid$default_grid_params';
  needs(MAKE, DROP, FIT, PURE + 'assign_cells', PURE + 'resize_cell_area', COPIED, DATA, PARAMS, ...['add_layout_track', 'change_layout_track', 'change_grid_direction', 'update_grid_cells', 'change_cells_mode'].map((n) => DW + L + n), ...['edition$start_edition_mode', 'grid_layout$editor$clean_selection', 'shapes$delete_shapes'].map((n) => DW + n), '$cljs$core$vals');
  const { together, begin, end } = Engine, may = () => Engine.canEdit(), isGrid = (id) => word(get(raw(id), 'layout')) === 'grid', CELLS = 'layout-grid-cells', KEY = { column: 'layout-grid-columns', row: 'layout-grid-rows' }, MANY = { column: 'columns', row: 'rows' };
  /** The two functions with named options at their end take those as a map of the engine. */
  const make = (id, type, measure) => emit(Engine._.app[MAKE + REST](uuid(id), kw(type), map({ 'from-frame?': true, 'calculate-params?': measure })));
  /** Lets the engine lay these frames out again. Its own events do that by themselves, `change` does not. */
  const reflow = (which) => emit(find(DATA, 2)(kw('layout/update'), map({ ids: ids(which) })));

  // ---- Reading ----------------------------------------------------------------------------------------------------------
  const track = (t) => ({ type: word(get(t, 'type')) ?? 'flex', value: get(t, 'value') }), places = (v) => word(v) ?? 'stretch';
  const cellOut = (c) => ({ id: String(get(c, 'id')), row: get(c, 'row'), column: get(c, 'column'), rows: get(c, 'row-span') ?? 1, columns: get(c, 'column-span') ?? 1, mode: word(get(c, 'position')) ?? 'auto', name: get(c, 'area-name') ?? '', h: word(get(c, 'justify-self')) ?? 'auto', v: word(get(c, 'align-self')) ?? 'auto', layers: list(get(c, 'shapes')).map(String) });
  /** What is said of the whole grid: {dir, items: {h, v}, content: {h, v}}. */
  const about = (s) => ({ dir: word(get(s, 'layout-grid-dir')) ?? 'row', items: { h: word(get(s, 'layout-justify-items')) ?? 'start', v: word(get(s, 'layout-align-items')) ?? 'start' }, content: { h: places(get(s, 'layout-justify-content')), v: places(get(s, 'layout-align-content')) } });
  /** Everything about one grid, its cells row by row. Null when the layer is no grid. */
  function read(id) {
    if (!isGrid(id)) return null; const s = raw(id);
    return { id, ...about(s), columns: list(get(s, KEY.column)).map(track), rows: list(get(s, KEY.row)).map(track), cells: list(core('vals', get(s, CELLS))).map(cellOut).sort((a, b) => a.row - b.row || a.column - b.column) };
  }
  /** Several grids as one, without their columns, rows and cells. */
  function shared(which) {
    const all = which.filter(isGrid).map((id) => about(raw(id))), same = (fn) => (all.every((g) => fn(g) === fn(all[0])) ? fn(all[0]) : M); if (!all.length || all.length < which.length) return null;
    return { dir: same((g) => g.dir), items: { h: same((g) => g.items.h), v: same((g) => g.items.v) }, content: { h: same((g) => g.content.h), v: same((g) => g.content.v) } };
  }
  /** The cells these layers sit in: {grid, cells}, in the order of the layers. Null when they are not all in cells of one grid; a layer that floats above it is in none. */
  function cellsOf(which) {
    const grid = which.length ? String(get(raw(which[0]), 'parent-id') ?? '') : ''; if (!grid || !isGrid(grid) || !which.every((id) => { const s = raw(id); return s && String(get(s, 'parent-id')) === grid && !get(s, 'layout-item-absolute'); })) return null;
    const by = new Map(); for (const c of list(core('vals', get(raw(grid), CELLS)))) for (const k of list(get(c, 'shapes'))) by.set(String(k), c); return which.every((id) => by.has(id)) ? { grid, cells: which.map((id) => cellOut(by.get(id))) } : null;
  }
  /** In an instance layers can be neither added nor taken out. */
  const inCopy = (id) => { const s = raw(id); return !!s && (!!get(s, 'shape-ref') || !!find(COPIED, 2)(objects(), s)); };
  const reaches = (c, axis, i) => { const from = axis === 'column' ? c.column : c.row, span = axis === 'column' ? c.columns : c.rows; return from <= i + 1 && i + 1 < from + span; };
  /** The layers that touch a column or a row. */
  const layersIn = (id, axis, i) => (read(id)?.cells ?? []).filter((c) => reaches(c, axis, i)).flatMap((c) => c.layers);
  /** True when the layers of a column or a row find another free cell once it is gone. When they do not, the engine adds a new one for them. */
  function room(id, axis, i) {
    const all = read(id)?.cells ?? [], goes = (c) => reaches(c, axis, i) && (axis === 'column' ? c.columns : c.rows) === 1, n = all.filter(goes).reduce((k, c) => k + c.layers.length, 0); return n <= all.filter((c) => !goes(c) && !c.layers.length).length;
  }
  /** How many pixels a column or a row takes now, when that follows from the numbers alone; null when it depends on what is in it. */
  function pixels(id, axis, i) {
    const s = raw(id), side = axis === 'column', all = read(id)?.[MANY[axis]] ?? [], t = all[i], pad = (k) => get(s, 'layout-padding', k) ?? 0; if (!t) return null; if (t.type === 'fixed') return t.value;
    if (t.type !== 'flex' || word(get(s, `layout-item-${side ? 'h' : 'v'}-sizing`)) === 'auto' || all.some((x) => x.type === 'auto' || x.type === 'percent')) return null;
    const free = (get(s, 'selrect', side ? 'width' : 'height') ?? 0) - (side ? pad('p2') + pad('p4') : pad('p1') + pad('p3')) - (get(s, 'layout-gap', side ? 'column-gap' : 'row-gap') ?? 0) * (all.length - 1) - all.reduce((n, x) => n + (x.type === 'fixed' ? x.value : 0), 0), parts = all.reduce((n, x) => n + (x.type === 'flex' ? x.value : 0), 0);
    return free > 0 && parts > 0 ? Math.round((free * t.value) / parts) : null;
  }

  // ---- The grid editor on the canvas ----------------------------------------------------------------------------------------
  const EDITED = 'workspace-grid-edition', edited = (s) => get(s, 'workspace-local', 'edition');
  /** Which grid is being edited on the canvas, or null. */
  const editing = () => { const e = edited(now()), id = e && String(e); return id && isGrid(id) ? id : null; };
  slice('cells', (s) => { const e = edited(s); return e ? get(s, EDITED, e, 'selected') : null; }); // only these: what the pointer is over changes all the time
  function edit(id) { if (!isGrid(id) || !may() || get(raw(id), 'blocked') || get(raw(id), 'hidden')) return false; if (Engine.selection().join() !== id) Engine.select([id]); return emit(event('edition$start_edition_mode', uuid(id))); }
  const leave = () => editing() != null && emit(event('edition$clear_edition_mode'));
  /** The cells that are chosen in the grid being edited. */
  function chosen() { const id = editing(); if (!id) return []; const cells = get(raw(id), CELLS); return list(S(EDITED, uuid(id), 'selected')).filter((c) => core('get', cells, c)).map(String); }
  function put(m, [k, ...rest], v) { const key = typeof k === 'string' ? kw(k) : k; return core('assoc', m ?? map({}), key, rest.length ? put(get(m, key), rest, v) : v); }
  function choose(cells) { const id = editing(); return !!id && emit((s) => put(s, [EDITED, uuid(id), 'selected'], setOf(cells.map(uuid)))); }
  /** After an undo the frame may be no grid any more, or be gone: then there is nothing left to edit. */
  let last = null;
  started(() => Engine.on('edition shapes', () => { const e = edited(now()), id = e && String(e); if (id && id === last && !isGrid(id)) { last = null; emit(event('edition$clear_edition_mode')); } else last = editing(); }));

  // ---- Making a grid, and back ----------------------------------------------------------------------------------------------
  const THREE = ['start', 'center', 'end'], near = (v) => (THREE.includes(word(v)) ? word(v) : 'start');
  /** Where the content sits, said the same way for every kind of layout. */
  function sits(s) { const across = near(get(s, 'layout-align-items')), along = near(get(s, 'layout-justify-content')); if (word(get(s, 'layout')) === 'grid') return { h: near(get(s, 'layout-justify-items')), v: across }; return /^column/.test(word(get(s, 'layout-flex-dir')) ?? 'row') ? { h: across, v: along } : { h: along, v: across }; }
  const KEPT = ['layout-gap', 'layout-padding', 'layout-padding-type', 'applied-tokens'], keep = (s) => Object.fromEntries(KEPT.map((k) => [k, get(s, k) ?? undefined]));
  const bare = (s) => word(get(s, 'layout-flex-dir'))?.split('-')[0] ?? null;
  /** The layers of a frame in the order they lie in, as they will stand in the layout: the engine puts the topmost layer first. */
  function inOrder(s, dir) { const middle = (k) => { const b = get(raw(String(k)), 'selrect'); return dir === 'row' ? (get(b, 'x') ?? 0) + (get(b, 'width') ?? 0) / 2 : (get(b, 'y') ?? 0) + (get(b, 'height') ?? 0) / 2; }; return vec(list(get(s, 'shapes')).map((k) => [k, middle(k)]).sort((a, b) => b[1] - a[1]).map(([k]) => k)); }
  /**
   * What auto layout these frames have: 'grid', 'row', 'column', or null for none. The gaps, the padding with their tokens,
   * and where the content sits stay. Without a layout before, all of it is measured from where the layers lie. One step of undo.
   */
  function turn(which, to) {
    which = [].concat(which).filter((id) => word(get(raw(id), 'type')) === 'frame'); if (!which.length || !may()) return false; const done = (id) => { const s = raw(id), l = word(get(s, 'layout')); return to === 'grid' ? l === 'grid' : l === 'flex' && bare(s) === to; };
    if (!to) { which = which.filter((id) => get(raw(id), 'layout')); return which.length > 0 && Engine.set(which, { layout: null }); }
    which = which.filter((id) => !done(id)); if (!which.length) return true; begin();
    try {
      for (const id of which) {
        const s = raw(id), from = word(get(s, 'layout')), at = sits(s), held = keep(s); if (from === 'flex' && to !== 'grid') { Engine.set(id, { layout: { dir: to + (/-reverse$/.test(word(get(s, 'layout-flex-dir'))) ? '-reverse' : '') } }); continue; }
        const seen = list(get(s, 'shapes')).map(String).filter((k) => !get(raw(k), 'hidden')), loose = seen.filter((k) => get(raw(k), 'layout-item-absolute')), veil = (v) => to === 'grid' && loose.length > 0 && loose.length < seen.length && emit(event('shapes$update_shapes', ids(loose), (k) => patch(k, { hidden: v }), map({ 'ignore-touched': true }))); // the engine measures what floats above the layout too, but not what is hidden
        veil(true); make(id, to === 'grid' ? 'grid' : 'flex', !from || to === 'grid'); veil(null);
        if (to === 'grid') { if (from) change([id], (f) => patch(f, { ...held, 'layout-justify-items': kw(at.h), 'layout-align-items': kw(at.v), 'layout-flex-dir': null, 'layout-wrap-type': null }), 'none'); }
        else if (from) change([id], (f) => patch(f, { ...held, 'layout-flex-dir': kw(to), 'layout-align-items': kw(to === 'row' ? at.v : at.h), 'layout-justify-content': kw(to === 'row' ? at.h : at.v), 'layout-justify-items': null, 'layout-grid-dir': null, 'layout-grid-cells': null, 'layout-grid-rows': null, 'layout-grid-columns': null }), 'none');
        else change([id], (f) => { // the engine measured the way they lie now: its gap is that of the other direction then
          const same = bare(f) === to, r = get(f, 'layout-gap', 'row-gap') ?? 0, c = get(f, 'layout-gap', 'column-gap') ?? 0, still = inCopy(id);
          return patch(f, { 'layout-flex-dir': same && still ? undefined : kw(to + (still && /-reverse$/.test(word(get(f, 'layout-flex-dir'))) ? '-reverse' : '')), 'layout-gap': same ? undefined : map({ 'row-gap': c, 'column-gap': r }), shapes: still ? undefined : inOrder(f, same || bare(f) == null ? to : bare(f)) });
        });
        const kids = list(get(raw(id), 'shapes')).map(String).filter((k) => ['layout-item-h-sizing', 'layout-item-v-sizing'].some((a) => word(get(raw(k), a)) === 'fill')); if (from && kids.length) change(kids, (k) => find(FIT, 3)(objects(), map({}), k)); // in a frame that hugs, not every layer can fill
        reflow([id]);
      }
    } catch (e) { say(e); return false; } finally { end(); } return true;
  }
  /** `{dir, items: {h, v}, content: {h, v}}`: only what is given is another. */
  function set(which, v) {
    which = [].concat(which).filter(isGrid); if (!which.length || !may()) return false; const o = {}; for (const [k, h, w] of [['items', 'layout-justify-items', 'layout-align-items'], ['content', 'layout-justify-content', 'layout-align-content']]) { if (v[k]?.h) o[h] = kw(v[k].h); if (v[k]?.v) o[w] = kw(v[k].v); }
    return together(() => { if (v.dir) emit(event(L + 'change_grid_direction', ids(which), kw(v.dir))); if (Object.keys(o).length) emit(event(L + 'update_layout', ids(which), map(o))); return true; });
  }

  // ---- Columns and rows -------------------------------------------------------------------------------------------------------
  const START = { flex: 1, percent: 20, fixed: 100, auto: null }, able = (id) => isGrid(id) && may(), trackIn = (t) => { const value = t.type === 'auto' ? null : Math.max(t.type === 'flex' ? 0.01 : 0, t.value ?? START[t.type]); return map({ type: kw(t.type), value }); };
  /** Without `at` it comes last. */
  const add = (id, axis, at, t = { type: 'flex', value: 1 }) => able(id) && emit(at == null ? event(L + 'add_layout_track', ids([id]), kw(axis), trackIn(t)) : event(L + 'add_layout_track', ids([id]), kw(axis), trackIn(t), at));
  /** Its size: {type: 'flex' | 'auto' | 'fixed' | 'percent', value}. Another type without a value begins with a usual one. */
  const size = (id, axis, i, t) => able(id) && !!read(id)[MANY[axis]][i] && emit(event(L + 'change_layout_track', ids([id]), kw(axis), i, trackIn(t)));
  /** Takes a column or a row out. The layers in it move to other cells; `withLayers` deletes them too, which an instance does not allow. */
  function remove(id, axis, i, withLayers) {
    const g = able(id) && read(id), all = g && g[MANY[axis]]; if (!all || !all[i] || all.length < 2 || (withLayers && inCopy(id))) return false; const cells = chosen();
    const ok = emit(Engine._.app[DROP + REST](ids([id]), kw(axis), i, map({ 'with-shapes?': !!withLayers }))); if (cells.length && editing() === id) emit(event('grid_layout$editor$clean_selection', uuid(id))); return ok;
  }
  /** Where each column or row is after one has moved. Null when a cell that covers several would be torn apart. */
  function moved(g, axis, from, to) {
    const to1 = (n) => (n === from + 1 ? to + 1 : from < to ? (n > from + 1 && n <= to + 1 ? n - 1 : n) : n >= to + 1 && n < from + 1 ? n + 1 : n), out = new Map();
    for (const c of g.cells) { const a = axis === 'column' ? c.column : c.row, span = axis === 'column' ? c.columns : c.rows, now1 = Array.from({ length: span }, (_, i) => to1(a + i)), low = Math.min(...now1); if (Math.max(...now1) - low !== span - 1) return null; if (low !== a) out.set(c.id, low); }
    return out;
  }
  const canMove = (id, axis, from, to) => { const g = read(id); return !!g && from !== to && !!g[MANY[axis]][from] && !!g[MANY[axis]][to] && !!moved(g, axis, from, to); };
  /** Moves a column or a row with everything in it to another place. */
  function move(id, axis, from, to) {
    if (!able(id) || !canMove(id, axis, from, to)) return false; const cells = moved(read(id), axis, from, to), key = kw(axis);
    return together(() => { const ok = change([id], (s) => {
      const all = list(get(s, KEY[axis])), [one] = all.splice(from, 1); all.splice(to, 0, one); let m = get(s, CELLS);
      for (const [c, n] of cells) { const k = uuid(c), was = core('get', m, k); if (was) m = core('assoc', m, k, core('assoc', was, key, n)); } return patch(s, { [KEY[axis]]: vec(all), [CELLS]: m });
    }); reflow([id]); return ok; });
  }

  // ---- Cells --------------------------------------------------------------------------------------------------------------------
  /** How cells hold their layer: {h, v} are 'start', 'center', 'end', or 'auto' for as the grid says. */
  function cell(id, which, { h, v }) { const o = {}, own = (x) => (x === 'auto' ? null : kw(x)); if (h) o['justify-self'] = own(h); if (v) o['align-self'] = own(v); return able(id) && emit(event(L + 'update_grid_cells', uuid(id), ids(which), map(o))); }
  /** Gives an area its name. An empty name is taken as "no name yet": the area stays. */
  const name = (id, one, text) => able(id) && emit(event(L + 'update_grid_cells', uuid(id), ids([one]), map({ 'area-name': text.trim().slice(0, 120) || null })));
  /** Every place of a grid belongs to one cell. Where a large cell was cut the engine leaves two on top of each other: the empty one goes. A place without any gets a cell. `first` is the cell that counts most. */
  function whole(s, first) {
    const cells = list(core('vals', get(s, CELLS))).map((c) => ({ c, o: cellOut(c) })).sort((a, b) => (b.o.id === first) - (a.o.id === first) || b.o.layers.length - a.o.layers.length), taken = new Set(); let m = get(s, CELLS);
    for (const { c, o } of cells) { const its = []; for (let y = 0; y < o.rows; y++) for (let x = 0; x < o.columns; x++) its.push(`${o.row + y}/${o.column + x}`); if (!o.layers.length && its.some((p) => taken.has(p))) m = core('dissoc', m, get(c, 'id')); else its.forEach((p) => taken.add(p)); }
    for (let y = 1; y <= list(get(s, KEY.row)).length; y++) for (let x = 1; x <= list(get(s, KEY.column)).length; x++) if (!taken.has(`${y}/${x}`)) { const n = find('$app$common$uuid$next', 0)(); m = core('assoc', m, n, map({ id: n, row: y, column: x, 'row-span': 1, 'column-span': 1, position: kw('auto'), 'align-self': kw('auto'), 'justify-self': kw('auto'), shapes: vec([]) })); }
    return patch(s, { [CELLS]: m });
  }
  /**
   * Puts a cell elsewhere, or makes it larger: {row, column, rows, columns}, counted from 1. Columns and rows that are missing are added; whatever was
   * there makes way, and two cells of the same size change places. The engine's own event would leave the layer in two cells when it goes to an earlier
   * place, because it pushes the others through the old one. So the layer is taken out for as long as its cell is on the way.
   */
  function place(id, one, to) {
    const g = able(id) && read(id), c = g && g.cells.find((x) => x.id === one); if (!c) return false; const n = {}; for (const k of ['row', 'column', 'rows', 'columns']) n[k] = Math.max(1, Math.round(to[k] ?? c[k])); const same = (a, b) => ['row', 'column', 'rows', 'columns'].every((k) => a[k] === b[k]); if (same(n, c)) return true;
    const other = n.rows === c.rows && n.columns === c.columns && g.cells.find((x) => same(x, n)), k = uuid(one), put = (s, key, o) => patch(s, { [CELLS]: core('assoc', get(s, CELLS), key, patch(core('get', get(s, CELLS), key), o)) }), held = { position: kw(c.mode === 'area' ? 'area' : 'manual') };
    return together(() => { const ok = change([id], (s) => {
      if (other) return put(put(s, k, { row: n.row, column: n.column, ...held }), uuid(other.id), { row: c.row, column: c.column }); const its = get(s, CELLS, k, 'shapes') ?? vec([]);
      return find(PURE + 'assign_cells', 2)(whole(put(find(PURE + 'resize_cell_area', 7)(put(s, k, { shapes: vec([]) }), c.row, c.column, n.row, n.column, n.rows, n.columns), k, { shapes: its, ...held }), one), objects());
    }); reflow([id]); return ok; });
  }
  /** False when the engine would not leave these cells to themselves: a cell only fills by itself when all the cells before it do. */
  function canAuto(id, which) {
    const g = read(id), order = g && (g.dir === 'column' ? [...g.cells].sort((a, b) => a.column - b.column || a.row - b.row) : g.cells); if (!g) return false; let need = Math.max(1, g.cells.filter((c) => which.includes(c.id)).reduce((n, c) => n + c.layers.length, 0));
    for (const c of order) { if (which.includes(c.id) || !c.layers.length) { if (!--need) return true; } else if (c.mode !== 'auto' || c.rows > 1 || c.columns > 1) return false; } return true;
  }
  /** 'auto' | 'manual' | 'area'. Several cells become ONE area, so they have to form a rectangle. */
  const mode = (id, which, m) => able(id) && emit(event(L + 'change_cells_mode', uuid(id), ids(which), kw(m)));
  /** The rectangle around cells, null when they do not fill it. */
  function box(id, which) {
    const all = (read(id)?.cells ?? []).filter((c) => which.includes(c.id)); if (!all.length) return null; const row = Math.min(...all.map((c) => c.row)), column = Math.min(...all.map((c) => c.column)), rows = Math.max(...all.map((c) => c.row + c.rows)) - row, columns = Math.max(...all.map((c) => c.column + c.columns)) - column;
    return all.reduce((n, c) => n + c.rows * c.columns, 0) === rows * columns ? { first: all.find((c) => c.row === row && c.column === column).id, row, column, rows, columns } : null;
  }
  const canMerge = (id, which) => new Set(which).size > 1 && !!box(id, which);
  function merge(id, which) { const b = canMerge(id, which) && box(id, which); return !!b && able(id) && together(() => { place(id, b.first, b); choose([b.first]); return emit(event('grid_layout$editor$clean_selection', uuid(id))); }); }
  /** Back to cells of one column and one row. The layer stays in the first of them. */
  const split = (id, which) => able(id) && together(() => { for (const c of which) { const was = read(id).cells.find((x) => x.id === c); if (was && (was.rows > 1 || was.columns > 1)) place(id, c, { rows: 1, columns: 1 }); } return true; });
  /** Deletes the layers in these cells, never the grid. */
  function empty(id, which) { const all = (read(id)?.cells ?? []).filter((c) => which.includes(c.id)).flatMap((c) => c.layers); return all.length > 0 && able(id) && !inCopy(id) && emit(event('shapes$delete_shapes', setOf(all.map(uuid)))); }

  // ---- The right-click menu of the grid editor ---------------------------------------------------------------------------------
  /** What was clicked: {kind: 'track', id, axis, index} or {kind: 'cells', id, cells}; null for everything else. */
  function menu() {
    const m = S('workspace-local', 'context-menu'), kind = m && word(get(m, 'kind')); if (kind === 'grid-track') return { kind: 'track', id: String(get(m, 'grid-id')), axis: word(get(m, 'type')), index: get(m, 'index') };
    return kind === 'grid-cells' ? { kind: 'cells', id: String(get(m, 'grid', 'id')), cells: list(get(m, 'cells')).filter((c) => c).map((c) => String(get(c, 'id'))) } : null;
  }
  /** Presses an entry of the engine's menu behind ours: 'duplicate' for a column or a row, 'frame' for cells. Call it at once, before the engine has taken its menu away. */
  function press(what) { const n = document.querySelectorAll('[data-testid="context-menu"] li[class*="menu-item"]')[{ duplicate: 0, frame: 1 }[what]]; if (!n) return false; n.click(); return true; }

  // ---- Layout guides: lines over a frame that help to place things ---------------------------------------------------------------
  // {type: 'square', size} or {type: 'column' | 'row', count, side: 'stretch' | 'left' | 'center' | 'right', width, margin, gutter}; both with `shown`, `color`
  // and `opacity`. No count: as many as fit. No width: as wide as fits. For rows, left and right are the top and the bottom.
  const guides = (() => {
    const colorOf = (p) => ({ color: (get(p, 'color', 'color') ?? get(p, 'color', 'value') ?? '#59b9e2').toLowerCase(), opacity: get(p, 'color', 'opacity') ?? 1 }), at = (id) => list(get(raw(id), 'grids'));
    const out = (g) => { const type = word(get(g, 'type')) ?? 'square', p = get(g, 'params'), base = { type, shown: get(g, 'display') !== false, ...colorOf(p) }; return type === 'square' ? { ...base, size: get(p, 'size') ?? 16 } : { ...base, count: get(p, 'size'), side: word(get(p, 'type')) ?? 'stretch', width: get(p, 'item-length'), margin: get(p, 'margin') ?? 0, gutter: get(p, 'gutter') ?? 0 }; };
    /** The guide a page begins with, or the engine's own when the page says nothing. */
    const first = (type) => out(map({ type: kw(type), params: get(pageOf(now()), 'default-grids', type) ?? get(Engine._.app[PARAMS + '$$'], type) }));
    const low = (n, least) => (n == null ? null : Math.max(least, n));
    function back(g, was) {
      const color = map({ color: g.color.toLowerCase(), opacity: Math.min(1, Math.max(0, g.opacity)) }), params = g.type === 'square' ? map({ size: low(g.size, 0.01), color }) : map({ size: g.count == null ? null : Math.max(1, Math.round(g.count)), type: kw(g.side), 'item-length': low(g.width, 0) || null, margin: low(g.margin ?? 0, 0), gutter: low(g.gutter ?? 0, 0), color });
      return patch(was ?? map({}), { type: kw(g.type), display: !!g.shown, params });
    }
    const own = (which) => [].concat(which).filter((id) => word(get(raw(id), 'type')) === 'frame'), write = (which, fn) => { const w = own(which); return w.length > 0 && may() && change(w, (s) => patch(s, { grids: vec(fn(list(get(s, 'grids')))) })); };
    const read1 = (id) => at(id).map(out);
    /** The guides of these frames. MIXED when they are not the same in all of them, null when one is no frame. */
    const readAll = (which) => { const w = own(which); if (!w.length || w.length < [].concat(which).length) return null; const all = w.map(read1), one = JSON.stringify(all[0]); return all.every((l) => JSON.stringify(l) === one) ? all[0] : M; };
    /** How wide twelve of them are in this frame. That is the size the engine begins with when their number is left open. */
    const usual = (id, g) => { const long = get(raw(id), 'selrect', g.type === 'column' ? 'width' : 'height') ?? 0; return Math.max(1, Math.round((long - (2 * g.margin - g.gutter) - 12 * g.gutter) / 12)); };
    /** Changes one of them. Columns and rows can be turned into each other and keep everything; a grid of squares begins anew. Neither number nor width would be nothing to draw: then the other gets a value. */
    function set1(which, i, v) {
      const w = own(which); return may() && together(() => { for (const id of w) write(id, (l) => l.map((o, k) => {
        if (k !== i) return o; const was = out(o), next = { ...was, ...v }; if (v.type && v.type !== was.type && (v.type === 'square' || was.type === 'square')) return back({ ...first(v.type), shown: was.shown }, null);
        if (next.type !== 'square' && !next.count && !next.width) { if ('count' in v) next.width = usual(id, next); else next.count = 12; } return back(next, o);
      })); return true; });
    }
    return { read: readAll, first, set: set1, add: (which, g = first('square')) => write(which, (l) => [...l, back(g, null)]), remove: (which, i) => write(which, (l) => l.filter((_, k) => k !== i)) };
  })();

  return { read, shared, cellsOf, inCopy, layersIn, room, pixels, editing, edit, leave, chosen, choose, turn, set, add, size, remove, canMove, move, cell, name, place, canAuto, mode, box, canMerge, merge, split, empty, menu, press, guides, START };
})();
