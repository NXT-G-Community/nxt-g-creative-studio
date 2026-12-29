// Components and styles in the Design tab: the sections for an instance, a main component and a variant set, the window in
// which an instance is swapped, and the lists of styles that the colour picker and Typography show.
// `Engine.library.about()` says what the chosen layers are. It keeps its answer, so the sections may be asked for on every redraw.
const Component = (() => {
  const L = Engine.library, M = Engine.MIXED, { icon, iconButton: ib, cls } = Kit, bad = (text) => Kit.toast(text, { bad: true });
  /** For everything that answers with the reason why it was not done. */
  const heed = (reason) => { if (reason) bad(reason); return !reason; }, shown = (value) => (value === M ? 'Mixed' : value === '' ? '(empty)' : value);
  function toMain(c) { const p = L.goToMain(c.file, c.id); if (p) Tabs.show(p); }

  // ---- Lists of which only the rows in view are drawn --------------------------------------------------------------------
  /** Rows one below the other: [{key, high, draw(props)}] get their `y`. */
  function stack(rows) { let y = 0; for (const r of rows) { r.y = y; y += r.high; } return rows; }
  /** The one an arrow key leads to: the next, or the nearest in the row above or below. */
  function beside(all, from, key) {
    if (key === 'ArrowLeft' || key === 'ArrowRight') return all[all.indexOf(from) + (key === 'ArrowRight' ? 1 : -1)]; const b = from.getBoundingClientRect(); let best = null, least = Infinity;
    for (const n of all) { const r = n.getBoundingClientRect(), far = key === 'ArrowDown' ? r.top - b.top : b.top - r.top; if (far < 8) continue; const d = far * 1000 + Math.abs(r.left - b.left); if (d < least) { least = d; best = n; } } return best;
  }
  /** data: {rows, high: how high the list may get, to: the row to begin at, name: the list starts at its top again when this changes}. */
  function shelf(node) {
    const space = document.createElement('div'); space.className = 'space'; node.append(space); let d = { rows: [] }, begun = false;
    const paint = () => {
      const { rows } = d, high = node.clientHeight || d.high || 0, from = node.scrollTop - 64, to = node.scrollTop + high + 64; let a = 0, b = rows.length; while (a < b) { const m = (a + b) >> 1; rows[m].y + rows[m].high <= from ? (a = m + 1) : (b = m); }
      const seen = []; for (; a < rows.length && rows[a].y < to; a++) seen.push(rows[a].draw({ key: rows[a].key, style: `top:${rows[a].y}px;height:${rows[a].high}px` })); Kit.draw(space, seen);
    };
    node.sync = (next) => { const again = d.name !== next.name, last = next.rows[next.rows.length - 1], tall = last ? last.y + last.high : 0; d = next; space.style.height = tall + 'px'; node.style.height = Math.min(tall, d.high) + 'px'; if (again && begun) node.scrollTop = 0; paint(); };
    new ResizeObserver(() => { if (!begun && node.clientHeight) { begun = true; const r = d.to; if (r && r.y + r.high > node.clientHeight) node.scrollTop = r.y - 48; } paint(); }).observe(node); // before it is on the page it cannot be scrolled
    node.addEventListener('scroll', paint, { passive: true });
    node.addEventListener('keydown', (e) => { if (!e.key.startsWith('Arrow') || e.target.dataset.go == null) return; const next = beside([...space.querySelectorAll('[data-go]')], e.target, e.key); if (next) next.focus(); else if (e.key === 'ArrowUp') node.parentNode.querySelector('input')?.focus(); e.preventDefault(); e.stopPropagation(); });
  }
  const list = (rows, name, to, high) => h('div', { class: 'shelf scroll', key: 'shelf', use: shelf, data: { rows, name, to, high } });
  /** The field above a list. Enter takes the first of what is found, the arrow key goes into the list. */
  const seek = (title, value, ontype, first) => Kit.text({ id: 'find', title, placeholder: title, lead: icon('search', 14), value, focus: true, ontype, onkey: (e, input) => {
    if (e.key === 'Enter' && value && !e.isComposing) first(); else if (e.key === 'ArrowDown') { e.preventDefault(); input.closest('.body').querySelector('[data-go]')?.focus(); } } });
  const wordsOf = (text) => text.toLowerCase().split(/\s+/).filter(Boolean), fits = (o, words) => { if (!words.length) return true; const name = L.full(o).toLowerCase(); return words.every((w) => name.includes(w)); };
  /** Entries of all libraries, by library and group: [{key, label, all}]. */
  function bunches(read, words) {
    const out = [];
    for (const l of L.libraries()) { if (!l.ready) continue; let last = null; for (const o of read(l.id)) { if (!fits(o, words)) continue; if (!last || last.path !== o.path) out.push(last = { key: `${l.id} ${o.path}`, file: l.id, path: o.path, label: l.local ? o.path || 'This file' : o.path ? `${l.name} / ${o.path}` : l.name, all: [] }); last.all.push(o); } }
    return out;
  }
  const caption = (key, label) => ({ key, high: 28, draw: (p) => h('p', { ...p, class: 'cut soft cap' }, label) });

  /** A pop-up about the layers that are chosen now. It closes when others are chosen, or when this person may not change them any more. */
  function popup(at, title, width, view) {
    if (Kit.float?.at === at) return Kit.float.close(); const key = Engine.selection().join(); let off = null;
    const box = Kit.popover({ at, title, width, view: () => view({ redraw: () => box.redraw(), close: () => box.close() }), closed: () => off?.() });
    off = Engine.on('selection file page shapes library thumbs rights', () => { if (Engine.selection().join() !== key || !Engine.canEdit()) box.close(); else box.redraw(); });
  }

  // ---- Swapping an instance ------------------------------------------------------------------------------------------------
  function swap(ids, o) { const [done, not] = L.swap(ids, o.file, o.id); if (not) bad(done ? `${not} of them could not be swapped: a component cannot be inside itself` : 'A component cannot be inside itself'); else if (!done) bad('That could not be swapped'); }
  function swapWindow(at, ids) {
    let find = '', rows = [], from = null, first = null, here = null;
    popup(at, ids.length > 1 ? 'Swap instances' : 'Swap instance', 240, (box) => {
      const now = L.about(ids)?.group ?? null, components = L.libraries(), take = (o) => { box.close(); swap(ids, o); }, same = (o) => !!now && o.file === now.file && (o.set ? o.set === now.set : o.id === now.id), sign = [find, components, now?.file, now?.set ?? now?.id].join('\n');
      if (from !== components || rows.sign !== sign) { // only what changes the list builds it again; a new picture does not
        from = components; const all = bunches((file) => L.components(file).filter((o) => o.exists), wordsOf(find)), near = (g) => (!now ? 0 : g.file !== now.file ? 2 : g.path === now.path ? 0 : 1), order = all.map((g, i) => [near(g), i, g]).sort((a, b) => a[0] - b[0] || a[1] - b[1]).map((x) => x[2]); first = here = null;
        rows = stack(order.flatMap((g) => { const out = [caption(g.key, g.label)]; for (let i = 0; i < g.all.length; i += 2) { const some = g.all.slice(i, i + 2), row = { key: `${some[0].file} ${some[0].id}`, high: 104, draw: (p) => h('div', { ...p, class: 'pair' }, some.map((o) => tile(o, same(o), take, box))) }; first ??= some[0]; if (some.some(same)) here = row; out.push(row); } return out; })); rows.sign = sign;
      }
      return [h('div', { class: 'seek-of', key: 'seek' }, seek('Search components', find, (t) => { find = t; box.redraw(); }, () => first && take(first))), rows.length ? list(rows, find, here, 420) : h('p', { class: 'soft nil', key: 'nil' }, find.trim() ? `Nothing found for “${find.trim()}”.` : 'There are no components yet.')];
    });
  }
  const tile = (o, on, take, box) => h('button', { type: 'button', key: o.id, class: cls('tile-of', on && 'now'), 'data-go': '', 'aria-label': L.full(o), 'aria-current': on ? 'true' : null, 'data-tip': o.path || o.note ? [L.full(o), o.note].filter(Boolean).join(', ') : null, onclick: () => take(o) }, h('span', { class: 'pic-of' }, Assets.picture(o, 88, 56, box.redraw)), h('span', { class: 'title-of' }, h('span', { class: 'cut' }, o.name), o.variants > 1 && h('span', { class: 'soft' }, o.variants)));

  // ---- Styles: the list in the colour picker, and that of Typography ---------------------------------------------------------
  let form = (() => { try { return localStorage.getItem('nx-styles') === 'grid' ? 'grid' : 'list'; } catch { return 'list'; } })();
  const setForm = (next) => { form = next; try { localStorage.setItem('nx-styles', next); } catch { /* private window */ } }, px = (n) => +n.toFixed(1);
  const WORDS = { color: ['Search color styles', 'New color style', 'Name, like Brand / Green', 'There are no color styles yet. Click + to make one of this color.'], text: ['Search text styles', 'New text style', 'Name, like Heading / Large', 'There are no text styles yet. Click + to make one of this text.'] };
  /**
   * The styles of all libraries, to put one on. {kind: 'color' | 'text', now(): the paint or the text as it is, null when it is gone, set(paint): for a colour, ids: the texts, redraw()} → {view}.
   */
  function styles({ kind, now, set, ids, redraw }) {
    const color = kind === 'color', [SEARCH, NEW, LIKE, NONE] = WORDS[kind]; let find = '';
    const take = (o) => { const p = now(); if (!p) return; if (color) { const next = L.dress(p, o.file, o.id); next ? set(next) : bad('This style is gone'); } else L.applyText(ids, o.file, o.id); redraw(); };
    const drop = () => { const p = now(); if (p) color ? set({ ...p, library: null, file: null }) : Engine.set(ids, { text: { library: null } }); redraw(); };
    async function make() {
      const name = await Kit.line({ title: NEW, label: LIKE, yes: 'Create style' }), v = name && now(); if (!v) return; const file = Engine.file().id; let id = null;
      Engine.together(() => { id = color ? L.makeColor(name, v) : L.makeText(name, v); if (id) take({ file, id }); }); if (!id) bad('The style could not be made');
    }
    const row = (o, on, ...inside) => h('button', { type: 'button', key: o.id, class: cls('style-row', on && 'now'), 'data-go': '', 'aria-current': on ? 'true' : null, onclick: () => take(o) }, inside, h('span', { class: 'mark' }, on && icon('check', 12)));
    const colorRow = (o, on) => row(o, on, h('i', { class: 'dot-of', style: 'background:' + Color.css(o.paint) }), h('span', { class: 'cut grow' }, o.name)), textRow = (o, on) => row(o, on, h('span', { class: 'ag', style: 'font:' + L.face(o.text) }, 'Ag'), h('span', { class: 'cut grow' }, o.name), h('span', { class: 'soft' }, `${px(o.text.size)}/${px(o.text.size * o.text.lineHeight)}`));
    const round = (o, on) => h('button', { type: 'button', key: o.id, class: cls('round-of', on && 'now'), 'data-go': '', 'aria-label': L.full(o), 'aria-current': on ? 'true' : null, 'data-tip': `${L.full(o)}, ${Color.label(o.paint)}`, onclick: () => take(o) }, h('i', { style: 'background:' + Color.css(o.paint) }));
    return { view() {
      const v = now(); if (!v) return null; const grid = color && form === 'grid', per = grid ? 7 : 1, high = grid ? 32 : color ? 24 : 32, on = (o) => v.library === o.id && v.file === o.file, all = bunches(color ? L.colors : L.texts, wordsOf(find)), first = all[0]?.all[0]; let here = null;
      const rows = stack(all.flatMap((g) => { const out = [caption(g.key, g.label)]; for (let i = 0; i < g.all.length; i += per) { const some = g.all.slice(i, i + per), r = { key: `${some[0].file} ${some[0].id}`, high, draw: (p) => h('div', { ...p, class: grid ? 'rounds' : 'one-of' }, some.map((o) => (grid ? round : color ? colorRow : textRow)(o, on(o)))) }; if (some.some(on)) here = r; out.push(r); } return out; }));
      const mixed = !color && Object.values(v).includes(M), linked = v.library && v.library !== M;
      return [h('div', { class: 'seek-of', key: 'seek' }, seek(SEARCH, find, (t) => { find = t; redraw(); }, () => first && take(first)), color && ib(grid ? 'list' : 'grid', grid ? 'Show as list' : 'Show as swatches', () => { setForm(grid ? 'list' : 'grid'); redraw(); }), ib('plus', mixed ? 'This text has more than one look. Choose a part that looks the same to make a style.' : NEW, make, { off: mixed })),
        rows.length ? list(rows, find + form, here, 320) : h('p', { class: 'soft nil', key: 'nil' }, find.trim() ? `Nothing found for “${find.trim()}”.` : NONE), linked && h('div', { class: 'foot-of', key: 'foot' }, Kit.button('Detach style', drop, { icon: 'unlink', wide: true }))];
    } };
  }
  /** The text styles for texts that are chosen. `now()` gives their text as it is. */
  function textStyles(at, ids, now) { let inner = null; popup(at, 'Text styles', 256, (box) => (inner ??= styles({ kind: 'text', now, ids, redraw: box.redraw })).view()); }
  /** The style a paint or a text follows, null when it follows none or when its library is not here. */
  const styleOf = (kind, v) => (v?.library && v.library !== M && v.file && v.file !== M ? L.entry(kind, v.file, v.library) : null);

  // ---- The sections ----------------------------------------------------------------------------------------------------------
  const part = (key, header, ...rows) => h('section', { class: 'part of-comp', key }, h('header', null, header), rows), tell = (key, ...text) => h('p', { class: 'soft', key }, text), hint = (name) => ({ class: 'soft cut label-of', 'data-tip': name.length > 12 ? name : null });
  const about = (text, onset, edit, key) => (edit || (text && text !== M)) && h('div', { class: 'across', key: 'note' }, Kit.area({ id: 'note ' + key, title: 'Description', placeholder: text === M ? 'Different descriptions' : 'Description', off: !edit, value: text === M ? '' : text ?? '', onset }));
  const describe = (ids) => (text) => { if (text.trim().length > 300) Kit.toast('A description holds 300 characters. The rest was left out.'); L.describe(ids, text); };

  function instance(a, edit) {
    const { ids, component: c } = a, name = shown(a.name), refused = () => bad('A component cannot be inside itself'), pick = (p) => (value) => L.switchTo(ids, p.name, value, refused);
    const more = (node) => Kit.menu(node, [c && { label: 'Go to main component', icon: 'external', off: !c.exists, run: () => toMain(c) }, a.restore && { label: 'Restore main component', run: () => L.restore(ids) }, '-', { label: 'Reset changes', off: !a.changed, run: () => L.reset(ids) }, c && ids.length === 1 && a.detach && c.file === Engine.file().id && { label: 'Push changes to main component', off: !a.push, run: () => L.push(ids[0]) }, '-', a.detach && { label: ids.length > 1 ? 'Detach instances' : 'Detach instance', key: 'mod+alt+b', run: () => L.detach(ids) }], { right: true, width: 240 });
    const title = [icon('instance'), h('b', { class: 'cut' }, name)];
    return part('Component', [edit ? h('button', { type: 'button', class: 'swap-of', key: 'swap', 'aria-haspopup': 'dialog', 'aria-label': `Swap instance, ${name}`, 'data-tip': 'Swap instance', onclick: (e) => swapWindow(e.currentTarget, ids) }, title, icon('chevron-down', 12)) : h('div', { class: 'swap-of', key: 'swap' }, title), h('span', { class: 'grow', key: 'grow' }), c?.exists && ib('external', 'Go to main component', () => toMain(c)), edit && ib('more', 'More', more)],
      a.lost && tell('lost', a.lost === 'away' ? 'The library of this component is not connected here.' : ids.length > 1 ? 'A main component of these was deleted.' : 'The main component was deleted.'),
      a.props.map((p) => h('div', { class: 'prop', key: 'is ' + p.name }, h('span', hint(p.name), p.name), p.yes != null ? h('div', { class: 'grow', role: 'group', 'aria-label': p.name }, Kit.check(shown(p.value), p.value === M ? M : p.value === p.yes, (yes) => pick(p)(yes ? p.yes : p.no), { off: !edit })) : Kit.select({ id: 'value', title: p.name, off: !edit, value: p.value, shown: shown(p.value), options: p.values.map((value) => ({ value, label: shown(value) })), onset: pick(p) }))),
      c?.note && h('p', { class: 'soft note-of', key: 'about', 'data-tip': c.note.length > 120 ? c.note : null }, c.note));
  }
  /** A value that can be typed, with the values that other variants have in a menu. */
  function valueField(a, p, edit) {
    const set = (value) => L.setValue(a.components, p.name, value), field = Kit.text({ id: `${p.name} ${a.components.join()}`, title: p.name, off: !edit, value: p.value, onset: set });
    return h('div', { class: 'prop', key: 'is ' + p.name }, h('span', hint(p.name), p.name), h('div', { class: 'within grow', key: 'value' }, field, edit && p.values.length > 1 && h('button', { type: 'button', 'aria-label': `Values of ${p.name}`, 'aria-haspopup': 'menu', 'data-tip': 'Values in use', onclick: (e) => Kit.menu(e.currentTarget, p.values.map((value) => ({ label: shown(value), checked: value === p.value, run: () => set(value) })), { right: true }) }, icon('chevron-down', 10))));
  }
  function main(a, edit) {
    const { ids, component: c } = a, many = ids.length > 1; if (many && !a.combine && !a.set) return null;
    if (a.combine) return edit && part('Component', [icon('component'), h('b', { class: 'cut' }, `${ids.length} components`)], h('div', { class: 'across', key: 'combine' }, Kit.button('Combine as variants', () => { if (!L.combine(ids)) bad('These could not be combined'); }, { wide: true })));
    return part('Component', [icon('component'), h('b', { class: 'cut' }, shown(a.name)), edit && c && [ib('instance', 'Create instance', () => { if (!L.beside(c.id)) bad('An instance could not be placed here'); }), ib('plus', 'Add variant', () => L.addVariant(ids[0]))]],
      a.props.map((p) => valueField(a, p, edit)), a.wrong ? tell('wrong', 'Its name in the layer list does not fit the properties. Choose its values here.') : a.twin && tell('twin', 'Another variant has the same values, so an instance can show only one of the two.'), about(a.note, describe(a.components), edit, a.components.join()));
  }
  function set(a, edit) {
    const { set: id, props } = a, rename = (name) => (to) => heed(L.renameProperty(id, name, to)), components = a.variants.map((c) => c.id), twins = a.variants.filter((c) => a.twins.has(c.id)).map((c) => c.main);
    const add = async () => { const name = await Kit.line({ title: 'New property', label: 'Name, like Size', value: L.nextProperty(id), yes: 'Add property' }); if (name != null) heed(L.addProperty(id, name)); };
    const again = async (p) => { const name = await Kit.line({ title: 'Rename property', label: 'Name', value: p.name, yes: 'Rename' }); if (name != null) rename(p.name)(name); }, value = async (p, was) => { const to = await Kit.line({ title: 'Rename value', label: 'Value', value: was, yes: 'Rename' }); if (to != null) heed(L.renameValue(id, p.name, was, to)); };
    const more = (p) => (node) => Kit.menu(node, [{ label: 'Rename property', run: () => again(p) }, { label: 'Remove property', danger: true, off: props.length < 2, run: () => L.removeProperty(id, p.name) }], { right: true });
    return part('Component', [h('b', { class: 'cut' }, 'Properties'), edit && ib('plus', 'Add property', add)],
      props.map((p) => h('div', { class: 'known-of', key: 'is ' + p.name }, h('div', { class: 'line-of' }, edit ? Kit.text({ id: 'name', class: 'strong', bare: true, title: 'Name of the property', value: p.name, onset: rename(p.name) }) : h('b', { class: 'cut' }, p.name), edit && ib('more', 'More', more(p))), h('div', { class: 'pills' }, p.values.map((v) => (edit ? h('button', { type: 'button', class: 'pill cut', key: 'v ' + v, 'data-tip': 'Rename value', onclick: () => value(p, v) }, shown(v)) : h('span', { class: 'pill cut', key: 'v ' + v }, shown(v))))))),
      twins.length > 0 && [tell('twin', 'Some variants have the same values, so an instance cannot show all of them.'), h('div', { class: 'across', key: 'twins' }, Kit.button('Select them', () => Engine.select(twins), { wide: true }))], about(a.note, describe(components), edit, id));
  }
  const DRAW = { instance, main, set };
  /** What stands right under the title of the Design tab for the chosen layers (Engine.merged), or null. */
  function sections(s, edit) { const a = L.about(s.ids); return a ? DRAW[a.kind](a, edit) : null; }
  /** What one chosen layer is called because of its component: 'Instance', 'Component', 'Variant', 'Variants' or null. */
  function title(s) { const a = s.count === 1 ? L.about(s.ids) : null; return a ? { instance: 'Instance', main: a.set ? 'Variant' : 'Component', set: 'Variants' }[a.kind] : null; }
  return { sections, title, styles, textStyles, styleOf, toMain };
})();
