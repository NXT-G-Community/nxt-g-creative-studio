// The panel on the right: people, present, share, the tabs with zoom, and in Design everything about the chosen layers.
// Prototype, Inspect and what stands in for the whole panel (comments, versions) are panels of their own.
// `s` is the chosen layers as one (Engine.merged). It is read again only after a change, and less often when that takes long.
const Right = (() => {
  const M = Engine.MIXED, cls = Kit.cls, ib = Kit.iconButton, upper = (t) => t[0].toUpperCase() + t.slice(1), list = (l) => (Array.isArray(l) ? l : []);
  let s = null, key = '', edit = true, parts = new Map(), tab = 'design', here = {}, pop = null, busy = false;

  // ---- Small parts --------------------------------------------------------------------------------------------------
  const head = (label, ...buttons) => h('header', null, h('b', { class: 'cut' }, label), buttons), line = (id, ...cells) => h('div', { class: 'prop', key: id }, cells), part = (label, buttons, ...rows) => h('section', { key: label, class: 'part' }, head(label, buttons), rows);
  /** A section with nothing in it: one quiet row, the whole of it adds. */
  const empty = (label, title, add, more) => edit && h('section', { key: label, class: 'part empty', onclick: add }, head(label, more, ib('plus', title, () => {})));
  const note = (text) => h('p', { class: 'soft', key: 'note' }, text), setter = (ids) => (v) => Engine.set(ids, v); // every section keeps the ids it was drawn with
  const token = (name, from = s) => { const t = from.tokens?.[name]; return typeof t === 'string' && t !== M ? t : null; };
  /** What a right click on a field does in a file with tokens: it offers those that fit `props`. */
  const pick = (props, ids, value) => (edit && props.length && Engine.tokens.has() ? (node) => Tokens.choose(node, props, ids, value) : null);
  /** One number of the layers. `label` is an icon or a letter; `t` is the name a token has for it, `all` are the names when it stands for several. */
  const num = (id, label, title, value, onset, { t, all = [t].filter(Boolean), of = s.ids, ...more } = {}) => Kit.number({ id, [ICONS[label] ? 'icon' : 'label']: label, title, value, onset, ids: key, off: !edit || value == null, token: t && token(t), pick: pick(all, of, value), ...more });
  /** A field with a small menu inside its right end. */
  const within = (field, shown, title, items) => h('div', { class: cls('within', shown && 'said'), key: field.props.key }, field, h('button', { type: 'button', 'aria-label': title, 'aria-haspopup': 'menu', 'data-tip': title, onclick: (e) => Kit.menu(e.currentTarget, items, { right: true }) }, shown || Kit.icon('chevron-down', 10)));
  const MANY = 300;
  /** Layers as one. Of very many only the first and one of every kind are compared, or the window would stand still; what is set goes to all. */
  function asOne(ids) {
    if (ids.length <= MANY) return Engine.merged(ids); const kinds = new Map(); for (const id of ids) { const t = Engine.row(id)?.type; if (t && !kinds.has(t)) kinds.set(t, id); }
    const m = Engine.merged([...new Set([...kinds.values(), ...ids.slice(0, MANY)])]); return m && { ...m, ids, count: ids.length };
  }
  /** The chosen layers of these kinds as one, null when there are none. */
  function only(name, types) {
    if (s.types.every((t) => types.includes(t))) return s; if (!parts.has(name)) { const ids = s.ids.filter((id) => types.includes(Engine.row(id)?.type)); parts.set(name, ids.length ? asOne(ids) : null); } return parts.get(name);
  }
  /** What sits in an instance keeps its place, and no component goes inside another. It walks, so it is looked up once for what is chosen. */
  function place() {
    if (here.place) return here.place; let looks = MANY; const role = (id) => Engine.row(id)?.component, some = s.ids.slice(0, MANY), up = [...new Set(some.flatMap((id) => Engine.parents(id)))].map(role), holds = (id) => role(id) === 'main' || Engine.children(id).some((k) => looks-- > 0 && holds(k));
    return here.place = { copied: up.includes('copy'), main: up.includes('main') || some.some(holds) };
  }
  /** A pop-up that belongs to the chosen layers: it closes when others are chosen, or when view() has nothing left to show. */
  function float(at, title, view, { width, closed } = {}) {
    if (Kit.float?.at === at) return Kit.float.close(); let me = null;
    me = Kit.popover({ at, title, width, closed: () => { if (pop === me) pop = null; closed?.(); }, view: () => { const t = view(); if (!t) queueMicrotask(() => me?.close()); return t; } }); pop = me;
  }
  /** Changes one item of a list (fills, strokes, shadows) the way it is at this moment; null takes it out. */
  function item(ids, name, i, fn) { const l = Engine.shape(ids[0])?.[name]; if (!Array.isArray(l) || !l[i]) return; const n = fn(l[i]); Engine.set(ids, { [name]: n ? l.map((p, j) => (j === i ? n : p)) : l.filter((_, j) => j !== i) }); }
  /** For the picker: the paint as it is now. Null, which closes it, when others are chosen or when a paint came or went. */
  const reader = (ids, name, i, count) => { const k = key; return () => { const l = Engine.selection().join() === k ? list(Engine.shape(ids[0])?.[name]) : []; return l.length === count ? l[i] : null; }; };

  /** The name of a style, in the place of the values it stands for. */
  const chip = (o, what, lead, run, drop, more) => h('div', { class: 'style of-style', key: 'worn' }, h('button', { type: 'button', class: 'grow', key: 'name', disabled: !edit, 'data-tip': `${what}: ${Engine.library.full(o)}`, onclick: (e) => run(e.currentTarget) }, lead, h('span', { class: 'cut' }, Engine.library.full(o)), more), edit && ib('unlink', 'Detach style', drop, { tone: 'late' }));
  /**
   * Opens the colour styles for all the fills or strokes of layers. The style that is chosen takes the place of the first one;
   * when the layers differ it replaces what they have. `fresh` is what there is to begin with without any.
   */
  const shelf = (name, title, ids, fresh) => edit && h('span', { class: 'hush', key: 'styles', onclick: (e) => e.stopPropagation() }, ib('variable', 'Color styles', (at) => {
    const k = key, all = () => list(asOne(ids)?.[name]); Color.open({ at, title, styles: true, tab: 'libraries', paint: () => (Engine.selection().join() === k && Engine.canEdit() ? all()[0] ?? fresh : null), onset: (p) => Engine.set(ids, { [name]: [p, ...all().slice(1)] }) });
  }));

  /** Swatch, hex, opacity, and what stands behind it. With `styles` it can follow a colour style, and shows its name when it does. */
  function paint(p, { id, title, read, kinds, alpha = true, mark, tokens, layer, onset, hide, remove, styles }) {
    const o = styles && !mark && Component.styleOf('color', p), open = (e) => { if (!(e.altKey && tokens)) Color.open({ at: e.currentTarget, title, paint: read, kinds, alpha, onset, styles, layer, tab: o ? 'libraries' : 'custom' }); };
    if (o) return h('div', { class: 'prop', key: id }, chip(o, title, h('span', { class: cls('swatch', p.hidden && 'pale'), style: 'background:' + Color.css(p) }), (at) => open({ currentTarget: at }), () => onset({ ...p, library: null, file: null }), p.opacity !== o.paint.opacity && h('span', null, Math.round(p.opacity * 100) + '%')), edit && h('div', { class: 'end' }, hide && ib(p.hidden ? 'eye-off' : 'eye', p.hidden ? 'Show' : 'Hide', hide), remove && ib('minus', 'Remove', remove)));
    const hex = (t) => { const c = Color.parse(t); if (c) onset({ ...p, ...(alpha ? c : { color: c.color }) }); };
    return h('div', { class: 'prop', key: id }, h('div', { class: cls('paint', mark && 'token', p.hidden && 'pale'), 'data-tip': mark ? `${title}: ${mark}` : null, ...(tokens && { oncontextmenu: (e) => { e.preventDefault(); tokens(e.currentTarget); }, onmousedown: (e) => { if (e.altKey) e.preventDefault(); }, onclick: (e) => { if (e.altKey) { e.preventDefault(); tokens(e.currentTarget); } } }) },
      h('button', { type: 'button', class: 'swatch', key: 'swatch', style: 'background:' + Color.css(p), disabled: !edit, 'aria-label': `${title}, ${Color.label(p)}`, 'data-tip': edit ? 'Choose a color' : null, onclick: open }), p.type === 'solid' ? Kit.text({ id: 'hex', title: 'Hex', mono: true, off: !edit, value: Color.label(p), onset: hex }) : h('button', { type: 'button', class: 'grow name', key: 'name', disabled: !edit, onclick: (e) => open({ altKey: e.altKey, currentTarget: e.currentTarget.previousSibling }) }, Color.label(p)),
      alpha && Kit.number({ id: 'opacity', title: 'Opacity', value: p.opacity, by: 100, unit: '%', min: 0, max: 1, digits: 0, ids: key, off: !edit, onset: (opacity) => onset({ ...p, opacity }) })),
    edit && (hide || remove) && h('div', { class: 'end' }, hide && ib(p.hidden ? 'eye-off' : 'eye', p.hidden ? 'Show' : 'Hide', hide), remove && ib('minus', 'Remove', remove)));
  }

  // ---- The top: people and tabs ---------------------------------------------------------------------------------------
  const SHOWN = 4;
  function people() {
    const all = Engine.people(), some = all.length > SHOWN ? all.slice(0, SHOWN) : all, rest = all.slice(some.length), say = (p) => p.name + (p.me ? ' (you)' : '');
    return h('div', { class: 'people', key: 'people' }, h('div', { class: cls('faces', all.length > 3 && 'close') }, some.map((p) => Kit.face(p, { key: p.id, tip: say(p), live: !p.me && p.color })), rest.length > 0 && h('span', { key: 'rest', class: 'face rest', 'data-tip': rest.map(say).join(', ') }, '+' + rest.length)),
      h('span', { class: 'grow' }), Engine.can('present') && ib('play', 'Present', () => Engine.present()), !CONFIG.offline && Kit.button('Share', (n) => Share.open(n), { kind: 'primary' }));
  }
  const PARTS = { prototype: Prototype, inspect: Inspect }; let side = null; // side: the panel that stands in for the tabs, for example the comments
  const running = () => side ?? PARTS[tab];
  /** Changes which part is shown, and lets only that one run. */
  function turn(fn) { const was = running(), arrows = off && !side && tab === 'prototype'; fn(); const now = running(), next = off && !side && tab === 'prototype'; if (was !== now) { if (off) { was?.stop(); now?.start(); } Kit.float?.close(); } if (arrows !== next) Engine.prototype(next); read(); }
  function show(next) { if (Shell.closed()) Shell.toggle(); if (next !== tab || side) turn(() => { tab = next; side = null; }); }
  /** Shows a panel in the place of the tabs, until it is called with null. The part draws its own heading, with a way to close it. */
  function aside(part) { if (part !== side) turn(() => { side = part; }); }
  const tabs = () => h('nav', { key: 'tabs', role: 'tablist' }, ['design', 'prototype', 'inspect'].map((t) => h('button', { type: 'button', role: 'tab', class: t === tab ? 'on' : '', 'aria-selected': String(t === tab), onclick: () => show(t) }, upper(t))), h('span', { class: 'grow' }), h('button', { type: 'button', class: 'zoom', 'aria-label': 'Zoom', 'aria-haspopup': 'menu', 'data-tip': 'Zoom', onclick: (e) => Tools.zoomMenu?.(e.currentTarget) }, Math.round(Engine.zoom() * 100) + '%', Kit.icon('chevron-down', 12)));

  // ---- Nothing is chosen: the page ---------------------------------------------------------------------------------------
  function page() {
    if (!Engine.ready()) return []; // the file is still on its way
    const color = Color.parse(Engine.page.background())?.color ?? '#e8e9ea', c = Engine.claude(), on = c?.state === 'connected', soon = c?.state === 'connecting';
    return [h('div', { class: 'title', key: 'title' }, h('b', { class: 'cut' }, Engine.pages().find((p) => p.current)?.name ?? 'Page')),
      part('Page', null, paint({ type: 'solid', color, opacity: 1 }, { id: 'back', title: 'Page color', kinds: ['solid'], alpha: false, read: () => (Engine.selection().length ? null : { type: 'solid', color: Color.parse(Engine.page.background())?.color ?? color, opacity: 1 }), onset: (p) => Engine.page.setBackground(p.color) })),
      c && part('Claude', null, note(!c.key ? 'Claude needs a key before it can draw here.' : on ? 'Connected. Claude draws on the page that is open here.' : soon ? 'Connecting…' : 'Not connected. Connect it to let Claude draw on this page.'), !soon && h('div', { class: 'across' }, c.key ? Kit.button(on ? 'Disconnect' : 'Connect', () => Engine.connectClaude(!on)) : Kit.button('Make a key', () => Tabs.visit('access'))))];
  }

  // ---- What kind of layer ---------------------------------------------------------------------------------------------------
  const KIND = { frame: 'Frame', group: 'Group', rect: 'Rectangle', circle: 'Ellipse', path: 'Path', text: 'Text', bool: 'Boolean', image: 'Image', svg: 'SVG' };
  const SIZES = { Phone: [['iPhone 17', 402, 874], ['iPhone 17 Pro Max', 440, 956], ['iPhone SE', 375, 667], ['Android', 412, 917]], Tablet: [['iPad mini', 744, 1133], ['iPad Pro 11"', 834, 1194], ['iPad Pro 13"', 1032, 1376]], Desktop: [['Laptop', 1280, 832], ['Desktop', 1440, 1024], ['Wide desktop', 1920, 1080]], Social: [['Square post', 1080, 1080], ['Portrait post', 1080, 1350], ['Story', 1080, 1920], ['Slide 16:9', 1920, 1080]] };
  function title() {
    const ids = s.ids, set = setter(ids), one = s.count === 1, role = Component.title(s), name = !one ? `${s.count} selected` : s.mask ? 'Mask group' : role ? role : s.componentRoot && s.component ? (s.component === 'main' ? 'Component' : 'Instance') : KIND[s.type] ?? 'Layer', { copied, main } = edit ? place() : { copied: true };
    const fixed = s.sizing ? { sizing: { h: 'fix', v: 'fix' } } : {}, resize = (w, t) => (s.ratio ? Engine.together(() => { set({ ratio: false, ...fixed, w, h: t }); set({ ratio: true }); }) : set({ ...fixed, w, h: t }));
    const sizes = (node) => Kit.menu(node, Object.entries(SIZES).map(([label, all]) => ({ label, items: all.map(([n, w, t]) => ({ label: n, note: `${w} × ${t}`, run: () => resize(w, t) })) })));
    return h('div', { class: 'title', key: 'title' }, one && s.type === 'frame' && role !== 'Variants' && edit ? h('button', { type: 'button', class: 'kind', 'aria-haspopup': 'menu', 'data-tip': 'Frame sizes', onclick: (e) => sizes(e.currentTarget) }, h('b', null, name), Kit.icon('chevron-down', 12)) : h('b', null, name), h('span', { class: 'grow' }),
      edit && role === 'Variants' && ib('plus', 'Add variant', () => Engine.library.addVariant(ids[0])), edit && s.locked === true && ib('lock', 'Unlock', () => set({ locked: false }), { key: 'mod+shift+l' }), !copied && !main && ib('component', 'Create component', () => Engine.act('component'), { key: 'mod+alt+k' }), !copied && (one && s.mask ? ib('mask', 'Remove mask', () => Engine.act('unmask'), { on: true, key: 'mod+shift+m' }) : (!one || (/^(group|bool)$/.test(s.type) && !s.component)) && ib('mask', 'Use as mask', () => Engine.act('mask'), { key: 'mod+m' })));
  }

  // ---- Position -------------------------------------------------------------------------------------------------------------
  const SIDES = { h: [['left', 'Left'], ['right', 'Right'], ['leftright', 'Left and right'], ['center', 'Center'], ['scale', 'Scale']], v: [['top', 'Top'], ['bottom', 'Bottom'], ['topbottom', 'Top and bottom'], ['center', 'Center'], ['scale', 'Scale']] };
  /** What the frame does with the layer when it grows. The sides of the small drawing can be clicked. */
  function constraints() {
    const c = s?.constraints; if (!c) return null; const ids = s.ids, put = (o) => Engine.set(ids, { constraints: o }), has = (way, side) => c[way] !== M && (c[way] === side || (c[way] === 'leftright' && way === 'h' && side !== 'center') || (c[way] === 'topbottom' && way === 'v' && side !== 'center'));
    const flip = (way, side) => { const [a, b] = way === 'h' ? ['left', 'right'] : ['top', 'bottom'], both = a + b, other = side === a ? b : a, now = c[way]; put({ [way]: side === 'center' ? (now === side ? 'scale' : side) : now === side ? 'scale' : now === both ? other : now === other ? both : side }); };
    const bar = (way, side, name) => h('button', { type: 'button', class: cls('pin', way, 'to-' + side, has(way, side) && 'on'), 'aria-label': name, 'data-tip': name, onclick: () => flip(way, side) }), choice = (way, name) => Kit.select({ id: way, title: name, value: c[way], options: SIDES[way].map(([value, label]) => ({ value, label })), onset: (v) => put({ [way]: v }) });
    return h('div', { class: 'pins' }, h('div', { class: 'pinned' }, h('i', { class: 'core' }), bar('v', 'top', 'Top'), bar('h', 'left', 'Left'), bar('h', 'right', 'Right'), bar('v', 'bottom', 'Bottom'), bar('h', 'center', 'Horizontal center'), bar('v', 'center', 'Vertical center')), h('div', { class: 'stack' }, choice('h', 'Horizontal'), choice('v', 'Vertical')));
  }
  function position() {
    const set = setter(s.ids), one = s.count === 1, flowing = s.absolute === false || s.absolute === M, still = !edit || flowing || (one && Engine.row(s.ids[0])?.parent === Engine.ROOT), align = (way, all) => Kit.segments(all.map(([value, t]) => ({ value, icon: 'align-' + value, title: t })), null, (v) => Engine.align(v), { off: still, title: way });
    const spread = (node) => Kit.menu(node, [{ label: 'Spread horizontally', icon: 'padding-h', run: () => Engine.align('horizontal') }, { label: 'Spread vertically', icon: 'padding-v', run: () => Engine.align('vertical') }], { right: true });
    return part('Position', null, line('align', align('Align horizontally', [['left', 'Align left'], ['hcenter', 'Align horizontal centers'], ['right', 'Align right']]), align('Align vertically', [['top', 'Align top'], ['vcenter', 'Align vertical centers'], ['bottom', 'Align bottom']]), edit && s.count > 2 && ib('gap', 'Spread evenly', spread)),
      line('xy', num('x', 'X', 'X position', s.x, (x) => set({ x }), { t: 'x', off: !edit || flowing }), num('y', 'Y', 'Y position', s.y, (y) => set({ y }), { t: 'y', off: !edit || flowing }), edit && s.constraints && ib('constraints', 'Constraints', (n) => float(n, 'Constraints', constraints))),
      line('turn', num('r', 'R', 'Rotation', s.rotation, (rotation) => set({ rotation }), { unit: '°', t: 'rotation' }), edit && h('div', { class: 'flips' }, ib('flip-h', 'Flip horizontally', () => Engine.act('flipX'), { key: 'shift+h' }), ib('flip-v', 'Flip vertically', () => Engine.act('flipY'), { key: 'shift+v' }))),
      s.absolute != null && h('div', { class: 'prop one', key: 'absolute' }, Kit.check('Absolute position', s.absolute, (absolute) => set({ absolute }), { off: !edit })));
  }

  // ---- Layout ----------------------------------------------------------------------------------------------------------------
  /** What auto layout the chosen frames have: 'free', 'column', 'row' or 'grid'. Null when they differ. */
  const flowOf = (ids) => { const all = new Set(ids.slice(0, MANY).map((id) => { const r = Engine.row(id); return !r?.layout ? 'free' : r.layout === 'grid' ? 'grid' : (r.dir ?? 'row').split('-')[0]; })); return all.size === 1 ? [...all][0] : null; };
  /** What the parts of grid.js share with this panel. */
  const by = () => ({ edit, key, here, line, part, empty, note, within, float, now: () => panel.now() });
  const STEPS = ['start', 'center', 'end'], LINES = ['text-left', 'text-center', 'text-right'], SPREAD = [['start', 'Packed'], ['space-between', 'Space between'], ['space-around', 'Space around'], ['space-evenly', 'Space evenly']];
  /** Where the content sits, as nine places. With the space spread out only the other direction can be chosen. A reversed order does not change the side. */
  function nine(l) {
    const set = setter(s.ids), column = /^column/.test(l.dir), spread = /^space/.test(l.justify);
    return h('div', { class: cls('nine', !column && 'upright'), role: 'radiogroup', 'aria-label': 'Align content' }, [0, 1, 2].flatMap((y) => [0, 1, 2].map((x) => { const justify = STEPS[column ? y : x], cross = column ? x : y, align = STEPS[cross], on = align === l.align && (spread || justify === l.justify), name = `${['Top', 'Middle', 'Bottom'][y]} ${['left', 'center', 'right'][x]}`; return h('button', { type: 'button', role: 'radio', 'aria-checked': String(on), 'aria-label': name, 'data-tip': name, disabled: !edit, class: on ? 'on' : '', onclick: () => set({ layout: { align, ...(spread ? {} : { justify }) } }) }, on ? Kit.icon(LINES[cross], 14) : null); })));
  }
  const WAYS = { fix: ['', 'Fixed'], auto: ['Hug', 'Hug contents'], fill: ['Fill', 'Fill container'] };
  function layout() {
    const s0 = s, set = setter(s.ids), l = s.layout, flex = l?.type === 'flex', grid = l?.type === 'grid', frames = s.types.every((t) => t === 'frame'), texts = s.text, dir = frames ? flowOf(s.ids) : null, off = !edit;
    const size = (k, label, name) => {
      const way = k === 'w' ? 'h' : 'v', z = s.sizing, now = z?.[way], choices = z ? [['fix', true], ['auto', z.canHug === true], ['fill', z.canFill === true]].filter(([, ok]) => ok) : [];
      const field = num(k, label, name, s[k], (v) => set({ ...(now && now !== 'fix' ? { sizing: { [way]: 'fix' } } : {}), [k]: v }), { min: 0, t: k === 'w' ? 'width' : 'height' });
      return edit && choices.length > 1 ? within(field, WAYS[now]?.[0] || null, `${name}: ${WAYS[now]?.[1] ?? 'Mixed'}`, choices.map(([value]) => ({ label: WAYS[value][1], checked: value === now, run: () => set({ sizing: { [way]: value } }) }))) : field;
    };
    const gaps = flex || grid, row = dir === 'row', gap = (i, id, name, icon) => num(id, icon, name, Array.isArray(l.gap) ? l.gap[i] : l.gap, (v) => set({ layout: { gap: i ? [null, v] : [v, null] } }), { min: 0, t: i ? 'column-gap' : 'row-gap' });
    const pad = l && Array.isArray(l.padding) ? l.padding : null, two = (i) => (!pad || pad[i] !== pad[i + 2] ? M : pad[i]), each = (at, v) => (pad ? set({ layout: { padding: pad.map((_, i) => (at.includes(i) ? v : null)) } }) : Engine.together(() => { for (const id of s0.ids) { const p = Engine.shape(id)?.layout?.padding; if (p) Engine.set(id, { layout: { padding: p.map((_, i) => (at.includes(i) ? v : null)) } }); } }));
    const side = (id, icon, name, at, value) => num(id, icon, name, value, (v) => each(at, v), { min: 0, t: 'p' + (at[0] + 1), all: at.map((i) => 'p' + (i + 1)) }), four = here.padding ?? (!!pad && (pad[0] !== pad[2] || pad[1] !== pad[3]));
    return part('Layout', edit && !l && !(s.count === 1 && frames) && !place().copied && ib('flow-free', 'Add auto layout', () => Engine.act('autoLayout'), { key: 'shift+a' }),
      frames && line('flow', h('div', { class: 'both' }, Kit.segments([{ value: 'free', icon: 'flow-free', title: 'Free' }, { value: 'column', icon: 'flow-column', title: 'Column' }, { value: 'row', icon: 'flow-row', title: 'Row' }, { value: 'grid', icon: 'flow-grid', title: 'Grid' }], dir, (v) => v !== dir && Engine.grid.turn(s0.ids, v === 'free' ? null : v), { off, title: 'Auto layout' }))),
      line('size', size('w', 'W', 'Width'), size('h', 'H', 'Height'), edit && ib(s.ratio === true ? 'lock' : 'unlock', s.ratio === true ? 'Unlock proportions' : 'Lock proportions', () => set({ ratio: s0.ratio !== true }), { on: s.ratio === true })),
      texts && line('grow', h('div', { class: 'both' }, Kit.segments(GROW.map(([value, name, icon]) => ({ value, icon, title: name })), texts.grow, (grow) => set({ text: { grow } }), { off, title: 'Resizing' }))),
      flex && h('div', { class: 'prop tall', key: 'place' }, nine(l), h('div', { class: 'stack' }, gap(row ? 1 : 0, 'gap', 'Gap between items', 'gap'), Kit.select({ id: 'spread', title: 'Spacing', off, value: /^space/.test(l.justify) ? l.justify : 'start', shown: l.justify === M ? 'Mixed' : { 'space-between': 'Between', 'space-around': 'Around', 'space-evenly': 'Evenly' }[l.justify] ?? 'Packed', options: SPREAD.map(([value, label]) => ({ value, label })), onset: (justify) => set({ layout: { justify } }) }))),
      grid && Grid.layout(s.ids, by(), [h('div', { key: 'columns', class: 'whole' }, gap(1, 'across', 'Gap between columns', 'gap')), h('div', { key: 'rows', class: 'turn1' }, gap(0, 'down', 'Gap between rows', 'gap'))]),
      flex && l.wrap === true && line('cross', gap(row ? 0 : 1, 'cross', row ? 'Gap between rows' : 'Gap between columns', row ? 'padding-v' : 'padding-h')),
      gaps && (four ? [line('pad1', side('p3', 'L', 'Padding left', [3], pad?.[3] ?? M), side('p1', 'R', 'Padding right', [1], pad?.[1] ?? M), ib('sliders', 'Padding of each side', () => { here.padding = false; panel.now(); }, { on: true })), line('pad2', side('p0', 'T', 'Padding top', [0], pad?.[0] ?? M), side('p2', 'B', 'Padding bottom', [2], pad?.[2] ?? M))]
        : line('pad', side('ph', 'padding-h', 'Horizontal padding', [1, 3], two(1)), side('pv', 'padding-v', 'Vertical padding', [0, 2], two(0)), edit && ib('sliders', 'Padding of each side', () => { here.padding = true; panel.now(); }))),
      grid && s.count === 1 && Grid.lines(s.ids[0], by()),
      s.shown != null && h('div', { class: 'prop one', key: 'shown' }, Kit.check('Show in presentation', s.shown, (shown) => set({ shown }), { off })),
      (s.clip != null || flex) && h('div', { class: 'prop one', key: 'clip' }, s.clip != null && Kit.check('Clip content', s.clip, (clip) => set({ clip }), { off }), flex && Kit.check('Wrap', l.wrap, (wrap) => set({ layout: { wrap } }), { off })), flex && /reverse$/.test(l.dir) && h('div', { class: 'prop one', key: 'back' }, Kit.check('Reverse order', true, () => set({ layout: { dir } }), { off })));
  }

  // ---- Appearance --------------------------------------------------------------------------------------------------------------
  const BLENDS = ['normal', '-', 'darken', 'multiply', 'color-burn', '-', 'lighten', 'screen', 'color-dodge', '-', 'overlay', 'soft-light', 'hard-light', '-', 'difference', 'exclusion', '-', 'hue', 'saturation', 'color', 'luminosity'], words = (t) => upper(t.replace('-', ' '));
  function appearance() {
    const set = setter(s.ids), now = s, c = only('corners', ['frame', 'rect', 'image']), r = c && c.corners, equal = Array.isArray(r) ? (r.every((n) => n === r[0]) ? r[0] : M) : r, four = r && (here.corners ?? equal === M) && Array.isArray(r), blend = s.blend === M ? 'mixed' : words(s.blend).toLowerCase();
    const corner = (i, name) => h('div', { class: 'turn' + i, key: 'c' + i }, num('c' + i, 'radius', name, r[i], (v) => Engine.set(c.ids, { corners: r.map((_, j) => (j === i ? v : null)) }), { min: 0, t: 'r' + (i + 1), of: c.ids }));
    return part('Appearance', edit && [ib('swatch', `Blend mode: ${blend}`, (n) => Kit.menu(n, BLENDS.map((b) => (b === '-' ? b : { label: words(b), checked: b === s.blend, run: () => set({ blend: b }) })), { right: true, width: 160 }), { on: s.blend !== 'normal' }), ib(s.hidden === true ? 'eye-off' : 'eye', s.hidden === true ? 'Show' : 'Hide', () => set({ hidden: now.hidden !== true }), { key: 'mod+shift+h' })],
      line('opacity', num('o', 'O', 'Opacity', s.opacity, (opacity) => set({ opacity }), { by: 100, unit: '%', min: 0, max: 1, digits: 0, t: 'opacity' }), r && num('c', 'C', 'Corner radius', equal, (v) => Engine.set(c.ids, { corners: [v, v, v, v] }), { min: 0, t: 'r1', all: ['r1', 'r2', 'r3', 'r4'], of: c.ids }), r && edit && Array.isArray(r) && ib('radius', 'Each corner', () => { here.corners = !four; panel.now(); }, { on: !!four })),
      four && [line('top', corner(0, 'Top left'), corner(1, 'Top right')), line('bottom', corner(3, 'Bottom left'), corner(2, 'Bottom right'))]);
  }

  // ---- Typography ----------------------------------------------------------------------------------------------------------------
  const GROW = [['auto-width', 'Auto width', 'text'], ['auto-height', 'Auto height', 'text-left'], ['fixed', 'Fixed size', 'frame']], WEIGHTS = { 100: 'Thin', 200: 'Extra light', 300: 'Light', 400: 'Regular', 500: 'Medium', 600: 'Semibold', 700: 'Bold', 800: 'Extra bold', 900: 'Black' };
  const weight = (v) => (WEIGHTS[v.weight] ?? v.name) + (v.style === 'italic' ? ' italic' : ''), FEW = [10, 11, 12, 13, 14, 16, 18, 20, 24, 28, 32, 40, 48, 64, 80, 96];
  /** Changes the font and keeps the weight as near as the new one has it. */
  function useFont(ids, id, was) {
    const f = Engine.font(id); if (!f) return; const near = (v) => Math.abs(v.weight - (parseInt(was.weight) || 400)) + (v.style === (was.style === 'italic' ? 'italic' : 'normal') ? 0 : 1000), v = [...f.variants].sort((a, b) => near(a) - near(b))[0];
    Engine.set(ids, { text: { fontId: id, family: f.family, ...(v ? { variant: v.id, weight: v.weight, style: v.style } : {}) } });
  }
  function fontMenu(node, ids, t) { // the one in use first, then those of the team, then the rest
    const all = Engine.fonts(), put = (f) => ({ label: f.name, checked: f.id === t.fontId, run: () => useFont(ids, f.id, t) }), now = all.filter((f) => f.id === t.fontId), own = all.filter((f) => f.own && f.id !== t.fontId);
    Kit.menu(node, [...now.map(put), '-', ...own.map(put), '-', ...all.filter((f) => !f.own && f.id !== t.fontId).map(put)], { search: 'Find a font', width: 224 });
  }
  function typeMore() {
    const w = s && only('text', ['text']), t = w?.text; if (!t) return null; const put = (o) => Engine.set(w.ids, { text: o }), row = (id, label, field) => h('div', { class: 'named', key: id }, h('span', { class: 'soft' }, label), field);
    return [row('case', 'Case', Kit.segments([{ value: 'none', icon: 'minus', title: 'As typed' }, { value: 'uppercase', label: 'AG', title: 'Uppercase' }, { value: 'lowercase', label: 'ag', title: 'Lowercase' }, { value: 'capitalize', label: 'Ag', title: 'Title case' }], t.transform ?? 'none', (transform) => put({ transform }), { title: 'Case' })),
      row('line', 'Decoration', Kit.segments([{ value: 'none', icon: 'minus', title: 'None' }, { value: 'underline', label: h('u', null, 'U'), title: 'Underline' }, { value: 'line-through', label: h('s', null, 'S'), title: 'Strikethrough' }], t.decoration ?? 'none', (decoration) => put({ decoration }), { title: 'Decoration' })),
      row('grow', 'Resizing', Kit.select({ title: 'Resizing', value: t.grow, options: GROW.map(([value, label]) => ({ value, label })), onset: (grow) => put({ grow }) }))];
  }
  function typography() {
    const w = only('text', ['text']), t = w?.text; if (!t) return null; const put = (o) => Engine.set(w.ids, { text: o }), off = !edit, f = t.fontId && t.fontId !== M ? Engine.font(t.fontId) : null, sized = typeof t.size === 'number' && t.size > 0, style = token('typography', w), mark = (name, field) => { const tokens = pick([name], w.ids); return h('div', { key: name, class: cls('whole', token(name, w) && 'marked'), 'data-tip': token(name, w), oncontextmenu: tokens && ((e) => tokens(e.currentTarget)) }, field); };
    const n = (id, icon, name, value, onset, { t: k, ...more }) => num(id, icon, name, value, onset, { ...more, token: token(k, w), all: [k], of: w.ids }), at = f?.variants.find((v) => v.id === t.variant);
    const worn = Component.styleOf('text', t), styles = (node) => Component.textStyles(node, w.ids, () => asOne(w.ids)?.text ?? null), high = (x) => +x.toFixed(1);
    return part('Typography', edit && ib('library', 'Text styles', styles), style && h('div', { class: 'prop', key: 'style' }, h('div', { class: 'style cut', 'data-tip': 'Text style: ' + style }, Kit.icon('variable', 14), h('span', { class: 'cut' }, style)), edit && ib('unlink', 'Detach token', () => Engine.tokens.takeOff(['typography'], w.ids))),
      worn ? line('worn', chip(worn, 'Text style', h('span', { class: 'ag', style: 'font:' + Engine.library.face(worn.text, 12) }, 'Ag'), styles, () => put({ library: null }), h('span', null, `${high(worn.text.size)}/${high(worn.text.size * worn.text.lineHeight)}`))) : [line('family', h('div', { class: 'both' }, mark('font-family', Kit.select({ id: 'family', title: 'Font', off, value: t.fontId, shown: t.fontId === M || t.family === M ? 'Mixed' : f?.name ?? t.family ?? '', open: (node) => fontMenu(node, w.ids, t) })))),
      line('size', mark('font-weight', Kit.select({ id: 'weight', title: 'Weight', off: off || !f, value: t.variant, shown: t.variant === M || !f ? 'Mixed' : at ? weight(at) : String(t.variant ?? ''), options: (f?.variants ?? []).map((v) => ({ value: v.id, label: weight(v) })), onset: (id) => { const v = f.variants.find((x) => x.id === id); put({ variant: v.id, weight: v.weight, style: v.style }); } })),
        edit ? within(n('size', 'font', 'Font size', t.size, (size) => put({ size }), { min: 1, t: 'font-size' }), null, 'Usual sizes', FEW.map((size) => ({ label: String(size), checked: size === t.size, run: () => put({ size }) }))) : n('size', 'font', 'Font size', t.size, () => {}, { t: 'font-size' })),
      line('space', n('line', 'padding-v', 'Line height', t.lineHeight, (lineHeight) => put({ lineHeight }), sized ? { by: t.size, min: 0, t: 'line-height' } : { by: 100, unit: '%', digits: 0, min: 0, t: 'line-height' }), n('letter', 'padding-h', 'Letter spacing', t.letterSpacing, (letterSpacing) => put({ letterSpacing }), { step: 0.1, t: 'letter-spacing' }))],
      line('align', Kit.segments([['left', 'text-left', 'Align left'], ['center', 'text-center', 'Align center'], ['right', 'text-right', 'Align right'], ['justify', 'menu', 'Justify']].map(([value, icon, name]) => ({ value, icon, title: name })), t.align, (align) => put({ align }), { off, title: 'Text align' }), Kit.segments([['top', 'align-top', 'Top'], ['center', 'align-vcenter', 'Middle'], ['bottom', 'align-bottom', 'Bottom']].map(([value, icon, name]) => ({ value, icon, title: name })), t.valign, (valign) => put({ valign }), { off, title: 'Vertical align' }), edit && ib('sliders', 'More text settings', (node) => float(node, 'Text settings', typeMore))));
  }

  // ---- Fill and stroke --------------------------------------------------------------------------------------------------------------
  const PAINTED = ['frame', 'rect', 'circle', 'path', 'text', 'bool', 'svg'], SHAPES = [...PAINTED, 'image'], solid = (color, opacity = 1) => ({ type: 'solid', color, opacity }), MIXTURE = 'Click + to replace mixed content';
  function fill() {
    const w = s.types.length === 1 && s.type === 'image' ? (list(s.fills).length ? s : null) : only('paint', PAINTED); if (!w) return null; const l = w.fills, mixed = l === M, ids = w.ids;
    const add = () => Engine.set(ids, { fills: mixed || !l?.length ? [solid(w.text ? '#000000' : '#d9d9d9')] : [solid('#000000', 0.2), ...l] }); const styles = shelf('fills', 'Fill', ids, solid(w.text ? '#000000' : '#d9d9d9')); if (!mixed && !l?.length) return empty('Fill', 'Add fill', add, styles);
    return part('Fill', edit && [styles, ib('plus', 'Add fill', add, { off: l.length > 7 && !mixed })], mixed ? note(MIXTURE) : l.map((p, i) => paint(p, { id: 'fill' + i, title: 'Fill', styles: true, mark: i ? null : token('fill', w), tokens: i ? null : pick(['fill'], ids, p), layer: ids.length === 1 ? ids[0] : null, read: reader(ids, 'fills', i, l.length), onset: (n) => item(ids, 'fills', i, () => n), remove: () => item(ids, 'fills', i, () => null) })), w.inExports != null && h('div', { class: 'across', key: 'shown' }, Kit.check('Show in exports', w.inExports, (inExports) => Engine.set(ids, { inExports }), { off: !edit })));
  }
  const PLACES = [['inside', 'Inside'], ['center', 'Center'], ['outside', 'Outside']], STYLES = [['solid', 'Solid'], ['dashed', 'Dashed'], ['dotted', 'Dotted'], ['mixed', 'Dash and dot']];
  function strokeMore(i, count) {
    const w = s && only('paint', PAINTED), k = list(w?.strokes)[i]; if (!k || w.strokes.length !== count) return null; const put = (o) => item(w.ids, 'strokes', i, (p) => ({ ...p, ...o })), row = (id, label, field) => h('div', { class: 'named', key: id }, h('span', { class: 'soft' }, label), field), long = (id, name) => row(id, name, Kit.number({ title: name, value: k[id] ?? k.weight + 10, min: 0, ids: key + id, onset: (v) => put({ [id]: v }) }));
    return [row('style', 'Style', Kit.select({ title: 'Stroke style', value: k.style, shown: STYLES.find(([v]) => v === k.style)?.[1] ?? 'Solid', options: STYLES.map(([value, label]) => ({ value, label })), onset: (style) => put({ style }) })), k.style === 'dashed' && [long('dash', 'Dash'), long('gap', 'Gap')]];
  }
  function stroke() {
    const w = only('paint', PAINTED); if (!w) return null; const l = w.strokes, mixed = l === M, ids = w.ids;
    const fresh = { ...solid('#000000'), weight: 1, position: w.type === 'path' ? 'center' : w.type === 'text' ? 'outside' : 'inside', style: 'solid', hidden: false }, styles = shelf('strokes', 'Stroke', ids, fresh);
    const add = () => Engine.set(ids, { strokes: [fresh, ...(mixed ? [] : l ?? [])] }); if (!mixed && !l?.length) return empty('Stroke', 'Add stroke', add, styles);
    return part('Stroke', edit && [styles, ib('plus', 'Add stroke', add)], mixed ? note(MIXTURE) : l.map((k, i) => {
      const put = (o) => item(ids, 'strokes', i, (p) => ({ ...p, ...o })), uneven = list(k.sides).some((n) => n != null && n !== k.weight);
      return [paint(k, { id: 'stroke' + i, title: 'Stroke', styles: true, mark: i ? null : token('stroke-color', w), tokens: i ? null : pick(['stroke-color'], ids, k), layer: ids.length === 1 ? ids[0] : null, read: reader(ids, 'strokes', i, l.length), onset: (n) => item(ids, 'strokes', i, () => n), hide: () => put({ hidden: !k.hidden }), remove: () => item(ids, 'strokes', i, () => null) }),
        line('weight' + i, Kit.number({ id: 'weight', label: 'W', title: 'Stroke weight', value: uneven ? M : k.weight, min: 0, ids: key, off: !edit, token: i ? null : token('stroke-width-top', w), pick: i ? null : pick(['top', 'right', 'bottom', 'left'].map((d) => 'stroke-width-' + d), ids, k.weight), onset: (weight) => put({ weight }) }), Kit.select({ id: 'place', title: 'Stroke position', off: !edit, value: k.position, options: PLACES.map(([value, label]) => ({ value, label })), onset: (position) => put({ position }) }), edit && !w.types.includes('text') && ib('sliders', 'Stroke style', (node) => float(node, 'Stroke style', () => strokeMore(i, l.length)), { on: k.style !== 'solid' || null }))];
    }));
  }

  // ---- Effects ----------------------------------------------------------------------------------------------------------------------
  const EFFECTS = { drop: 'Drop shadow', inner: 'Inner shadow', blur: 'Layer blur', backgroundBlur: 'Background blur' }, SHADOW = { style: 'drop', x: 0, y: 4, blur: 4, spread: 0, color: '#000000', opacity: 0.25, hidden: false };
  /** The value of a blur, or whether it is hidden. With several layers the other of the two may differ: each keeps its own. */
  function soften(ids, e, o) { const b = { value: e.value, hidden: e.hidden, ...o }; if (b.value !== M && b.hidden !== M) return Engine.set(ids, { [e.kind]: b }); Engine.together(() => { for (const id of ids) { const was = Engine.shape(id)?.[e.kind]; if (was) Engine.set(id, { [e.kind]: { ...was, ...o } }); } }); }
  /** Shadows are a list, the two blurs are there once each. Here all of them are one list. */
  const effects = () => [...list(s?.shadows).map((e, i) => ({ ...e, i, kind: e.style })), ...['blur', 'backgroundBlur'].filter((k) => s?.[k]).map((k) => ({ ...s[k], kind: k }))];
  const isShadow = (kind) => kind === 'drop' || kind === 'inner';
  function change(ids, e, kind) { // from one kind of effect to another
    const set = setter(ids); if (kind === e.kind) return; if (isShadow(e.kind) && isShadow(kind)) return item(ids, 'shadows', e.i, (o) => ({ ...o, style: kind }));
    const rest = list(Engine.shape(ids[0])?.shadows), blur = { value: isShadow(e.kind) ? e.blur : e.value, hidden: e.hidden === true }; if (blur.value === M) blur.value = 4;
    if (isShadow(e.kind)) set({ shadows: rest.filter((_, i) => i !== e.i), [kind]: blur }); else if (isShadow(kind)) set({ [e.kind]: null, shadows: [{ ...SHADOW, style: kind, blur: blur.value, hidden: blur.hidden }, ...rest] }); else set({ [e.kind]: null, [kind]: blur });
  }
  function effectMore(node, e0) {
    const count = list(s.shadows).length, find = () => effects().find((e) => (isShadow(e0.kind) ? isShadow(e.kind) && e.i === e0.i && list(s.shadows).length === count : e.kind === e0.kind)), ids = s.ids; if (!find()) return; let picker = null; const again = () => pop?.redraw();
    const put = (o) => item(ids, 'shadows', e0.i, (p) => ({ ...p, ...o })), named = (id, label, ...fields) => h('div', { class: 'named', key: id }, h('span', { class: 'soft' }, label), fields), n = (k, label, title, value, onset, more) => Kit.number({ id: k, label, title, value, ids: key + k, onset, ...more });
    const asPaint = () => { const e = list(Engine.shape(ids[0])?.shadows)[e0.i]; return e ? { type: 'solid', color: e.color, opacity: e.opacity } : null; }, toggle = () => { if (picker) { picker.stop(); picker = null; } else picker = Color.part({ paint: asPaint, kinds: ['solid'], onset: (p) => put({ color: p.color, opacity: p.opacity }), redraw: again }); again(); };
    float(node, isShadow(e0.kind) ? 'Shadow' : 'Blur', () => {
      const e = find(); if (!e) return null; if (!isShadow(e.kind)) return named('value', 'Blur', n('value', '', 'Blur', e.value, (value) => soften(ids, e, { value }), { min: 0 })); picker?.follow();
      return [named('at', 'Position', n('x', 'X', 'X offset', e.x, (x) => put({ x })), n('y', 'Y', 'Y offset', e.y, (y) => put({ y }))), named('blur', 'Blur', n('blur', '', 'Blur', e.blur, (blur) => put({ blur }), { min: 0 })), named('spread', 'Spread', n('spread', '', 'Spread', e.spread, (spread) => put({ spread }))),
        named('color', 'Color', h('div', { class: 'paint' }, h('button', { type: 'button', class: 'swatch', style: 'background:' + Color.css({ type: 'solid', color: e.color, opacity: e.opacity }), 'aria-label': 'Shadow color', 'aria-expanded': String(!!picker), 'data-tip': 'Choose a color', onclick: toggle }), Kit.text({ id: 'hex', title: 'Hex', mono: true, value: e.color.slice(1).toUpperCase(), onset: (t) => { const c = Color.parse(t); if (c) put(c); } }), Kit.number({ id: 'opacity', title: 'Opacity', value: e.opacity, by: 100, unit: '%', min: 0, max: 1, digits: 0, ids: key, onset: (opacity) => put({ opacity }) }))), picker && h('div', { key: 'picker', class: 'under' }, picker.view())];
    }, { width: 256, closed: () => picker?.stop() });
  }
  function effect() {
    const ids = s.ids, set = setter(ids), had = list(s.shadows), mixed = s.shadows === M, all = effects(), add = () => set({ shadows: [{ ...SHADOW }, ...had] }); if (!mixed && !all.length) return empty('Effects', 'Add effect', add);
    return part('Effects', edit && ib('plus', 'Add effect', add), mixed && note(MIXTURE), all.map((e) => {
      const shadow = isShadow(e.kind), hide = () => (shadow ? item(ids, 'shadows', e.i, (o) => ({ ...o, hidden: !o.hidden })) : soften(ids, e, { hidden: e.hidden !== true })), remove = () => (shadow ? item(ids, 'shadows', e.i, () => null) : set({ [e.kind]: null }));
      return h('div', { class: cls('prop', e.hidden === true && 'pale'), key: shadow ? 'shadow' + e.i : e.kind }, Kit.select({ title: shadow && token('shadow') ? `Effect: ${token('shadow')}` : 'Effect', off: !edit, value: e.kind, options: Object.entries(EFFECTS).map(([value, label]) => ({ value, label, off: value !== e.kind && (isShadow(value) ? mixed : !!s[value]) })), onset: (kind) => change(ids, e, kind) }), edit && h('div', { class: 'end' }, ib('sliders', 'Effect settings', (node) => effectMore(node, e)), ib(e.hidden === true ? 'eye-off' : 'eye', e.hidden === true ? 'Show' : 'Hide', hide), ib('minus', 'Remove', remove)));
    }));
  }

  // ---- Export ------------------------------------------------------------------------------------------------------------------------
  // How a layer is saved stands on the layer itself, for everybody. Who may only look gets a list of their own, which nobody else sees.
  const mine = new Map(); let lastExport = { type: 'png', scale: 1, suffix: '' };
  /** Saves layers. wanted: [{type, scale, suffix}]; without it each one as it says itself. */
  async function exportAll(ids, wanted) {
    if (busy) return; const all = ids.map(Engine.forExport).filter(Boolean).flatMap((l) => (wanted ?? l.exports).map((o) => ({ ...o, id: l.id, name: l.name }))); let failed = all; busy = true; panel.now();
    try { failed = await Export.layers(all, { name: Engine.file().name }); } catch (e) { console.warn('[Studio] export', e); }
    busy = false; panel.now(); if (failed.length) Kit.toast(all.length === 1 ? 'The export did not work. Try again.' : `${failed.length} of ${all.length} exports did not work. Try again.`, { bad: true });
  }
  function exports_() {
    const ids = s.ids, k = key, told = edit ? s.exports : mine.get(k) ?? s.exports, mixed = told === M, all = list(told), now = () => (key !== k ? [] : edit ? list(s?.exports) : list(mine.get(k) ?? s?.exports));
    const put = (l) => { const o = l.at(-1); if (o) lastExport = { type: o.type, scale: o.scale, suffix: '' }; if (edit) return Engine.set(ids, { exports: l }); mine.set(k, l); panel.now(); }, edited = (i, o) => put(all.map((x, j) => (j === i ? { ...x, ...o } : x)));
    const add = () => { const { type } = lastExport, free = (n) => !all.some((o) => o.type === type && o.scale === n); put([...all, { ...lastExport, scale: [lastExport.scale, 1, 2, 3, 4].find(free) ?? 1 }]); }; if (!mixed && !all.length) return h('section', { key: 'Export', class: 'part empty', onclick: add }, head('Export', ib('plus', 'Add export', () => {})));
    /** The name of the file: what stands behind that of the layer. */
    const more = (i) => { const o = now()[i]; return o && now().length === all.length ? [h('div', { class: 'named', key: 'suffix' }, h('span', { class: 'soft' }, 'Suffix'), Kit.text({ id: 'suffix', title: 'Suffix', value: o.suffix, placeholder: Export.tail({ ...o, suffix: '' }) || 'None', onset: (t) => put(now().map((x, j) => (j === i ? { ...x, suffix: t.trim().slice(0, 60) } : x))) })), h('p', { class: 'soft filesuffix', key: 'as' }, `${s.count === 1 ? s.name.slice(0, 40) : 'Layer'}${Export.tail(o)}.${o.type === 'jpeg' ? 'jpg' : o.type}`)] : null; };
    return part('Export', ib('plus', mixed ? 'Give all of them the same export' : 'Add export', add), mixed && note('These layers are saved in different ways. Click + to replace that.'), all.map((o, i) => h('div', { class: 'prop', key: 'export' + i }, Export.raster(o.type) && h('div', { class: 'scale' }, Kit.select({ title: 'Scale', value: o.scale, options: Export.scales(o.scale), onset: (scale) => edited(i, { scale }) })), Kit.select({ id: 'type', title: 'File type', value: o.type, options: Export.TYPES, onset: (type) => edited(i, { type }) }), h('div', { class: 'end' }, ib('sliders', 'Name of the file', (n) => float(n, 'Name of the file', () => more(i)), { on: o.suffix ? true : null }), ib('minus', 'Remove', () => put(all.filter((_, j) => j !== i)))))),
      h('div', { class: 'across', key: 'go' }, Kit.button(busy ? 'Exporting…' : s.count === 1 ? `Export ${s.name}` : `Export ${s.count} layers`, () => exportAll(ids, mixed ? null : all), { wide: true, off: busy })));
  }

  // ---- The panel ------------------------------------------------------------------------------------------------------------------------
  const properties = () => (s ? [title(), Component.sections(s, edit), position(), layout(), Grid.cell(s, by()), appearance(), typography(), fill(), stroke(), effect(), Grid.guides(s, by()), exports_()] : page());
  const panel = Kit.panel({ name: 'right', on: 'zoom people rights claude background page pages team library tokens', view: () => { edit = Engine.canEdit(); return [people(), side ? Kit.hold(side) : [tabs(), PARTS[tab] ? Engine.ready() && Kit.hold(PARTS[tab]) : h('div', { class: cls('props scroll grow', !edit && 'reading'), key: tab }, properties())]]; } });
  let cost = 0, last = 0, timer = 0, off = null, stale = false;
  /** Reads the chosen layers and draws. `moved`: they were only dragged, so what their fills and texts are is still right. */
  function read(moved) {
    clearTimeout(timer); timer = 0; const t = performance.now(); s = running() ? null : asOne(Engine.selection()); const was = key; key = s ? s.ids.join() : ''; if (!moved) { parts = new Map(); stale = false; } if (key !== was) { here = {}; pop?.close(); }
    panel.now(); if (pop) pop.redraw(); last = performance.now(); cost = last - t;
  }
  /** After a change. Reading 200 layers takes long: then it is done less often, and not at all while they are dragged. */
  function changed(names) {
    const other = names.has('page') || (names.has('selection') && Engine.selection().join() !== key), moved = names.size === 1 && names.has('live'); if (moved && cost > 25) return; if (!moved) stale = true; if (timer && !other) return;
    const due = last + (cost < 4 ? 0 : cost * (other ? 2 : 5)) - performance.now(), go = () => read(!stale); clearTimeout(timer); timer = 0; due > 1 ? (timer = setTimeout(go, due)) : go(); // others being chosen waits less, but it does wait: a selection rectangle changes with every frame
  }
  function start() { if (off) return; off = Engine.on('selection page shapes live edition cells', changed); Engine.prototype(!side && tab === 'prototype'); running()?.start(); panel.start(); read(); } // the full panels may have left it the other way
  function stop() { if (!off) return; running()?.stop(); off(); off = null; clearTimeout(timer); timer = 0; if (tab === 'prototype') Engine.prototype(false); panel.stop(); }
  return { node: panel.node, now: () => read(), redraw: panel.redraw, start, stop, show, aside, exportAll, get tab() { return side ? '' : tab; } };
})();
