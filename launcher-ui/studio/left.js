// The panel at the left: the file with its save state, the pages, and the layers. The layer list keeps a flat list of the
// rows that are open and puts only the visible ones in the page, so it stays quick in files with 10,000 layers.
const Left = (() => {
  const { icon, iconButton, cls } = Kit, H = 24, STEP = 16, SPARE = 8, ROOT = () => Engine.ROOT, MAC = /Mac/.test(navigator.platform), clamp = (v, a, b) => Math.max(a, Math.min(b, v)), kept = (() => { try { return JSON.parse(localStorage.getItem('nx-left')) ?? {}; } catch { return {}; } })();
  let tab = 'file', folded = !!kept.folded, tall = kept.tall ?? 6 * H, find = null, writing = null, adding = null; // find: what is searched for, null when it is closed; writing: the name being changed; adding: the pages there were before a new one
  const opened = new Set(), redraw = () => panel.redraw(), keep = () => { try { localStorage.setItem('nx-left', JSON.stringify({ folded, tall })); } catch { /* private window */ } };
  const write = (kind, id) => { if (Engine.canEdit()) { writing = { kind, id }; redraw(); } }, written = (w) => { if (writing === w) { writing = null; redraw(); } };
  /** The field in which a name is changed: Enter and leaving save it, Escape does not. */
  const nameField = (value, title, set, onkey) => { const w = writing; return Kit.text({ id: `name ${w.kind} ${w.id}`, class: 'rename', title, value, focus: true, onset: (t) => t.trim() && set(t.trim()), onleave: () => written(w), onkey }); };

  // ---- The layer list ----------------------------------------------------------------------------------------------
  let rows = [], at = new Map(), deep = 0, stale = true, all = null, mine = null, wanted = null, moved = 0, anchor = null; // rows: {id, depth, up: index of the row it sits in}; mine: the choice made in this list; wanted: the row to bring into view
  function build() {
    stale = false; rows = []; deep = 0; at = new Map();
    if (find != null) { if (!all) { all = []; (function walk(id) { for (const k of Engine.children(id)) { all.push([k, Engine.row(k)?.name.toLowerCase() ?? '']); walk(k); } })(ROOT()); } const words = find.toLowerCase().split(/\s+/).filter(Boolean); if (words.length) for (const [id, name] of all) if (words.every((w) => name.includes(w))) rows.push({ id, depth: 0, up: -1 }); }
    else (function inside(parent, depth, up) { for (const id of Engine.children(parent)) { const i = rows.push({ id, depth, up }) - 1; if (depth > deep) deep = depth; if (opened.has(id)) inside(id, depth + 1, i); } })(ROOT(), 0, -1);
    rows.forEach((r, i) => at.set(r.id, i));
  }
  const again = () => { stale = true; redraw(); };
  const everything = (id, yes) => { const kids = Engine.children(id); if (kids.length) { yes ? opened.add(id) : opened.delete(id); for (const k of kids) everything(k, yes); } };
  const toggle = (id, deeply) => { const yes = !opened.has(id); if (deeply) everything(id, yes); else yes ? opened.add(id) : opened.delete(id); again(); };
  /** Opens what the layers sit in, and scrolls to the first of them. */
  function reveal(ids, scroll = true) { for (const id of ids.slice(0, 200)) for (const p of Engine.parents(id)) if (!opened.has(p)) { opened.add(p); stale = true; } if (scroll) wanted = ids[0] ?? null; }
  const pick = (ids) => { mine = ids.join(); Engine.select(ids); }, moving = () => performance.now() - moved < 500;

  const TYPES = { rect: 'rectangle', circle: 'ellipse', path: 'pen', bool: 'boolean', svg: 'image' };
  const kind = (r) => (r.component === 'main' || r.variants ? 'component' : r.head ? 'instance' : r.mask ? 'mask' : r.layout === 'grid' ? 'flow-grid' : r.layout ? (r.dir?.startsWith('column') ? 'flow-column' : 'flow-row') : r.picture ? 'image' : TYPES[r.type] ?? r.type);
  let list = null, space = null, held = null, drop = null; // held: what the pointer holds; drop: where it would land
  const indent = (depth) => 4 + depth * STEP;
  function paint() {
    if (stale) build(); const high = list?.clientHeight; if (!high) return; // out of sight; the observer calls again
    const n = rows.length, slots = Math.ceil(high / H) + 2 * SPARE + 1, from = clamp(Math.floor(list.scrollTop / H) - SPARE, 0, Math.max(0, n - slots)), edit = Engine.canEdit(), chosen = new Set(Engine.selection()), seen = new Map(), out = [];
    const read = (id) => { if (!seen.has(id)) seen.set(id, Engine.row(id)); return seen.get(id); }, above = (i, test) => { for (let u = rows[i].up; u >= 0; u = rows[u].up) if (test(rows[u].id)) return true; return false; };
    const filled = (i) => (i < 0 || i >= n ? 0 : chosen.has(rows[i].id) ? 2 : above(i, (id) => chosen.has(id)) ? 1 : 0);
    list.drawn = Math.floor(list.scrollTop / H);
    // A row stays in its place in the page and gets other data: scrolling changes a few rows and moves none.
    for (let s = 0; s < slots; s++) {
      const i = from + ((s - (from % slots) + slots) % slots); if (i >= n) continue; const { id, depth } = rows[i], r = read(id); if (!r) continue; const f = filled(i), on = r.locked || r.hidden, inside = find != null && r.parent !== ROOT() ? read(r.parent)?.name : null;
      out.push(h('div', { key: s, class: cls('row', f === 2 ? 'on' : f && 'in', f && !filled(i - 1) && 'first', f && !filled(i + 1) && 'last', (r.component || r.variants) && 'comp', (r.hidden || above(i, (u) => read(u)?.hidden)) && 'faint', drop?.into === i && 'into'), style: `top:${i * H}px;padding-left:${indent(depth)}px`, role: 'treeitem', 'aria-selected': String(f === 2), 'aria-level': depth + 1, 'aria-expanded': r.kids && find == null ? String(opened.has(id)) : null, 'data-id': id },
        find != null ? null : r.kids ? h('button', { type: 'button', class: 'twist', tabindex: -1, 'data-do': 'open', 'aria-label': opened.has(id) ? 'Close' : 'Open' }, icon(opened.has(id) ? 'chevron-down' : 'chevron-right', 12)) : h('span', { class: 'twist' }),
        icon(kind(r)), h('span', { class: 'name' }, r.name), inside && h('span', { class: 'where' }, inside),
        (edit || on) && h('span', { class: cls('acts', on && 'some') }, h('button', { type: 'button', class: cls('ib small', r.locked && 'set'), tabindex: -1, disabled: !edit, 'data-do': 'locked', 'data-tip': r.locked ? 'Unlock' : 'Lock', 'aria-label': r.locked ? 'Unlock' : 'Lock' }, icon(r.locked ? 'lock' : 'unlock', 14)), h('button', { type: 'button', class: cls('ib small', r.hidden && 'set'), tabindex: -1, disabled: !edit, 'data-do': 'hidden', 'data-tip': r.hidden ? 'Show' : 'Hide', 'aria-label': r.hidden ? 'Show' : 'Hide' }, icon(r.hidden ? 'eye-off' : 'eye', 14)))));
    }
    const w = writing?.kind === 'layer' && at.has(writing.id) ? at.get(writing.id) : -1, name = w >= 0 && read(writing.id)?.writes;
    if (w >= 0) out.push(h('div', { key: 'name', class: 'over', style: `top:${w * H}px;left:${8 + indent(rows[w].depth) + (find == null ? 36 : 20)}px` }, nameField(name, 'Layer name', ((id) => (t) => Engine.set([id], { name: t }))(writing.id), (e, input) => { if (e.key !== 'Tab') return; e.preventDefault(); const next = rows[w + (e.shiftKey ? -1 : 1)]; input.blur(); if (next) rename(next.id); })));
    if (drop?.gap != null) out.push(h('div', { key: 'drop', class: 'drop', style: `top:${drop.gap * H}px;left:${8 + indent(drop.level) + 12}px` }));
    Kit.draw(list, h('div', { class: 'space', role: 'tree', 'aria-label': 'Layers', style: `height:${n * H}px;min-width:${deep > 5 ? 148 + deep * STEP : 0}px` }, out)); space = list.firstChild;
    if (wanted == null) return; const i = at.get(wanted); wanted = null; if (i == null) return; const y = i * H, x = indent(rows[i].depth), was = list.scrollTop;
    if (y < was || y + H > was + high) list.scrollTop = y - Math.round(high / 2) + H; if (x < list.scrollLeft || x > list.scrollLeft + list.clientWidth - 120) list.scrollLeft = x - 48; if (list.scrollTop !== was) { list.put = list.scrollTop; paint(); }
  }

  /** The row under the pointer, and whether it is at its icon. Counted, because during a drag every event belongs to the list. */
  function under(e) { const b = list.getBoundingClientRect(); if (!space || e.clientX - b.left > list.clientWidth || e.clientY - b.top > list.clientHeight) return null; const s = space.getBoundingClientRect(), i = Math.floor((e.clientY - s.top) / H), x = e.clientX - s.left - 8; return i < 0 || i >= rows.length ? { i: -1 } : { i, id: rows[i].id, icon: x < indent(rows[i].depth) + (find == null ? 34 : 18) }; }
  /** A layer and something inside it are never chosen together. */
  function press(e, i, id) {
    const chosen = Engine.selection(); late = null;
    const from = chosen.includes(anchor) ? anchor : chosen.find((c) => at.has(c)); // the choice may have been made on the canvas
    if (e.shiftKey && at.has(from)) { anchor = from; const a = at.get(from), ids = rows.slice(Math.min(a, i), Math.max(a, i) + 1).map((r) => r.id), took = new Set(ids); return pick(ids.filter((c) => !Engine.parents(c).some((p) => took.has(p)))); }
    anchor = id; if (e.metaKey || (e.ctrlKey && !MAC)) { const up = new Set(Engine.parents(id)); return pick(chosen.includes(id) ? chosen.filter((c) => c !== id) : [...chosen.filter((c) => !up.has(c) && !Engine.parents(c).includes(id)), id]); }
    if (!chosen.includes(id)) pick([id]); else if (chosen.length > 1) late = id; // the others are let go when it turns out not to be a drag
    if (find != null) Engine.act('zoomSelection');
  }
  let late = null, glide = 0;

  // Where a drag lands. Engine.move counts from the bottom and in the list as it is before the move, so "right under
  // `s`" is the place of `s` itself, and "on top" is the number of layers in there.
  const bottom = (parent) => Engine.children(parent).reverse();
  const fits = (parent) => (parent === ROOT() || Engine.row(parent)?.locked === false) && held.fits(parent);
  function landing(e) {
    const b = list.getBoundingClientRect(), n = rows.length; if (e.clientX > b.right + 24 || e.clientX < b.left - 24 || !n) return null;
    const y = (e.clientY - space.getBoundingClientRect().top) / H, i = clamp(Math.floor(y), 0, n - 1), part = clamp(y - i, 0, 1), over = Engine.row(rows[i].id); if (!over) return null;
    if ((over.type === 'frame' || over.type === 'group') && part > 0.25 && part < 0.75 && fits(over.id)) return { parent: over.id, index: over.kids, into: i };
    const gap = i + (part > 0.5 ? 1 : 0), up = rows[gap - 1], down = rows[gap]; if (!up) return { parent: ROOT(), index: Engine.children().length, gap, level: 0 };
    if (down && down.up === gap - 1) return fits(up.id) ? { parent: up.id, index: Engine.row(up.id).kids, gap, level: down.depth } : null;
    // The end of a group: the row above can be followed on its own level and on every level it closes.
    const low = down?.depth ?? 0, wish = clamp(held.depth + Math.round((e.clientX - held.x) / STEP), low, up.depth), levels = Array.from({ length: up.depth - low + 1 }, (_, k) => low + k).sort((p, q) => Math.abs(p - wish) - Math.abs(q - wish));
    for (const level of levels) { let s = up; while (s.depth > level) s = rows[s.up]; const parent = s.up < 0 ? ROOT() : rows[s.up].id; if (fits(parent)) return { parent, index: bottom(parent).indexOf(s.id), gap, level }; }
    return null;
  }
  function land({ parent, index }) {
    const now = bottom(parent), ids = [...held.ids].sort((a, b) => (at.get(b) ?? 0) - (at.get(a) ?? 0)); if (index === 0 && parent !== ROOT() && Engine.row(parent)?.mask && !held.set.has(now[0])) index = 1; // the bottom one is the mask and stays it
    const next = [...now.slice(0, index).filter((id) => !held.set.has(id)), ...ids, ...now.slice(index).filter((id) => !held.set.has(id))]; if (next.join() === now.join()) return; // it is there already
    if (parent !== ROOT()) opened.add(parent); mine = Engine.selection().join(); Engine.move(ids, parent === ROOT() ? null : parent, index); stale = true;
  }
  const aim = (e) => { held.e = e; const next = landing(e); if (next?.into !== drop?.into) { clearTimeout(held.rest); const r = next?.into != null ? rows[next.into].id : null; if (r && !opened.has(r) && Engine.row(r).kids) held.rest = setTimeout(() => { if (held && drop?.parent === r) { opened.add(r); stale = true; aim(held.e); } }, 700); } drop = next; paint(); };
  function slide() { if (!held?.ids || !glide) return (glide = 0); const was = list.scrollTop; list.scrollTop += glide; if (list.scrollTop !== was) aim(held.e); requestAnimationFrame(slide); }
  const letGo = () => { clearTimeout(held?.rest); held = drop = null; glide = 0; removeEventListener('keydown', leaveIt, true); list.classList.remove('dragging'); paint(); }, leaveIt = (e) => { if (e.key === 'Escape' && held?.ids) { e.preventDefault(); e.stopImmediatePropagation(); letGo(); } };

  function layers(node) {
    list = node; node.sync = paint; let lit = null; const light = (id) => { if (lit !== id) { lit = id; Engine.highlight(id); } };
    new ResizeObserver(paint).observe(node);
    node.addEventListener('scroll', () => { if (node.scrollTop !== node.put) moved = performance.now(); if (Math.abs(node.scrollTop / H - node.drawn) >= SPARE - 2) paint(); }, { passive: true });
    Kit.drag(node, {
      free: true,
      start: (e) => { late = null; if (e.target.closest('button, .over')) return null; const u = under(e); if (!u) return null; if (u.i < 0) { if (!e.shiftKey && Engine.selection().length) pick([]); return null; } press(e, u.i, u.id); return (held = { id: u.id, x: e.clientX, depth: rows[u.i].depth }); },
      move: (s, dx, dy, e) => {
        if (held !== s) return; if (!s.ids) { s.set = new Set(Engine.selection()); if (find != null || !Engine.canEdit() || !s.set.has(s.id)) { held = null; return; } s.ids = [...s.set].filter((id) => !Engine.parents(id).some((p) => s.set.has(p))); s.fits = Engine.fits(s.ids); addEventListener('keydown', leaveIt, true); node.classList.add('dragging'); light(null); }
        aim(e); const b = node.getBoundingClientRect(), to = e.clientY < b.top + H ? -6 : e.clientY > b.bottom - H ? 6 : 0; if (to && !glide) requestAnimationFrame(slide); glide = to;
      },
      end: (s) => { if (held === s && s.ids) { const d = drop; if (d) land(d); letGo(); } held = null; },
      click: () => { held = null; if (late) pick([late]); late = null; },
    });
    node.addEventListener('click', (e) => { const b = e.target.closest('button[data-do]'); if (!b) return; const id = b.closest('.row').dataset.id, what = b.dataset.do; if (what === 'open') return toggle(id, e.altKey); const chosen = Engine.selection(); Engine.set(chosen.includes(id) ? chosen : [id], { [what]: !Engine.row(id)[what] }); });
    node.addEventListener('dblclick', (e) => { if (e.target.closest('button, .over') || e.shiftKey || e.ctrlKey || e.metaKey) return; const u = under(e); if (!(u?.i >= 0)) return; if (u.icon) { pick([u.id]); Engine.act('zoomSelection'); } else rename(u.id); });
    node.addEventListener('contextmenu', (e) => { if (e.target.closest('.over')) return; e.preventDefault(); const u = under(e); if (!(u?.i >= 0)) return; if (!Engine.selection().includes(u.id)) { anchor = u.id; pick([u.id]); } Tools.layerMenu?.({ x: e.clientX, y: e.clientY }); });
    node.addEventListener('pointermove', (e) => { if (!e.buttons) light(under(e)?.id ?? null); }); node.addEventListener('pointerleave', () => light(null));
  }

  // ---- Pages -------------------------------------------------------------------------------------------------------
  const line = (p) => /^-+$/.test(p.name.trim());
  async function removePage(p) { if (await Kit.ask({ title: `Delete “${p.name}”?`, body: 'Everything on this page is deleted with it.', yes: 'Delete page', danger: true })) Engine.page.remove(p.id); }
  function addPage() { folded = false; adding = { were: new Set(Engine.pages().map((p) => p.id)), until: performance.now() + 5000 }; Engine.page.add(); }
  const pageMenu = (e, p, many) => { e.preventDefault(); if (Engine.canEdit()) Kit.menu({ x: e.clientX, y: e.clientY }, [{ label: 'Rename', run: () => write('page', p.id) }, { label: 'Delete', danger: true, off: !many, run: () => removePage(p) }]); };
  const pageRow = (p, many) => (writing?.kind === 'page' && writing.id === p.id ? h('div', { key: p.id, class: 'page' }, nameField(p.name, 'Page name', (t) => Engine.page.rename(p.id, t)))
    : h('div', { key: p.id, class: cls('page', p.current && 'on', line(p) && 'line'), role: line(p) ? 'separator' : 'option', 'aria-selected': line(p) ? null : String(p.current), onclick: () => { if (!p.current && !line(p)) Engine.page.open(p.id); }, ondblclick: () => write('page', p.id), oncontextmenu: (e) => pageMenu(e, p, many) }, line(p) ? h('hr') : h('span', { class: 'cut' }, p.name)));
  const most = (n) => Math.max(3 * H, Math.min(n * H, panel.node.clientHeight - 320));
  function grip(node) { Kit.drag(node, { free: true, start: () => ({ was: clamp(tall, 2 * H, most(Engine.pages().length)) }), move: (s, dx, dy) => { tall = clamp(s.was + dy, 2 * H, most(Engine.pages().length)); panel.now(); }, end: keep }); }
  function pages() {
    const l = Engine.pages(), cur = l.find((p) => p.current), many = l.length > 6;
    return h('div', { key: 'pages', class: 'sect' }, h('div', { class: 'cap' }, h('button', { type: 'button', class: 'fold', 'aria-expanded': String(!folded), onclick: () => { folded = !folded; keep(); redraw(); } }, h('b', null, 'Pages'), icon(folded ? 'chevron-right' : 'chevron-down', 12), folded && cur && h('span', { class: 'cut' }, cur.name)), Engine.canEdit() && iconButton('plus', 'Add page', addPage)),
      !folded && h('div', { class: cls('pages', many && 'scroll'), role: 'listbox', 'aria-label': 'Pages', style: many ? `height:${clamp(tall, 2 * H, most(l.length))}px` : null }, l.map((p) => pageRow(p, l.length > 1))), !folded && many && h('div', { key: 'grip', class: 'grip', use: grip }));
  }

  // ---- The panel ---------------------------------------------------------------------------------------------------
  const SAID = { saved: 'Saved', saving: 'Saving', error: 'Not saved yet' };
  function head() {
    const f = Engine.file(), s = Engine.saveState(), edit = Engine.canEdit();
    return h('header', { key: 'head' }, h('div', { class: 'top' }, h('button', { type: 'button', class: 'main', 'aria-label': 'Main menu', 'aria-haspopup': 'menu', 'data-tip': 'Main menu', onclick: (e) => Tools.mainMenu?.(e.currentTarget) }, icon('menu'), icon('chevron-down', 12)), h('span', { class: 'grow' }), iconButton('search', 'Find layers', () => (find == null ? search() : closeSearch()), { on: find != null || null }), iconButton('sidebar', 'Hide panels', () => Shell.toggle(), { key: 'mod+\\' })),
      writing?.kind === 'file' ? h('div', { key: 'write', class: 'title' }, nameField(f.name, 'File name', (t) => Engine.renameFile(t))) : h('div', { key: 'title', class: 'title cut', tabindex: edit ? 0 : null, ondblclick: () => write('file', f.id), onkeydown: (e) => { if (e.key === 'Enter') { e.preventDefault(); write('file', f.id); } } }, f.name),
      h('div', { class: cls('state', s === 'error' && edit && 'warn'), role: 'status' }, !Engine.ready() ? 'Opening' : edit ? SAID[s] : 'View only'));
  }
  const step = (d) => { if (stale) build(); if (!rows.length) return; const i = at.get(Engine.selection()[0]), id = rows[i == null ? (d > 0 ? 0 : rows.length - 1) : (i + d + rows.length) % rows.length].id; pick([id]); Engine.act('zoomSelection'); wanted = id; redraw(); };
  function searchBar() {
    if (stale) build(); const n = rows.length;
    return h('div', { key: 'find', class: 'sect find' }, h('div', { class: 'line' }, Kit.text({ id: 'find', title: 'Find layers', placeholder: 'Find on this page', lead: icon('search', 14), focus: true, value: find, ontype: (t) => { find = t; list.scrollTop = 0; again(); }, onkey: (e, input) => { if (e.key === 'Escape') closeSearch(); else if (e.key === 'Enter' || e.key === 'ArrowDown' || e.key === 'ArrowUp') { e.preventDefault(); step(e.key === 'ArrowUp' || e.shiftKey ? -1 : 1); if (e.key === 'Enter') input.focus(); } } }), iconButton('close', 'Close search', closeSearch)),
      h('p', { role: 'status' }, !find.trim() ? 'Type the name of a layer.' : !n ? 'Nothing found.' : n === 1 ? '1 layer' : `${Kit.count(n)} layers`));
  }
  const TABS = [['file', 'File'], ['assets', 'Assets'], ['tokens', 'Tokens']], PARTS = { assets: Assets, tokens: Tokens };
  /** Opens a tab. The other two are panels of their own, which only run while they can be seen. */
  function show(next) { if (Shell.closed()) Shell.toggle(); if (next === tab) return; if (find != null) closeSearch(); PARTS[tab]?.stop(); tab = next; if (stop) PARTS[tab]?.start(); redraw(); }
  function view() {
    const news = Engine.library.waiting(), tabs = h('nav', { key: 'tabs', role: 'tablist' }, TABS.map(([id, label]) => h('button', { type: 'button', role: 'tab', class: id === tab ? 'on' : '', 'aria-selected': String(id === tab), onclick: () => show(id) }, label)), (tab === 'assets' || news) && [h('span', { class: 'grow' }), iconButton('library', news ? 'Libraries. A newer version is ready' : 'Libraries', () => Libraries.open(), { tone: news && 'news' })]);
    if (PARTS[tab]) return [head(), tabs, Engine.ready() && Kit.hold(PARTS[tab])];
    if (stale) build();
    return [head(), tabs, find != null ? searchBar() : pages(), find == null && h('div', { key: 'layers cap', class: 'cap low' }, h('b', null, 'Layers')), find == null && !rows.length && Engine.ready() && h('p', { key: 'empty', class: 'empty' }, 'Nothing on this page yet.'), h('div', { key: 'layers', class: 'layers scroll', use: layers, data: null })];
  }

  function search() { show('file'); if (find == null) { find = ''; all = null; again(); } else panel.node.querySelector('.find input')?.focus(); }
  function closeSearch() { find = null; all = null; reveal(Engine.selection()); again(); }
  function rename(id = Engine.selection()[0]) { if (!id || !Engine.canEdit()) return; show('file'); if (find != null && !at.has(id)) { find = null; stale = true; } reveal([id]); if (!Engine.selection().includes(id)) { anchor = id; pick([id]); } write('layer', id); }

  const ON = 'file page shapes selection name pages save rights library', panel = Kit.panel({ name: 'left', on: ON, view });
  let stop = null, refresh = 0;
  /** Where a scrollbar takes room (Windows), it takes it from the margin at the right and not from the rows. */
  function measure() { const p = document.createElement('div'); p.className = 'scroll'; p.style.cssText = 'position:absolute;width:50px;height:50px;overflow-y:scroll'; panel.node.append(p); const w = p.offsetWidth - p.clientWidth; p.remove(); if (w) panel.node.style.setProperty('--room', Math.max(0, 8 - w) + 'px'); }
  /** Runs before the panel is drawn, because it is told of the same changes and listens first. */
  function heard(names) {
    if (names.has('file')) { opened.clear(); find = writing = adding = null; }
    if (names.has('file') || names.has('page')) { stale = true; all = null; mine = null; if (writing?.kind === 'layer') writing = null; if (list) list.scrollTop = list.put = 0; setTimeout(() => panel.node.querySelector('.page.on')?.scrollIntoView({ block: 'nearest' })); }
    if (names.has('pages') && adding) { const made = Engine.pages().find((p) => !adding.were.has(p.id)); if (made && performance.now() < adding.until) { Engine.page.open(made.id); write('page', made.id); } if (made) adding = null; }
    if (names.has('shapes')) { if (find == null) stale = true; else if (!refresh) refresh = setTimeout(() => { refresh = 0; all = null; again(); }, 400); if (rows.length && writing?.kind === 'layer' && !Engine.has(writing.id)) writing = null; }
    if (names.has('selection')) { const ids = Engine.selection(); if (ids.join() !== mine && find == null) reveal(ids, !moving()); mine = null; }
  }
  return { ...panel, start() { if (!stop) { stop = Engine.on(ON, heard); stale = true; all = null; reveal(Engine.selection()); measure(); PARTS[tab]?.start(); } panel.start(); redraw(); }, stop() { if (stop) PARTS[tab]?.stop(); stop?.(); stop = null; find = writing = adding = null; panel.stop(); }, show, rename, find: search, kind };
})();
