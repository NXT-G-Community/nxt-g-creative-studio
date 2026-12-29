// The Tokens tab: the theme, the sets, and the tokens of the chosen set by type. A click puts a token on the chosen layers in
// the usual place, a right click offers the exact places. Also the window in which a token is made or changed, and
// `Tokens.choose`, the menu with the tokens that fit a field of the Design tab. Everything is read from and written with `Engine.tokens`.
const Tokens = (() => {
  const K = Engine.tokens, M = Engine.MIXED, { icon, iconButton: ib, cls } = Kit, bad = (text) => Kit.toast(text, { bad: true });
  // [type, name, what its field says while it is empty]
  const TYPES = [['color', 'Color', '#3A4DB5'], ['border-radius', 'Radius', '8'], ['spacing', 'Spacing', '16'], ['sizing', 'Size', '48'], ['dimensions', 'Dimension', '24'], ['stroke-width', 'Stroke weight', '1'], ['opacity', 'Opacity', '50%'], ['rotation', 'Rotation', '45'], ['number', 'Number', '1.5'], ['shadow', 'Shadow', ''], ['typography', 'Typography', ''],
    ['font-family', 'Font', 'Inter'], ['font-size', 'Font size', '14'], ['font-weight', 'Font weight', '400'], ['letter-spacing', 'Letter spacing', '0'], ['text-case', 'Case', 'uppercase'], ['text-decoration', 'Decoration', 'underline'], ['boolean', 'Yes or no', 'true'], ['string', 'Text', 'Text'], ['other', 'Other', 'Value']];
  const NAMED = Object.fromEntries(TYPES.map(([t, name]) => [t, name])), HINT = { ...Object.fromEntries(TYPES.map(([t, , hint]) => [t, hint])), 'line-height': '1.5' }, ORDER = TYPES.map(([t]) => t), MAKES = ORDER.slice(0, 17), FIGURES = ['number', 'dimensions', 'spacing', 'sizing', 'border-radius', 'font-size', 'stroke-width', 'letter-spacing', 'rotation'];
  const MOST = 200, MANY = 24, COMPOSED = ['typography', 'shadow']; // COMPOSED: their value has parts; MOST: chips of one type that are drawn at first; MANY: from here on there is a search field
  let chosen = null, file = null, writing = null, find = '', used = new Set(), whole = new Set(), mark = ''; // writing: the set or group whose name is a field, {id} or {group}, {id: null} for a new one; used: the tokens the chosen layers have
  const shut = new Set((() => { try { return JSON.parse(localStorage.getItem('nx-tokens')) ?? []; } catch { return []; } })()), folded = (key) => shut.has(key);
  const fold = (key) => { shut.delete(key) || shut.add(key); try { localStorage.setItem('nx-tokens', JSON.stringify([...shut].slice(-200))); } catch { /* private window */ } panel.redraw(); };
  /** The set the tokens of which are shown: the one that was clicked, else the first that is on. */
  const home = () => { const l = K.sets(); return l.find((s) => s.id === chosen) ?? l.find((s) => s.on) ?? l[0] ?? null; };
  const pick = (id) => { chosen = id; find = ''; whole.clear(); panel.redraw(); }, plural = (n, one) => `${Kit.count(n)} ${one}${n === 1 ? '' : 's'}`;
  /** Where a menu opens: at the pointer, or below the row when the key for menus was pressed. */
  const spot = (e) => { e.preventDefault(); const b = e.currentTarget.getBoundingClientRect(); return e.clientX || e.clientY ? { x: e.clientX, y: e.clientY } : { x: b.left + 8, y: b.bottom + 4 }; };

  // ---- On layers -----------------------------------------------------------------------------------------------------------
  const sides = (l) => [['All sides', l], ['Horizontal', [l[1], l[3]]], ['Vertical', [l[0], l[2]]], ['Top', [l[0]]], ['Right', [l[1]]], ['Bottom', [l[2]]], ['Left', [l[3]]]], four = (k) => [1, 2, 3, 4].map((n) => k + n), [TL, TR, BR, BL] = four('r');
  // The places a token can go to, as a menu shows them. A named group is a menu of its own when the token could go to others as well.
  const SPOTS = [[null, [['Fill', ['fill']], ['Stroke', ['stroke-color']]]], [null, [['Width and height', ['width', 'height']], ['Width', ['width']], ['Height', ['height']]]], [null, [['Gap', ['column-gap', 'row-gap']], ['Gap between columns', ['column-gap']], ['Gap between rows', ['row-gap']]]],
    ['Padding', sides(four('p'))], ['Margin', sides(four('m'))], ['Corner radius', [['All corners', [TL, TR, BR, BL]], ['Top left', [TL]], ['Top right', [TR]], ['Bottom right', [BR]], ['Bottom left', [BL]]]], ['Stroke weight', sides(['top', 'right', 'bottom', 'left'].map((s) => 'stroke-width-' + s))],
    ['Smallest and largest size', [['Min width', ['layout-item-min-w']], ['Max width', ['layout-item-max-w']], ['Min height', ['layout-item-min-h']], ['Max height', ['layout-item-max-h']]]], [null, [['X position', ['x']], ['Y position', ['y']]]],
    [null, [['Opacity', ['opacity']], ['Rotation', ['rotation']], ['Line height', ['line-height']], ['Shadow', ['shadow']], ['Text', ['typography']], ['Font', ['font-family']], ['Font size', ['font-size']], ['Font weight', ['font-weight']], ['Letter spacing', ['letter-spacing']], ['Case', ['text-case']], ['Decoration', ['text-decoration']]]]];
  /** Puts a token on layers, and says why when that cannot be done. */
  async function put(name, props, ids) {
    let ok = false; try { ok = await K.apply(name, props, ids); } catch (e) { console.warn('[Studio]', e); } if (ok) return; const t = K.effective().get(name), s = !t && K.sets().filter((x) => !x.on && K.tokens(x.id).some((o) => o.name === name)).pop();
    if (s) Kit.toast(`“${s.label}” is off, so its tokens cannot be used.`, { action: { label: 'Turn on', run: () => K.switchSets([s.id], true) } }); else bad(t?.error ?? (t?.type === 'spacing' ? 'This token goes to a frame with auto layout.' : 'The chosen layers cannot take this token.'));
  }
  /** A click: on the chosen layers in the usual place, off again when it is there. Without a choice it opens the token. */
  function use(t, at) {
    const ids = Engine.selection(); if (!Engine.canEdit()) return; if (!ids.length) { if (K.editable()) edit({ at, token: t }); return; }
    const usual = K.places(t.type, ids).filter((p) => K.USUAL[t.type]?.includes(p.prop)), props = usual.map((p) => p.prop); if (props.length && usual.every((p) => p.name === t.name)) K.takeOff(props, ids); else put(t.name, null, ids);
  }
  /** The places on these layers as entries of a menu, those in use checked. */
  function places(t, ids) {
    if (!ids.length) return []; const there = new Map(K.places(t.type, ids).map((p) => [p.prop, p.name]));
    const item = ([label, all]) => { const props = all.filter((p) => there.has(p)); if (!props.length || (all.length > 1 && props.length < 2)) return null; const on = props.every((p) => there.get(p) === t.name); return { label, checked: on, run: () => (on ? K.takeOff(props, ids) : put(t.name, props, ids)) }; };
    const groups = SPOTS.map(([name, l]) => [name, l.map(item).filter(Boolean)]).filter(([, l]) => l.length); return groups.flatMap(([name, items]) => (name && groups.length > 1 ? [{ label: name, items }] : ['-', ...items]));
  }
  function chipMenu(t, at, node) {
    const ids = Engine.selection(), set = t.set, own = K.editable(); if (!Engine.canEdit()) return;
    Kit.menu(at, [...places(t, ids), '-', own && { label: 'Edit', run: () => edit({ at: node, token: t }) }, own && { label: 'Duplicate', run: async () => { const id = await K.copyToken(set, t.id), made = id && K.tokens(set).find((x) => x.id === id); panel.now(); if (made) edit({ at: panel.node.querySelector(`[data-id="${id}"]`) ?? panel.node, token: made }); } }, own && { label: 'Delete', danger: true, run: () => K.removeTokens(set, [t.id]) }], { width: 208 });
  }
  /**
   * The menu a number or paint in the Design tab opens: the tokens that fit all of `props`, the one in use checked, and "Detach token".
   * `value` is what the field has now, for a new token.
   */
  function choose(at, props, ids, value) {
    const now = K.at(props[0], ids), same = props.every((p) => K.at(p, ids) === now), any = props.some((p) => K.at(p, ids) != null), fit = K.fitting(props[0]), type = MAKES.find((t) => t !== 'dimensions' && K.PLACES[t]?.includes(props[0])) ?? 'dimensions';
    const seed = value == null || value === M || typeof value === 'object' ? (value?.type === 'solid' ? hexOf(value) : '') : type === 'opacity' ? Math.round(value * 100) + '%' : String(+(+value).toFixed(3));
    Kit.menu(at, [any && { label: 'Detach token', icon: 'unlink', run: () => K.takeOff(props, ids) }, '-', ...fit.map((t) => ({ label: t.name, note: t.color ? null : t.shown, icon: t.color && dot(t.color, 'key'), checked: (same && t.name === now) || (t.color ? null : false), run: () => put(t.name, props, ids) })), !fit.length && { label: 'No token fits here', off: true }, '-',
      K.editable() && { label: 'New token', icon: 'plus', run: () => edit({ at, type, value: seed, then: (name) => put(name, props, ids) }) }], { width: 232, search: fit.length > 7 && 'Find a token' });
  }

  // ---- The window of a token ---------------------------------------------------------------------------------------------------
  const hexOf = ({ color, opacity = 1 }) => color.toUpperCase() + (opacity < 1 ? Math.round(opacity * 255).toString(16).padStart(2, '0').toUpperCase() : '');
  const dot = (c, key) => h('span', { key, class: 'tint-of', style: 'background:' + Color.css({ type: 'solid', color: c.color, opacity: c.opacity }) });
  const LETTERS = [['font-family', 'Font'], ['font-weight', 'Weight'], ['font-size', 'Size'], ['line-height', 'Line height'], ['letter-spacing', 'Spacing'], ['text-case', 'Case'], ['text-decoration', 'Decoration']], LIGHT = { inset: false, 'offset-x': '0', 'offset-y': '4', blur: '8', spread: '0', color: '#00000040' };
  const USUAL = { 'font-weight': [['Thin', '100'], ['Extra light', '200'], ['Light', '300'], ['Regular', '400'], ['Medium', '500'], ['Semibold', '600'], ['Bold', '700'], ['Extra bold', '800'], ['Black', '900']], 'text-case': [['As typed', 'none'], ['Uppercase', 'uppercase'], ['Lowercase', 'lowercase'], ['Title case', 'capitalize']], 'text-decoration': [['None', 'none'], ['Underline', 'underline'], ['Strikethrough', 'strike-through']], boolean: [['Yes', 'true'], ['No', 'false']] };
  const flat = (v) => (Array.isArray(v) ? v.join(', ') : v == null ? '' : String(v));
  const texts = (v) => (v && typeof v === 'object' ? Object.values(v).flatMap(texts) : [String(v)]);
  /** A value the way the fields have it: text, an object of texts for typography, a list of those for shadows. */
  const loose = (type, v) => (type === 'typography' && v && typeof v === 'object' ? Object.fromEntries(Object.entries(v).map(([k, x]) => [k, flat(x)])) : type === 'shadow' && Array.isArray(v) ? v.map((s) => ({ ...Object.fromEntries(Object.entries(s).map(([k, x]) => [k, flat(x)])), inset: !!s.inset })) : flat(v));
  /** What was typed as the engine takes it: a colour may be typed without its #, and what is empty is left out. */
  const tight = (type, v) => {
    const color = (t) => (/^#?([0-9a-f]{3,4}|[0-9a-f]{6}|[0-9a-f]{8})$/i.test(t.trim()) ? '#' + t.trim().replace('#', '').toUpperCase() : t.trim()); if (typeof v === 'string') return type === 'color' ? color(v) : v.trim();
    return Array.isArray(v) ? v.map((s) => ({ ...s, ...Object.fromEntries(['offset-x', 'offset-y', 'blur', 'spread'].map((k) => [k, s[k]?.trim() || '0'])), color: color(s.color ?? '') })) : Object.fromEntries(Object.entries(v).map(([k, x]) => [k, x.trim()]).filter(([, x]) => x));
  };
  const START = { shadow: () => [{ ...LIGHT }], typography: () => ({ 'font-family': 'Inter', 'font-weight': '400', 'font-size': '14', 'line-height': '1.5' }) };
  /** The tokens a value of this type can refer to, and the values that are usual for it. */
  function offers(type, self, give, now) {
    const kinds = FIGURES.includes(type) || type === 'line-height' ? FIGURES : [type], l = [...K.effective().values()].filter((t) => kinds.includes(t.type) && !t.error && t.name !== self), fonts = type === 'font-family' ? Engine.fonts().map((f) => [f.name, f.family ?? f.name]) : USUAL[type] ?? [];
    return [...l.map((t) => ({ label: t.name, note: t.color ? null : t.shown, icon: t.color && dot(t.color, 'key'), checked: now === `{${t.name}}` || (t.color ? null : false), run: () => give(`{${t.name}}`) })), '-', ...fonts.map(([label, v]) => ({ label, checked: now === v, run: () => give(v) }))];
  }

  /**
   * Opens the window for a token {at, token}, or for a new one {at, type, value, set, then(name)}. What is there already changes as soon as a field is left;
   * a new one is made with Enter or the button. Everything that is wrong stands below its field, and is never written.
   */
  function edit({ at, token, type = 'color', value, set, then }) {
    if (!K.editable()) return; if (Kit.float?.at === at && !then) return Kit.float.close();
    const old = !!token, inFile = Engine.file().id, now = home(), into = token?.set ?? set ?? (then && !now?.on ? K.sets().filter((s) => s.on).pop() : null)?.id ?? now?.id ?? null; let base = token ?? null, asIs = () => ({ name: base.name, type: base.type, value: loose(base.type, base.value), note: base.note }), d = old ? asIs() : { name: '', type, value: value || START[type]?.() || '', note: '' };
    let seen = { name: old, value: old || !!value }, every = true, busy = false, said = null, picker = null, picked = -1, late = 0, box = null, gone = false, line = Promise.resolve(); // seen: errors are not told about fields nobody has touched yet; picked: the colour the picker is open for
    const look = () => { said = K.check(into, base?.id ?? null, { ...d, value: tight(d.type, d.value) }); }, again = () => { if (gone) return; look(); box?.redraw(); };
    const changed = () => old && (K.cleanName(d.name) !== base.name || d.note !== base.note || JSON.stringify(tight(d.type, d.value)) !== JSON.stringify(tight(base.type, loose(base.type, base.value))));
    /** Writes what differs, when it is right. One after the other, so that no change overtakes another. */
    function save() {
      clearTimeout(late); if (!old || !changed()) return; look(); const o = {}, name = K.cleanName(d.name), v = tight(d.type, d.value); if (name !== base.name && !said.name) o.name = name; if (d.note !== base.note) o.note = d.note; if (!said.value && JSON.stringify(v) !== JSON.stringify(tight(base.type, loose(base.type, base.value)))) o.value = v;
      if (!Object.keys(o).length) return; const { set: s, id } = base, all = every; base = { ...base, ...o }; line = line.then(() => K.changeToken(s, id, o, all)).then((ok) => { if (ok === false) bad('The token was not changed.'); }, (e) => { console.warn('[Studio]', e); bad('The token was not changed.'); });
    }
    async function create() {
      if (old || busy) return; seen = { name: true, value: true }; again(); if (said.name || said.value) return; busy = true; const name = K.cleanName(d.name); let made = null; const make = async () => { made = await K.makeToken(into, { ...d, name, value: tight(d.type, d.value) }); if (made) await then?.(name); }; try { await (then ? K.oneStep(make) : make()); } catch (e) { console.warn('[Studio]', e); }
      busy = false; if (!made) return bad('The token was not made.'); chosen = made.set; shut.delete('type ' + d.type); if (box && Kit.float === box) box.close(); panel.redraw();
    }
    const typed = (part, fn) => (t) => { seen[part] = true; fn(t); again(); if (part === 'value') picker?.follow(); }, left = () => { save(); again(); };
    /** Enter makes a new token. Escape puts back what a field of an existing one had. */
    const keys = (e) => { if (e.key === 'Enter' && !e.isComposing && !(e.shiftKey && e.target.tagName === 'TEXTAREA')) { if (e.target.tagName === 'TEXTAREA') { e.preventDefault(); e.target.blur(); } create(); } else if (e.key === 'Escape') { if (old) d = asIs(); if (e.target.tagName === 'TEXTAREA') { e.target.value = d.note; e.target.blur(); } again(); } };
    /** A field for one text of the value, with a menu of tokens and usual values. `get` and `set` reach the text inside the value. */
    function field(id, title, kind, get, set, { lead, tint = -1 } = {}) {
      const now = get(), full = (v) => { seen.value = true; set(/[-+*/(]\s*$/.test(now) ? now.trimEnd() + ' ' + v : v); again(); picker?.follow(); save(); }, list = offers(kind, old ? base.name : null, full, now), has = list.some((m) => m !== '-');
      const text = Kit.text({ id, title, placeholder: HINT[kind] ?? '', mono: kind === 'color', lead, value: now, ontype: typed('value', set), onset: (t) => { set(t); left(); }, onkey: keys }), more = has && ib('chevron-down', `Tokens for ${title.toLowerCase()}`, (n) => Kit.menu(n, list, { width: 232, right: true, search: list.length > 8 && 'Find' }), { small: true });
      if (kind !== 'color') return h('div', { class: 'with', key: id }, text, more); const c = tint < 0 ? said.color : colorOf(now);
      return h('div', { class: 'paint tinted', key: id }, h('button', { type: 'button', class: 'swatch', key: 'swatch', 'aria-label': 'Choose a color', 'data-tip': 'Choose a color', style: c ? 'background:' + Color.css({ type: 'solid', ...c }) : 'background:var(--bg3)', onclick: () => open(picked === tint && picker ? null : tint, get, set) }), text, more);
    }
    const colorOf = (v) => { const m = /^\{([^}]*)\}$/.exec(v.trim()), t = m && K.effective().get(m[1].trim()); return t ? t.color : Color.parse(v) ? { opacity: 1, ...Color.parse(v) } : null; };
    /** The colour picker inside the window; null closes it. A drag in it is written once it has come to rest. */
    function open(tint, get, set) {
      picker?.stop(); picker = null; if (tint != null) { picked = tint; const now = () => { const c = colorOf(get()) ?? (tint < 0 ? said?.color : null) ?? { color: '#D9D9D9', opacity: 1 }; return { type: 'solid', color: c.color.toLowerCase(), opacity: c.opacity }; };
        picker = Color.part({ paint: now, kinds: ['solid'], onset: (p) => { seen.value = true; set(hexOf(p)); look(); clearTimeout(late); if (old) late = setTimeout(save, 400); }, redraw: () => { if (!gone) box?.redraw(); } }); } box.redraw();
    }
    const row = (label, part, key = label) => h('div', { class: 'named', key }, h('span', { class: 'soft' }, label), part), wrong = (text, key) => h('p', { class: 'hint-of amiss', key, role: 'alert' }, text), inner = (tint) => picker && picked === tint && h('div', { class: 'inner', key: 'inner' + tint }, picker.view());
    function parts() { // the fields of the value
      const one = typeof d.value === 'string'; if (!COMPOSED.includes(d.type)) return [row('Value', field('value', 'Value', d.type, () => d.value, (v) => { d.value = v; })), d.type === 'color' && inner(-1)];
      const way = row('Value', Kit.segments([{ value: false, label: 'Own' }, { value: true, label: 'Another token' }], one, (ref) => { if (ref === one) return; open(null); const from = old && typeof base.value === 'object' ? loose(base.type, base.value) : START[d.type](); d.value = ref ? '' : from; seen.value = false; again(); }, { title: 'Value' }), 'way');
      if (one) return [way, row('Token', field('value', 'Token', d.type, () => d.value, (v) => { d.value = v; }))];
      if (d.type === 'typography') return [way, LETTERS.map(([k, label]) => row(label, field(k, label, k, () => d.value[k] ?? '', (v) => { d.value = { ...d.value, [k]: v }; })))];
      const at0 = (i, k) => [() => d.value[i]?.[k] ?? '', (v) => { d.value = d.value.map((s, j) => (j === i ? { ...s, [k]: v } : s)); }], cell = (i, k, title, letter) => field(k + i, title, 'dimensions', ...at0(i, k), { lead: h('span', { class: 'letter' }, letter) });
      return [way, d.value.map((s, i) => h('div', { class: 'lit', key: 'lit' + i }, row('Shadow', [Kit.select({ id: 'kind', title: 'Kind of shadow', value: !!s.inset, options: [{ value: false, label: 'Drop shadow' }, { value: true, label: 'Inner shadow' }], onset: (inset) => { at0(i, 'inset')[1](inset); left(); } }), d.value.length > 1 && ib('minus', 'Remove shadow', () => { open(null); d.value = d.value.filter((_, j) => j !== i); left(); })]),
        row('Offset', [cell(i, 'offset-x', 'X offset', 'X'), cell(i, 'offset-y', 'Y offset', 'Y')]), row('Blur', [cell(i, 'blur', 'Blur', 'B'), cell(i, 'spread', 'Spread', 'S')]), row('Color', field('color' + i, 'Color', 'color', ...at0(i, 'color'), { tint: i })), inner(i))), h('div', { class: 'across', key: 'more' }, Kit.button('Add shadow', () => { d.value = [...d.value, { ...LIGHT }]; left(); }, { icon: 'plus' }))];
    }
    function view() {
      const same = old ? K.twins(base.set, base.name) : 0, v = tight(d.type, d.value), out = !said.value && said.shown && (typeof v === 'string' ? said.shown.toLowerCase() !== v.toLowerCase() : texts(v).some((t) => /\{|\d\s*[*/+-]\s*\d/.test(t))) ? said.shown : null; // what it comes to, when that is not what is written
      return [row('Name', Kit.text({ id: 'name', title: 'Name', placeholder: 'color.brand.main', value: d.name, focus: !old, ontype: typed('name', (t) => { d.name = t; }), onset: (t) => { d.name = t; left(); }, onkey: keys })), seen.name && said.name && wrong(said.name, 'bad name'), same > 0 && h('div', { class: 'hint-of', key: 'every' }, Kit.check('Rename in all sets', every, (v) => { every = v; box.redraw(); })),
        !old && row('Type', Kit.select({ id: 'type', title: 'Type', value: d.type, options: MAKES.map((t) => ({ value: t, label: NAMED[t] })), onset: (t) => { open(null); const keep = FIGURES.includes(t) && FIGURES.includes(d.type); d = { ...d, type: t, value: keep ? d.value : START[t]?.() ?? '' }; seen.value = keep && seen.value; again(); } })), parts(), seen.value && said.value ? wrong(said.value, 'bad value') : out && h('p', { class: 'hint-of soft', key: 'out' }, `= ${out}`),
        row('Description', Kit.area({ id: 'note', title: 'Description', placeholder: 'Optional', value: d.note, ontype: (t) => { d.note = t; }, onset: (t) => { d.note = t; left(); }, onkey: keys })), !old && h('div', { class: 'across', key: 'make' }, Kit.button('Create token', create, { kind: 'primary', wide: true, off: !!(said.name || said.value) }))];
    }
    const off = Engine.on('tokens file rights', (names) => { // somebody else changed or deleted it, or it was undone
      if (names.has('file') && Engine.file().id !== inFile) return box.close(); if (!K.editable()) return box.close(); if (!old) return again(); const t = K.tokens(base.set).find((x) => x.id === base.id); if (!t) return line.then(() => K.tokens(base.set).some((x) => x.id === base.id) || box.close());
      if (t.name !== base.name || t.note !== base.note || JSON.stringify(t.value) !== JSON.stringify(base.value)) { const same = !changed(); base = t; if (same) d = asIs(); } again(); });
    look(); box = Kit.popover({ at, title: old ? `${NAMED[d.type] ?? 'Other'} token` : 'New token', width: 272, view, closed: () => { save(); gone = true; off(); picker?.stop(); } }); return box;
  }

  // ---- Themes and sets -----------------------------------------------------------------------------------------------------------
  /** The window of a theme, or of a new one: its name, its group and the sets it puts on. */
  function editTheme(at, theme) {
    const id = theme?.id ?? null, inFile = Engine.file().id, now = () => K.themes().find((t) => t.id === id), read = (t) => ({ name: t.name, group: t.group, sets: [...t.sets] }), alike = (k, a, b) => (k === 'sets' ? a.length === b.length && a.every((n) => b.includes(n)) : a.trim() === b.trim()), d = theme ? read(theme) : { name: '', group: K.themes().at(-1)?.group ?? '', sets: K.sets().filter((s) => s.on).map((s) => s.name) }; let touched = false, box = null, busy = false, base = theme ? read(theme) : null, sending = 0, gone = false; // base: the theme as it was last read or written
    const wrong = () => K.themeError(id, d), parts = ['name', 'group', 'sets'], refresh = () => { if (!gone) box.redraw(); };
    /** Takes in what was undone, or changed by somebody else, but not over what is being changed here. */
    const follow = () => { const t = now(); if (!t || sending) return; const n = read(t); for (const k of parts) if (alike(k, d[k], base[k])) d[k] = n[k]; base = n; };
    const save = () => {
      if (!id || !now() || wrong() || Engine.file().id !== inFile) return; const o = Object.fromEntries(parts.filter((k) => !alike(k, d[k], base[k])).map((k) => [k, k === 'sets' ? [...d.sets] : d[k].trim()])); if (!Object.keys(o).length) return;
      base = { ...base, ...o }; sending++; K.changeTheme(id, o).catch((e) => { console.warn('[Studio]', e); bad('The theme was not changed.'); }).finally(() => { sending--; if (!gone) follow(); refresh(); });
    };
    const create = async () => { if (id || busy) return; touched = true; box.redraw(); if (wrong()) return; busy = true; const made = await K.makeTheme(d); busy = false; if (made) box.close(); else bad('The theme was not made.'); };
    const text = (k, title, placeholder, focus) => h('div', { class: 'named', key: k }, h('span', { class: 'soft' }, title), Kit.text({ id: k, title, placeholder, value: d[k], focus, ontype: (t) => { d[k] = t; touched = true; box.redraw(); }, onset: (t) => { d[k] = t; save(); }, onkey: (e) => { if (e.key === 'Enter' && !e.isComposing) create(); else if (e.key === 'Escape' && id && now()) { d[k] = now()[k]; box.redraw(); } } }));
    const off = Engine.on('tokens file', () => { if (!K.editable() || (id && !now()) || Engine.file().id !== inFile) return box.close(); if (id) follow(); box.redraw(); });
    box = Kit.popover({ at, title: id ? 'Theme' : 'New theme', width: 256, closed: () => { save(); gone = true; off(); }, view: () => [text('name', 'Name', 'Dark', !id), text('group', 'Group', 'Optional'), touched && wrong() && h('p', { class: 'hint-of amiss', key: 'wrong', role: 'alert' }, wrong()), h('div', { class: 'picks scroll', key: 'sets', role: 'group', 'aria-label': 'Sets' }, h('b', null, 'Sets'), K.sets().map((s) => h('div', { key: s.id }, Kit.check(h('span', { class: 'cut' }, s.name), d.sets.includes(s.name), (yes) => { d.sets = yes ? [...d.sets, s.name] : d.sets.filter((n) => n !== s.name); save(); box.redraw(); })))),
      !id && h('div', { class: 'across', key: 'make' }, Kit.button('Create theme', create, { kind: 'primary', wide: true, off: !!wrong() }))] });
  }
  function download() { const name = Engine.file().name || 'tokens', url = URL.createObjectURL(new Blob([K.write()], { type: 'application/json' })), a = Object.assign(document.createElement('a'), { href: url, download: `${name} tokens.json` }); a.click(); setTimeout(() => URL.revokeObjectURL(url), 60000); }
  function upload() {
    const input = Object.assign(document.createElement('input'), { type: 'file', accept: '.json,application/json' }), inFile = Engine.file().id;
    input.onchange = async () => {
      const f = input.files[0]; if (!f) return; try {
        const found = K.parse(await f.text(), f.name), there = found.sets.filter((s) => K.sets().some((x) => x.name === s.name)).map((s) => s.name);
        if (there.length && !(await Kit.ask({ title: 'Replace sets?', body: `${there.length === 1 ? `“${there[0]}” is` : `“${there[0]}” and ${plural(there.length - 1, 'other set')} are`} in this file already. The tokens in ${there.length === 1 ? 'it' : 'them'} are replaced by those you import.`, yes: 'Replace' }))) return; if (Engine.file().id !== inFile || !K.editable()) return;
        await K.take(found); const n = K.sets().find((s) => s.name === found.sets[0].name); if (n) pick(n.id); Kit.toast(`${plural(found.count, 'token')} imported${found.left ? `, ${Kit.count(found.left)} left out because they cannot be read` : ''}`);
      } catch (e) { const said = e instanceof Error && /\.$/.test(e.message); if (!said) console.warn('[Studio]', e); bad(said ? e.message : 'These tokens could not be imported.'); } // what is wrong with the file is said in a sentence
    }; input.click();
  }
  /** Everything that is about all tokens: the themes, files, and whose tokens are used. */
  function settings(node) {
    const own = K.editable(), from = K.sources(), any = K.sets().length > 0;
    Kit.menu(node, [own && any && { label: 'New theme', icon: 'plus', run: () => editTheme(node) }, '-', ...(own ? K.themes().map((t) => ({ label: t.group ? `${t.group} / ${t.name}` : t.name, items: [{ label: 'Edit', run: () => editTheme(node, t) }, { label: 'Duplicate', run: () => K.copyTheme(t.id) }, { label: 'Delete', danger: true, run: () => K.removeTheme(t.id) }] })) : []), '-', own && { label: 'Import', icon: 'upload', run: upload }, any && { label: 'Export', icon: 'download', run: download }, '-',
      from.length > 0 && Engine.canEdit() && { label: 'Use the tokens of', items: [{ label: 'This file', checked: !from.some((s) => s.on), run: () => K.useSource(null) }, ...from.map((s) => ({ label: s.name, checked: s.on, run: () => K.useSource(s.id) }))] }], { right: true, width: 208 });
  }
  function themes() {
    const l = K.themes(), groups = [...new Set(l.map((t) => t.group))], edit = Engine.canEdit(), from = K.sources().find((s) => s.on);
    return h('div', { key: 'themes', class: 'sect' }, h('div', { class: 'cap' }, h('b', { class: 'grow' }, 'Theme'), (edit || K.sets().length > 0) && ib('sliders', 'Themes and files', settings)), from && h('p', { class: 'tell' }, `Tokens of “${from.name}”`),
      groups.map((g) => { const all = l.filter((t) => t.group === g), on = all.find((t) => t.on); return h('div', { class: 'theme-of', key: 'g ' + g }, g && h('span', { class: 'soft cut' }, g), Kit.select({ id: 'theme ' + g, title: g || 'Theme', off: !edit, value: on?.id ?? '', options: [...all.map((t) => ({ value: t.id, label: t.name })), '-', { value: '', label: 'No theme' }], onset: (id) => (id ? K.switchTheme(id) : on && K.switchTheme(on.id, false)) })); }));
  }

  const name = (w, value, title, set) => Kit.text({ id: 'name ' + (w.id ?? w.group ?? 'new'), class: 'rename', title, placeholder: 'Name', value, focus: true, onset: (t) => t.trim() && set(t), onleave: () => { if (writing === w) { writing = null; panel.redraw(); } } });
  const start = (w) => { writing = w; panel.redraw(); };
  function setMenu(e, s) {
    if (!K.editable()) return; const at = spot(e), up = K.step(s.path, s.label, false, -1, true), down = K.step(s.path, s.label, false, 1, true);
    Kit.menu(at, [{ label: 'Rename', run: () => start({ id: s.id }) }, { label: 'Duplicate', run: async () => { const id = await K.copySet(s.id); if (id) pick(id); } }, '-', { label: 'Move up', off: !up, run: () => K.step(s.path, s.label, false, -1) }, { label: 'Move down', off: !down, run: () => K.step(s.path, s.label, false, 1) }, '-', { label: 'Delete', danger: true, run: () => K.removeSets([s.id]) }], { width: 176 });
  }
  function groupMenu(e, path, ids) {
    if (!K.editable()) return; const at = spot(e), way = path.slice(0, -1), label = path.at(-1), may = (by) => K.step(way, label, true, by, true);
    Kit.menu(at, [{ label: 'Rename', run: () => start({ group: path.join('/') }) }, '-', { label: 'Move up', off: !may(-1), run: () => K.step(way, label, true, -1) }, { label: 'Move down', off: !may(1), run: () => K.step(way, label, true, 1) }, '-', { label: `Delete ${plural(ids.length, 'set')}`, danger: true, run: () => K.removeSets(ids) }], { width: 176 });
  }
  const box = (label, on, run) => h('button', { type: 'button', role: 'checkbox', class: 'check', key: 'box', 'aria-checked': on === M ? 'mixed' : String(on), 'aria-label': `Use ${label}`, 'data-tip': on === true ? 'Turn off' : 'Turn on', disabled: !Engine.canEdit(), onclick: (e) => { e.stopPropagation(); run(on !== true); }, ondblclick: (e) => e.stopPropagation() }, h('span', { class: 'box' }, on === M ? icon('minus', 12) : on ? icon('check', 12) : null));
  /** Arrow keys go through the rows, F2 changes a name. */
  const onRow = (run, rename) => (e) => { if (Kit.isField(e.target)) return; const by = { ArrowDown: 1, ArrowUp: -1 }[e.key]; if (by) { const all = [...e.currentTarget.parentNode.querySelectorAll('.set-of')]; all[all.indexOf(e.currentTarget) + by]?.focus(); } else if (e.key === 'F2' && rename) rename(); else if ((e.key === 'Enter' || e.key === ' ') && e.target === e.currentTarget) run(); else if (e.key === 'Escape') { e.target.blur(); Engine.typeOn(); } else return; e.preventDefault(); e.stopPropagation(); };
  function sets(now) {
    const l = K.sets(), own = K.editable(), rows = [], hidden = (path) => path.some((_, j) => folded('set ' + path.slice(0, j + 1).join('/'))); let last = [];
    for (const s of l) {
      let i = 0; while (i < s.path.length && s.path[i] === last[i]) i++; last = s.path; // the sets of a group stand together
      for (; i < s.path.length; i++) {
        const path = s.path.slice(0, i + 1), full = path.join('/'), key = 'set ' + full; if (hidden(path.slice(0, -1))) break; const inside = l.filter((x) => path.every((g, j) => x.path[j] === g)), n = inside.filter((x) => x.on).length, ids = inside.map((x) => x.id), pad = `padding-left:${8 + i * 16}px`, rename = own && (() => start({ group: full }));
        rows.push(writing?.group === full ? h('div', { key: 'write ' + key, class: 'page set-of', style: pad }, name(writing, path.at(-1), 'Name of the group', (t) => K.renameGroup(path, t).then((ok) => ok || bad('This name is taken already.'))))
          : h('div', { key, class: 'page set-of', style: pad, tabindex: 0, role: 'treeitem', 'aria-expanded': String(!folded(key)), onclick: () => fold(key), oncontextmenu: (e) => groupMenu(e, path, ids), onkeydown: onRow(() => fold(key), rename) }, box(path.at(-1), n === ids.length ? true : n ? M : false, (yes) => K.switchSets(ids, yes)), h('span', { class: 'cut' }, path.at(-1)), icon(folded(key) ? 'chevron-right' : 'chevron-down', 12)));
      }
      if (hidden(s.path)) continue; const pad = `padding-left:${8 + s.path.length * 16}px`, rename = own && (() => start({ id: s.id }));
      rows.push(writing?.id === s.id ? h('div', { key: 'write ' + s.id, class: 'page set-of', style: pad }, name(writing, s.label, 'Name of the set', (t) => { const next = [...s.path, t.trim()].join('/'), wrong = K.setError(s.id, next); if (wrong) bad(wrong); else K.renameSet(s.id, next); }))
        : h('div', { key: s.id, class: cls('page set-of', s.id === now?.id && 'on'), style: pad, tabindex: 0, role: 'treeitem', 'aria-selected': String(s.id === now?.id), 'data-tip': s.note || null, onclick: () => pick(s.id), ondblclick: rename || null, oncontextmenu: (e) => setMenu(e, s), onkeydown: onRow(() => pick(s.id), rename) }, box(s.name, s.on, (yes) => K.switchSets([s.id], yes)), h('span', { class: 'cut grow' }, s.label), h('span', { class: 'faint', key: 'count' }, Kit.count(s.count))));
    }
    if (writing?.id === null) rows.push(h('div', { key: 'write new', class: 'page set-of' }, name(writing, '', 'Name of the set', (t) => { const wrong = K.setError(null, t); if (wrong) bad(wrong); else K.makeSet(t).then((id) => id && pick(id)); })));
    return h('div', { key: 'sets', class: 'sect' }, h('div', { class: 'cap' }, h('b', { class: 'grow' }, 'Sets'), own && ib('plus', 'New set', () => start({ id: null }))), h('div', { role: 'tree', 'aria-label': 'Sets', class: 'sets-of' }, rows));
  }

  // ---- The tokens ------------------------------------------------------------------------------------------------------------------
  function chip(t) {
    const label = t.name.split('.').at(-1), on = used.has(t.name), last = t.over && K.sets().find((s) => s.id === K.effective().get(t.name)?.set), tip = `${t.name}: ${t.error ?? t.shown}${last ? `. “${last.label}” has another value, which is used` : ''}${t.note ? `. ${t.note}` : ''}`;
    return h('button', { type: 'button', key: t.id, 'data-id': t.id, class: cls('chip', on && 'on', t.error && 'amiss', t.over && 'weak'), 'aria-pressed': String(on), 'aria-label': `${t.name}, ${t.error ?? t.shown}`, 'data-tip': tip, onclick: (e) => use(t, e.currentTarget), oncontextmenu: (e) => chipMenu(t, spot(e), e.currentTarget) }, t.error ? icon('warning', 12) : t.color && dot(t.color), h('span', { class: 'cut' }, label), !t.error && !t.color && t.shown && h('span', { class: 'cut value' }, t.shown));
  }
  /** All types a token can have, those that go together in a block. */
  const typeMenu = (at, set) => Kit.menu(at, MAKES.flatMap((type, i) => [[1, 9, 11].includes(i) && '-', { label: NAMED[type], run: () => edit({ at, type, set }) }]), { width: 176 });
  function bunch(type, all, set) {
    const key = 'type ' + type, shutNow = folded(key) && !find, own = K.editable(), some = whole.has(type) || all.length <= MOST + 20 ? all : all.slice(0, MOST), groups = new Map(); if (!shutNow) for (const t of some) { const g = t.name.split('.').slice(0, -1).join('.'); if (groups.has(g)) groups.get(g).push(t); else groups.set(g, [t]); }
    return h('div', { key, class: 'sect type-of' }, h('div', { class: 'cap' }, h('button', { type: 'button', class: 'fold', 'aria-expanded': String(!shutNow), onclick: () => fold(key) }, h('b', null, NAMED[type]), icon(shutNow ? 'chevron-right' : 'chevron-down', 12)), own && ORDER.indexOf(type) < MAKES.length && ib('plus', `New token: ${NAMED[type].toLowerCase()}`, (at) => edit({ at, type, set }))),
      !shutNow && [...groups].map(([g, l]) => [g && h('p', { key: 'of ' + g, class: 'tell cut' }, g), h('div', { key: 'in ' + g, class: 'chips' }, l.map(chip))]), !shutNow && some !== all && h('div', { class: 'across', key: 'rest' }, Kit.button(`Show ${Kit.count(all.length - some.length)} more`, () => { whole.add(type); panel.redraw(); })));
  }
  function view() {
    if (!Engine.ready()) return null; const id = Engine.file().id; if (id !== file) { file = id; chosen = writing = null; find = ''; whole.clear(); } const l = K.sets(), own = K.editable(), now = home();
    if (!l.length && writing?.id !== null) return h('div', { key: 'none', class: 'none' }, h('p', null, K.sources().some((s) => s.on) ? 'The library has no tokens.' : own ? 'Tokens give a name to a color, a size or a font.' : 'This file has no tokens.'), own ? h('div', { class: 'both' }, Kit.button('New token', (n) => edit({ at: n })), ib('more', 'More', settings)) : K.sources().length > 0 && Engine.canEdit() && ib('sliders', 'Themes and files', settings));
    const all = now ? K.tokens(now.id) : [], words = find.trim().toLowerCase().split(/\s+/).filter(Boolean), some = words.length ? all.filter((t) => words.every((w) => t.name.toLowerCase().includes(w) || t.shown.toLowerCase().includes(w))) : all, types = new Map(); for (const t of some) { const k = NAMED[t.type] ? t.type : 'other'; if (types.has(k)) types.get(k).push(t); else types.set(k, [t]); }
    return h('div', { key: 'all', class: 'scroll grow of-tokens' }, themes(), sets(now), now && !now.on && all.length > 0 && h('div', { key: 'off', class: 'sect asleep' }, h('span', { class: 'soft grow' }, `“${now.label}” is off`), Engine.canEdit() && Kit.button('Turn on', () => K.switchSets([now.id], true))),
      all.length > MANY && h('div', { key: 'find', class: 'seek-in' }, Kit.text({ id: 'find', title: 'Find tokens', placeholder: 'Find tokens', lead: icon('search', 14), value: find, ontype: (t) => { find = t; panel.redraw(); }, onkey: (e, input) => { if (e.key === 'Escape') { find = ''; input.value = ''; panel.redraw(); } } }), find && ib('close', 'Clear search', () => { find = ''; panel.redraw(); })),
      ORDER.filter((t) => types.has(t)).map((t) => bunch(t, types.get(t), now.id)), words.length > 0 && !some.length && h('p', { key: 'nothing', class: 'tell' }, 'Nothing found.'), own && now && !words.length && h('div', { key: 'new', class: 'sect last' }, !all.length && h('p', { class: 'tell' }, 'No tokens in this set yet.'), h('div', { class: 'across' }, Kit.button('New token', (n) => typeMenu(n, now.id), { icon: 'plus' }))));
  }

  const panel = Kit.panel({ name: 'tokens', on: 'tokens file rights library', view }), ALL = [...new Set(Object.values(K.PLACES).flat())];
  panel.node.addEventListener('keydown', (e) => { if ((e.key === 'Enter' || e.key === ' ') && !Kit.isField(e.target)) e.stopPropagation(); }); // it presses the button; the canvas would go into a layer
  /** Which tokens the chosen layers have, looked up after a change of the choice or of a layer. Drawn again only when that differs. */
  function look() {
    const ids = K.has() ? Engine.selection().slice(0, 100) : []; const next = ids.length ? [...new Set(ALL.map((p) => K.at(p, ids)).filter((n) => typeof n === 'string' && n !== M))] : [], key = next.join('\n'); if (key === mark) return; mark = key; used = new Set(next); panel.redraw();
  }
  let stop = null;
  return { ...panel, start() { if (!stop) { stop = Engine.on('selection shapes tokens page', look); look(); } panel.start(); }, stop() { stop?.(); stop = writing = null; panel.stop(); }, choose };
})();
