// The Assets tab of the left panel: the components, colours and text styles of this file and of its libraries. A library can
// hold thousands of components, so the rows are counted, and only those in view are drawn and get a picture.
const Assets = (() => {
  const L = Engine.library, { icon, iconButton, cls } = Kit, OF = { component: L.components, color: L.colors, text: L.texts }, NAMED = { component: 'component', color: 'color style', text: 'text style' };
  const kept = (() => { try { return JSON.parse(localStorage.getItem('nx-assets')) ?? {}; } catch { return {}; } })(), folds = new Map(kept.folds ?? []); // folds: what was opened or closed by hand
  let form = kept.form === 'list' ? 'list' : 'tiles', find = '', list = null, rows = [], tall = 0, items = [], where = new Map(), stale = true, stop = null, shownAt = 0, current = null, wanted = null; // items: what can be used, in order; current: the one the Tab key goes to; wanted: the one to bring into view
  const keep = () => { try { localStorage.setItem('nx-assets', JSON.stringify({ form, folds: [...folds].slice(-400) })); } catch { /* private window */ } };
  const again = () => { stale = true; panel.redraw(); }, isOpen = (key, usual = true) => !!find || (folds.get(key) ?? usual), fold = (key, yes) => { folds.delete(key); folds.set(key, yes); keep(); again(); };
  const bad = (text) => Kit.toast(text, { bad: true }), keyOf = (kind, o) => `${kind} ${o.file} ${o.id}`;

  // ---- What can be done -----------------------------------------------------------------------------------------------
  /** Puts an instance at a point of the page, or in the middle of what can be seen. */
  function insert(o, at) {
    if (!Engine.canEdit()) return; const v = Engine.view(), p = at ?? (v && { x: v.x + v.w / 2, y: v.y + v.h / 2 }); if (!p) return; list.getRootNode().activeElement?.blur();
    if (!L.insert(o.file, o.id, p)) bad(L.component(o.file, o.id)?.exists ? 'The component could not be placed here' : 'The main component is gone, so there is nothing to place'); else Engine.typeOn();
  }
  /** Gives the chosen layers a style. */
  function apply(kind, o, stroke) {
    if (!Engine.canEdit()) return; const ids = Engine.selection(); if (!ids.length) return Kit.toast(kind === 'color' ? 'Choose a layer first, then click the color' : 'Choose a text first, then click the style');
    if (!(kind === 'color' ? L.applyColor(ids, o.file, o.id, stroke) : L.applyText(ids, o.file, o.id))) Kit.toast(kind === 'color' ? 'A group has no color of its own. Choose the layers inside it.' : 'A text style is for texts. Choose a text layer.');
  }
  const use = (it) => (it.kind === 'component' ? insert(it.o) : apply(it.kind, it.o));
  function toMain(o) { const p = L.goToMain(o.file, o.id); if (p) Tabs.show(p); }
  async function rename(kind, o) { const name = await Kit.line({ title: `Rename ${NAMED[kind]}`, label: 'Name', value: L.full(o), yes: 'Rename' }); if (name != null && L.rename(kind, o.id, name)) reveal(kind, o.id); }
  function remove(kind, o) { if (L.remove(kind, [o.id])) Kit.toast(`Deleted “${o.name}”`, { action: { label: 'Undo', run: () => Engine.act('undo') } }); }
  function duplicate(kind, o) { const id = L.duplicate(kind, o.id); if (!id) return bad('That could not be duplicated'); reveal(kind, id); if (kind === 'component') Kit.toast(`Duplicated “${o.name}”`, { action: { label: 'Show', run: () => L.goToMain(o.file, id) } }); }
  const into = (kind, o, path) => { L.group(kind, [o.id], path); reveal(kind, o.id); };
  const places = (kind, o) => [{ label: 'No group', checked: !o.path, run: () => into(kind, o, '') }, { label: 'New group...', run: async () => { const name = await Kit.line({ title: 'New group', label: 'Name', yes: 'Move here' }); if (name) into(kind, o, name); } }, '-', ...[...new Set(OF[kind]().map((x) => x.path))].filter(Boolean).map((path) => ({ label: path, checked: path === o.path, run: () => into(kind, o, path) }))];
  const refresh = (id) => Libraries.update(id), openFile = (id) => Tabs.show(L.place(id));

  function menuOf({ kind, o }, node) {
    const edit = Engine.canEdit(), own = edit && o.file === Engine.file().id, chosen = Engine.selection().length > 0;
    return [...(kind === 'component' ? [edit && { label: 'Insert', key: 'enter', off: !o.exists, run: () => insert(o) }, { label: 'Go to main component', icon: 'external', off: !o.exists, run: () => toMain(o) }]
      : kind === 'color' ? [edit && { label: 'Use as fill', off: !chosen, run: () => apply(kind, o) }, edit && { label: 'Use as stroke color', off: !chosen, run: () => apply(kind, o, true) }] : [edit && { label: 'Use for text', off: !chosen, run: () => apply(kind, o) }]), '-',
      ...(own ? [kind !== 'component' && { label: 'Edit style', run: () => style(kind, node, o) }, { label: 'Rename', run: () => rename(kind, o) }, { label: 'Move to group', items: places(kind, o) }, !o.set && { label: 'Duplicate', run: () => duplicate(kind, o) }, '-', { label: 'Delete', danger: true, run: () => remove(kind, o) }] : [])];
  }
  const groupMenu = (kind, path) => [{ label: 'Rename group', run: async () => { const name = await Kit.line({ title: 'Rename group', label: 'Name', value: path, yes: 'Rename' }); if (name && L.clean(name) !== path) L.regroup(kind, path, name); } }, { label: 'Ungroup', run: () => L.regroup(kind, path, '') }];
  const fileMenu = (l) => [{ label: 'Open library', icon: 'external', run: () => openFile(l.id) }, l.update && Engine.canEdit() && { label: 'Update', icon: 'refresh', run: () => refresh(l.id) }, '-', Engine.canEdit() && l.via == null && { label: 'Remove library', danger: true, run: () => Libraries.remove(l) }];
  const openMenu = (e, entries) => { e.preventDefault(); if (entries.some((x) => x && x !== '-')) Kit.menu({ x: e.clientX, y: e.clientY }, entries, { width: 200 }); };

  // ---- Making and changing a style, beside the panel --------------------------------------------------------------------
  /** A style runs through the whole file, so while something is dragged the engine gets it a few times a second. Letting go gives the last value at once, which keeps it in the same step of undo. */
  function calm(run) { let timer = 0, last; const flush = () => { if (!timer) return; clearTimeout(timer); timer = 0; run(last); }; addEventListener('pointerup', flush); return { give(v) { last = v; timer ||= setTimeout(flush, 300); }, end() { flush(); removeEventListener('pointerup', flush); } }; }
  const WEIGHTS = { 100: 'Thin', 200: 'Extra light', 300: 'Light', 400: 'Regular', 500: 'Medium', 600: 'Semibold', 700: 'Bold', 800: 'Extra bold', 900: 'Black' }, weight = (v) => (WEIGHTS[v.weight] ?? v.name) + (v.style === 'italic' ? ' italic' : '');
  /** The same weight in another font, or the nearest it has. */
  function fontOf(id, was) { const f = Engine.font(id), near = (v) => Math.abs(v.weight - (parseInt(was.weight) || 400)) + (v.style === was.style ? 0 : 1000), v = f && [...f.variants].sort((a, b) => near(a) - near(b))[0]; return f ? { fontId: id, family: f.family, ...(v ? { variant: v.id, weight: v.weight, style: v.style } : {}) } : {}; }
  function fontMenu(node, t, set) {
    const all = Engine.fonts(), put = (f) => ({ label: f.name, checked: f.id === t.fontId, run: () => set(fontOf(f.id, t)) }), rest = all.filter((f) => f.id !== t.fontId);
    Kit.menu(node, [...all.filter((f) => f.id === t.fontId).map(put), '-', ...rest.filter((f) => f.own).map(put), '-', ...rest.filter((f) => !f.own).map(put)], { search: 'Find a font', width: 224 });
  }
  function letters(t, set) {
    const f = Engine.font(t.fontId), at = f?.variants.find((v) => v.id === t.variant), row = (key, ...fields) => h('div', { class: 'named', key }, fields), shown = Math.max(12, Math.min(32, t.size));
    return [h('div', { class: 'sample', key: 'sample', style: `font:${L.face(t, shown)};letter-spacing:${(+t.letterSpacing || 0) * shown / (t.size || shown)}px;text-transform:${/^(upper|lower)case$|^capitalize$/.test(t.transform) ? t.transform : 'none'}` }, 'Aa Bb 123'),
      row('family', Kit.select({ id: 'family', title: 'Font', value: t.fontId, shown: f?.name ?? t.family, open: (node) => fontMenu(node, t, set) })),
      row('size', Kit.select({ id: 'weight', title: 'Weight', off: !f, value: t.variant, shown: at ? weight(at) : String(t.variant), options: (f?.variants ?? []).map((v) => ({ value: v.id, label: weight(v) })), onset: (id) => { const v = f.variants.find((x) => x.id === id); set({ variant: v.id, weight: v.weight, style: v.style }); } }), Kit.number({ id: 'px', icon: 'font', title: 'Font size', value: t.size, min: 1, onset: (size) => set({ size }) })),
      row('space', Kit.number({ id: 'line', icon: 'padding-v', title: 'Line height', value: t.lineHeight, by: t.size || 1, min: 0, onset: (lineHeight) => set({ lineHeight }) }), Kit.number({ id: 'letter', icon: 'padding-h', title: 'Letter spacing', value: t.letterSpacing, step: 0.1, onset: (letterSpacing) => set({ letterSpacing }) })),
      row('case', Kit.segments([{ value: 'none', icon: 'minus', title: 'As typed' }, { value: 'uppercase', label: 'AG', title: 'Uppercase' }, { value: 'lowercase', label: 'ag', title: 'Lowercase' }, { value: 'capitalize', label: 'Ag', title: 'Title case' }], t.transform ?? 'none', (transform) => set({ transform }), { title: 'Case' }))];
  }
  /** What a new style starts from: the first of the chosen layers that has something to give. */
  function sample(kind) {
    for (const id of Engine.selection().slice(0, 20)) { const s = Engine.shape(id), v = kind === 'text' ? s?.text && { ...s.text } : Array.isArray(s?.fills) && s.fills[0]; if (v && v !== Engine.MIXED) { const mixed = Object.values(v).includes(Engine.MIXED); return { ids: mixed || (kind === 'color' && s.fills.length > 1) ? [] : [id], value: kind === 'text' ? { ...PLAIN, ...Object.fromEntries(Object.entries(v).filter(([, x]) => x != null && x !== Engine.MIXED)), ...([v.fontId, v.family, v.variant].includes(Engine.MIXED) ? fontOf(PLAIN.fontId, PLAIN) : {}) } : v }; } }
    return { ids: [], value: kind === 'text' ? PLAIN : { type: 'solid', color: '#6b7cdc', opacity: 1 } };
  }
  const PLAIN = { fontId: 'sourcesanspro', family: 'sourcesanspro', variant: 'regular', weight: '400', style: 'normal', size: 16, lineHeight: 1.5, letterSpacing: 0, transform: 'none' };
  /** The window of a style: with `o` it changes that one while it is open, without it makes a new one. The layer a new style was read from follows it from then on. */
  function style(kind, at, o) {
    if (Kit.float?.at === at) return Kit.float.close(); const key = kind === 'color' ? 'paint' : 'text', like = o ? null : sample(kind); let name = o ? L.full(o) : '', draft = like?.value ?? null, same = true, box = null, off = null;
    const read = () => draft ?? L.entry(kind, o.file, o.id)?.[key] ?? null, save = o && calm((v) => { kind === 'color' ? L.changeColor(o.id, v) : L.changeText(o.id, v); draft = null; box?.redraw(); });
    const set = (v) => { same = false; draft = kind === 'color' ? v : { ...read(), ...v }; save?.give(draft); box?.redraw(); };
    const make = () => {
      if (!name.trim()) return; let id = null; box.close();
      Engine.together(() => { id = kind === 'color' ? L.makeColor(name, draft) : L.makeText(name, draft); if (id && same && like.ids.length) kind === 'color' ? L.applyColor(like.ids, Engine.file().id, id) : L.applyText(like.ids, Engine.file().id, id); });
      if (id) reveal(kind, id); else bad('The style could not be made');
    };
    const inner = kind === 'color' && Color.part({ paint: read, onset: set, redraw: () => box?.redraw(), gone: () => box?.close() });
    const view = () => { const v = read(); return v && [h('div', { class: 'named', key: 'name' }, Kit.text({ id: 'name', title: 'Name', placeholder: kind === 'color' ? 'Name, like Brand / Green' : 'Name, like Heading / Large', value: name, focus: !o, ontype: (t) => { name = t; if (!o) box.redraw(); }, onset: (t) => { if (o && t.trim()) L.rename(kind, o.id, t); }, onkey: (e) => { if (!o && e.key === 'Enter' && !e.isComposing) make(); else if (e.key === 'Escape') box.close(); } })),
      kind === 'color' ? inner.view() : letters(v, set), !o && h('div', { class: 'across', key: 'make' }, Kit.button('Create style', make, { kind: 'primary', wide: true, off: !name.trim() }))]; };
    box = Kit.popover({ at: at?.isConnected ? at : list, title: (o ? '' : 'New ') + (o ? NAMED[kind][0].toUpperCase() + NAMED[kind].slice(1) : NAMED[kind]), width: 256, view, closed: () => { off(); save?.end(); inner && inner.stop(); } });
    off = Engine.on('library file rights', () => { if (o && !L.entry(kind, o.file, o.id) || !Engine.canEdit()) return box.close(); if (o) name = L.full(L.entry(kind, o.file, o.id)); inner ? inner.follow() : box.redraw(); });
  }

  // ---- The rows ---------------------------------------------------------------------------------------------------------
  const PARTS = [['component', 'Components'], ['color', 'Colors'], ['text', 'Text styles']];
  /** Everything that is open, with its place. A row is {y, high, draw(), it: the first that can be used in it}; those are also in `items`, with their line and column. */
  function build() {
    stale = false; rows = []; items = []; where = new Map(); let y = 4, lines = 0; const words = find.toLowerCase().split(/\s+/).filter(Boolean), edit = Engine.canEdit(), all = L.libraries();
    const row = (key, high, draw, it) => { const at = y; rows.push({ y, high, it, draw: () => draw({ key, style: `top:${at}px` }) }); y += high; }, tell = (key, ...text) => row(key, 24, (p) => h('p', { ...p, class: 'tell' }, text));
    const put = (kind, some, high, cl, draw) => { const line = lines++, l = some.map((o, col) => { const it = { key: keyOf(kind, o), kind, o, line, col, y, high }; where.set(it.key, items.push(it) - 1); return it; }); row(l[0].key, high, (p) => h('div', { ...p, class: cl }, l.map(draw)), l[0]); };
    for (const l of all) {
      const found = PARTS.map(([kind]) => { const a = OF[kind](l.id); return words.length ? a.filter((o) => { const name = L.full(o).toLowerCase(); return words.every((w) => name.includes(w)); }) : a; }), some = found.some((a) => a.length); if (!some && (words.length || l.via != null)) continue;
      const shut = !isOpen(l.id), first = !rows.length; if (!first) y += 8; row('library ' + l.id, first ? 32 : 40, (p) => caption(p, l, shut, first)); if (shut) continue;
      if (!l.ready) { tell('none ' + l.id, 'Loading...'); continue; } if (!some && !(l.local && edit)) { tell('none ' + l.id, l.local ? 'Nothing to use in this file yet.' : 'This library is empty.'); continue; }
      PARTS.forEach(([kind, label], n) => {
        const a = found[n], key = `${l.id} ${kind}`, add = l.local && edit && kind !== 'component'; if (!a.length && (words.length || !l.local || !edit)) return; const open = isOpen(key);
        row('part ' + key, 28, (p) => heading(p, key, label, a.length, open, add && kind)); if (!open) { y += 4; return; }
        if (!a.length) tell('none ' + key, kind === 'component' ? `Choose a layer and press ${Kit.keyName('mod+alt+k')}.` : kind === 'color' ? 'Click + to make a color style.' : 'Click + to make a text style.');
        const groups = new Map(); for (const o of a) groups.has(o.path) ? groups.get(o.path).push(o) : groups.set(o.path, [o]); const many = a.length > 60 && groups.size > 3; // a large library starts as a list of its groups
        for (const [path, inside] of groups) {
          const at = `${key} ${path}`, on = !path || isOpen(at, !many); if (path && !words.length) row('group ' + at, 24, (p) => bunch(p, at, kind, path, on, l.local && edit)); if (!on && !words.length) continue;
          if (kind === 'text') for (const o of inside) put(kind, [o], 32, 'asset-row', textRow); else if (form === 'list') for (const o of inside) put(kind, [o], kind === 'color' ? 24 : 32, 'asset-row', kind === 'color' ? colorRow : componentRow);
          else { const per = kind === 'color' ? 7 : 2; y += 4; for (let i = 0; i < inside.length; i += per) put(kind, inside.slice(i, i + per), kind === 'color' ? 32 : 104, kind === 'color' ? 'swatches' : 'tiles', kind === 'color' ? swatch : tile); }
        }
        y += 8;
      });
    }
    if (!words.length && all.length === 1 && edit) { y += 8; row('more', 72, (p) => h('div', { ...p, class: 'more-of' }, h('p', null, 'Use components and styles of other files.'), Kit.button('Add a library', () => Libraries.open('team'), { icon: 'library' }))); }
    tall = y + 16; if (!where.has(current)) current = items[0]?.key ?? null;
  }
  const chevron = (open) => icon(open ? 'chevron-down' : 'chevron-right', 12), folder = (key, open, ...inside) => h('button', { type: 'button', class: 'fold', 'aria-expanded': String(open), onclick: () => fold(key, !open) }, inside);
  const caption = (p, l, shut, first) => h('div', { ...p, class: cls('lib', first && 'first'), oncontextmenu: l.local ? null : (e) => openMenu(e, fileMenu(l)) }, folder(l.id, !shut, h('b', { class: 'cut' }, l.local ? 'Created in this file' : l.name), chevron(!shut)),
    l.update && Engine.canEdit() && Kit.button('Update', () => refresh(l.id), { title: 'This library has a newer version' }), !l.local && iconButton('more', 'More', (n) => Kit.menu(n, fileMenu(l), { width: 200 }), { tone: 'late' }));
  const heading = (p, key, label, n, open, add) => h('div', { ...p, class: 'heading' }, folder(key, open, h('span', null, label), n > 0 && h('span', { class: 'faint' }, Kit.count(n)), chevron(open)), add && iconButton('plus', `New ${NAMED[add]}`, (node) => style(add, node)));
  const bunch = (p, key, kind, path, open, own) => h('div', { ...p, class: 'bunch', oncontextmenu: own ? (e) => openMenu(e, groupMenu(kind, path)) : null }, folder(key, open, chevron(open), h('span', { class: 'cut' }, path)));

  // Everything that can be used is an `.asset` with its key; the list hears its clicks, its keys and its drags.
  const asset = (it, cl, tip, ...inside) => h('div', { key: it.key, class: cls('asset', cl), role: 'button', 'aria-label': `${L.full(it.o)}, ${NAMED[it.kind]}`, 'data-asset': it.key, 'data-tip': tip, tabindex: it.key === current ? 0 : -1 }, inside);
  const variants = (o) => (o.variants > 1 ? `${o.variants} variants` : null), tipOf = (o) => [L.full(o), variants(o), o.note].filter(Boolean).join(', ');
  /** The picture of a component, never larger than the component itself. `again` draws the place it is in once more. */
  function picture(o, w, high, again = panel.redraw) {
    const url = L.thumb(o); if (!url) return h('span', { class: 'none', key: 'none' }, icon('component')); const s = L.size(o) ?? { w, h: high }, k = Math.min(1, w / s.w, high / s.h);
    return h('img', { key: 'picture', src: url, alt: '', draggable: 'false', style: `width:${Math.max(4, s.w * k).toFixed(1)}px;height:${Math.max(4, s.h * k).toFixed(1)}px`, onerror: () => { L.thumbLost(o, url); again(); } });
  }
  const tile = (it) => asset(it, 'tile-of', it.o.path || it.o.variants > 1 || it.o.note ? tipOf(it.o) : null, h('div', { class: 'pic-of' }, picture(it.o, 88, 56)), h('div', { class: 'title-of' }, h('span', { class: 'cut' }, it.o.name), it.o.variants > 1 && h('span', { class: 'faint' }, it.o.variants)));
  const componentRow = (it) => asset(it, '', it.o.note ? tipOf(it.o) : null, h('div', { class: 'pic-of small' }, picture(it.o, 24, 24)), h('span', { class: 'cut grow' }, it.o.name), it.o.variants > 1 && h('span', { class: 'faint' }, variants(it.o)));
  const swatch = (it) => asset(it, 'round-of', `${L.full(it.o)}, ${Color.label(it.o.paint)}`, h('i', { style: 'background:' + Color.css(it.o.paint) }));
  const edits = (it) => it.o.file === Engine.file().id && Engine.canEdit() && h('button', { type: 'button', class: 'ib late', tabindex: -1, 'data-do': 'edit', 'data-tip': 'Edit style', 'aria-label': 'Edit style' }, icon('sliders'));
  const colorRow = (it) => asset(it, '', null, h('i', { class: 'dot-of', style: 'background:' + Color.css(it.o.paint) }), h('span', { class: 'cut grow' }, it.o.name), h('span', { class: 'faint' }, Color.label(it.o.paint)), edits(it));
  const px = (n) => +n.toFixed(1), textRow = (it) => { const t = it.o.text; return asset(it, '', null, h('span', { class: 'ag', style: 'font:' + L.face(t) }, 'Ag'), h('span', { class: 'cut grow' }, it.o.name), h('span', { class: 'faint' }, `${px(t.size)}/${px(t.size * t.lineHeight)}`), edits(it)); };

  // ---- Drawing, the pointer and the keyboard ------------------------------------------------------------------------------
  const node = (key) => (key ? list.querySelector(`[data-asset="${CSS.escape(key)}"]`) : null);
  function paint() {
    if (stale) build(); const high = list?.clientHeight; if (!high) return; // out of sight; the observer calls again
    if (wanted != null) { const it = items[where.get(wanted)]; if (it) { wanted = null; if (list.firstChild) list.firstChild.style.height = tall + 'px'; if (it.y < list.scrollTop) list.scrollTop = it.y - 40; else if (it.y + it.high > list.scrollTop + high) list.scrollTop = it.y + it.high - high + 40; } }
    const from = list.scrollTop - 96, to = list.scrollTop + high + 96; let a = 0, b = rows.length; while (a < b) { const m = (a + b) >> 1; rows[m].y + rows[m].high <= from ? (a = m + 1) : (b = m); }
    const seen = []; for (; a < rows.length && rows[a].y < to; a++) seen.push(rows[a]); const it = items[where.get(current)]; if (it && (it.y + it.high <= from || it.y >= to)) current = seen.find((x) => x.it)?.it.key ?? current; // the Tab key needs one that is drawn
    const out = seen.map((x) => x.draw()); shownAt = list.scrollTop; Kit.draw(list, h('div', { class: 'space', style: `height:${tall}px` }, out));
  }
  /** Opens what an entry of this file is in, and brings it into view. */
  function reveal(kind, id) { const file = Engine.file().id, o = L.entry(kind, file, id); if (!o) return; for (const k of [file, `${file} ${kind}`, o.path && `${file} ${kind} ${o.path}`]) if (k) { folds.delete(k); folds.set(k, true); } keep(); wanted = current = keyOf(kind, o); again(); }
  function focus(it) { current = wanted = it.key; panel.now(); node(it.key)?.focus({ preventScroll: true }); }
  /** The entry an arrow key leads to: along the row, or the nearest one in the row above or below. */
  function beside(it, key) { const i = where.get(it.key); if (key === 'ArrowLeft') return items[i - 1]; if (key === 'ArrowRight') return items[i + 1]; const d = key === 'ArrowUp' ? -1 : 1; let j = i; while (items[j]?.line === it.line) j += d; const line = items[j]?.line; if (line == null) return null; while (items[j].col > it.col && items[j - 1]?.line === line) j--; while (items[j].col < it.col && items[j + 1]?.line === line) j++; return items[j]; }
  function press(e) {
    if (e.target.tagName === 'BUTTON' && ['Enter', ' ', 'Tab'].includes(e.key)) return e.stopPropagation(); const it = items[where.get(e.target.dataset?.asset)]; if (!it) return; const arrow = e.key.startsWith('Arrow'), plain = !e.ctrlKey && !e.metaKey && !e.altKey;
    if (e.key === 'Tab') return e.stopPropagation(); // the canvas would go to its next layer
    if (!plain) return; if (arrow) { const next = beside(it, e.key); if (next) focus(next); } else if (e.key === 'Enter') use(it); else if (e.key === ' ') return e.preventDefault(); /* moves the canvas, and must not scroll this list */ else if (e.key === 'F2') { if (it.o.file === Engine.file().id && Engine.canEdit()) rename(it.kind, it.o); } else if (e.key === 'Escape') { e.target.blur(); Engine.typeOn(); } else return;
    e.preventDefault(); e.stopPropagation();
  }

  let held = null; // the component under the pointer while it is being dragged: {o, size, node, over}
  const letGo = () => { held?.node?.remove(); if (held?.over) Engine.highlight(null); held = null; removeEventListener('keydown', leaveIt, true); removeEventListener('pointermove', follow, true); list?.classList.remove('carrying'); }, leaveIt = (e) => { if (e.key === 'Escape' && held?.node) { e.preventDefault(); e.stopImmediatePropagation(); letGo(); } };
  const onCanvas = (e) => { const v = Engine.view(); return v && e.clientX > v.left && e.clientX < v.left + v.width && e.clientY > v.top && e.clientY < v.top + v.height ? Engine.toPage({ x: e.clientX, y: e.clientY }, v) : null; };
  function follow(e) { if (held?.node) held.node.style.transform = `translate(${e.clientX}px,${e.clientY}px) translate(-50%,-50%)`; }
  /** What is carried is as large as it will be on the canvas, so its place can be judged before it is dropped. */
  function carry(s, e) {
    const url = L.thumb(s.o), k = Engine.zoom(), n = document.createElement('div'); n.className = 'carried'; n.style.width = Math.max(8, s.size.w * k) + 'px'; n.style.height = Math.max(8, s.size.h * k) + 'px'; if (url) { const i = document.createElement('img'); i.src = url; i.alt = ''; n.append(i); } else n.classList.add('bare');
    s.node = n; Shell.ui.append(n); list.classList.add('carrying'); addEventListener('keydown', leaveIt, true); addEventListener('pointermove', follow, true); follow(e);
  }
  function pane(n) {
    list = n; n.sync = paint; new ResizeObserver(paint).observe(n); const at = (e) => { const t = e.target.closest('[data-asset]') ?? n.getRootNode().elementFromPoint(e.clientX, e.clientY)?.closest?.('[data-asset]'); return t && n.contains(t) ? { it: items[where.get(t.dataset.asset)], node: t } : {}; }; // after a press the pointer belongs to the list, not to what is under it
    n.addEventListener('scroll', () => { if (Math.abs(n.scrollTop - shownAt) > 40) paint(); }, { passive: true });
    Kit.drag(n, {
      free: true, start: (e) => { const { it } = at(e); return it?.kind === 'component' && Engine.canEdit() && it.o.exists ? (held = { o: it.o, size: L.size(it.o) }) : null; },
      move: (s, dx, dy, e) => { if (held !== s) return; if (!s.node) carry(s, e); const p = onCanvas(e), over = p && L.landing(s.o.file, s.o.id, p); if (over !== s.over) { s.over = over; Engine.highlight(over || null); } },
      end: (s, e) => { if (held !== s) return; const p = s.node && e.type !== 'pointercancel' && onCanvas(e); letGo(); if (p) insert(s.o, p); }, click: () => { held = null; },
    });
    n.addEventListener('mousedown', (e) => e.preventDefault());
    n.addEventListener('click', (e) => { const { it, node } = at(e); if (!it) return; if (e.target.closest('[data-do]')) return style(it.kind, node, it.o); if (it.kind !== 'component') return apply(it.kind, it.o); current = it.key; paint(); node.focus({ preventScroll: true }); }); // Enter places it now
    n.addEventListener('dblclick', (e) => { const { it } = at(e); if (it?.kind === 'component' && !e.target.closest('button')) insert(it.o); });
    n.addEventListener('contextmenu', (e) => { const { it, node } = at(e); if (it) openMenu(e, menuOf(it, node)); });
    n.addEventListener('keydown', press); document.addEventListener('pointerdown', (e) => { const on = n.getRootNode().activeElement; if (on?.dataset?.asset && !e.composedPath().includes(n)) on.blur(); }, true); // back to the canvas
  }

  function view() {
    if (stale) build(); const other = form === 'tiles' ? 'list' : 'tiles', tidy = () => { find = ''; if (list) list.scrollTop = 0; again(); };
    return [h('div', { key: 'find', class: 'seek-in' }, Kit.text({ id: 'find', title: 'Search all libraries', placeholder: 'Search all libraries', lead: icon('search', 14), value: find, ontype: (t) => { find = t.trim(); list.scrollTop = 0; again(); }, onkey: (e) => { if (e.key === 'Escape') tidy(); else if (e.key === 'ArrowDown' && items.length) { e.preventDefault(); focus(items[0]); } } }),
      find && iconButton('close', 'Clear search', tidy), iconButton(other === 'list' ? 'list' : 'grid', other === 'list' ? 'Show as list' : 'Show as tiles', () => { form = other; keep(); again(); })),
    find && !items.length && h('p', { key: 'nothing', class: 'tell nothing-of', role: 'status' }, `Nothing found for “${find}”.`), h('div', { key: 'list', class: 'shelf-of scroll', use: pane, data: null })];
  }
  const ON = 'file page library rights thumbs', panel = Kit.panel({ name: 'assets', on: ON, view });
  /** Runs before the panel is drawn. New pictures change no rows. */
  function heard(names) { if (names.has('file')) { find = ''; current = null; if (list) list.scrollTop = 0; } if (names.has('file') || names.has('page') || names.has('library') || names.has('rights')) stale = true; }
  return { ...panel, start() { if (!stop) { stop = Engine.on(ON, heard); stale = true; } panel.start(); }, stop() { stop?.(); stop = null; letGo(); panel.stop(); }, style, picture };
})();
