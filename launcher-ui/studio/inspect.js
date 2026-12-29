// The Inspect tab: the chosen layer as a developer needs it. A click on a value copies it. Nothing here changes the file,
// so it is the same without the right to edit.
const Inspect = (() => {
  const M = Engine.MIXED, cls = Kit.cls, MANY = 50, AUTO = 300, MOST = 2000, SHOWN = 20000; // so many layers are compared; so many are turned into code by themselves, and at most; so many letters of it are shown
  const named = (t) => (t.family === M || t.fontId === M ? M : Engine.font(t.fontId)?.name ?? t.family); // "Source Sans Pro", not the engine's own word for it
  const kept = (() => { try { return JSON.parse(localStorage.getItem('nx-inspect')) ?? {}; } catch { return {}; } })(), one = (v, all) => (all.includes(v) ? v : all[0]);
  let colors = one(kept.colors, ['hex', 'rgb', 'hsl']), kind = one(kept.kind, ['css', 'all', 'html', 'svg']), file = { type: one(kept.type, ['png', 'jpeg', 'svg', 'pdf']), scale: one(kept.scale, [1, 0.5, 1.5, 2, 3, 4]) };
  const keep = () => { try { localStorage.setItem('nx-inspect', JSON.stringify({ colors, kind, ...file })); } catch { /* private window */ } panel.redraw(); }, list = (l) => (Array.isArray(l) ? l : []), n2 = (n) => String(+(+n).toFixed(2)), px = (n) => (+(+n).toFixed(2) ? n2(n) + 'px' : '0');

  // ---- Copying -------------------------------------------------------------------------------------------------------
  let got = null, calm = 0; // the value that was copied a moment ago
  async function take(id, text) {
    try { await navigator.clipboard.writeText(text); } catch (e) { console.warn('[Studio] copy', e); return Kit.toast('It could not be copied. Click it once more.', { bad: true }); }
    got = id; panel.redraw(); clearTimeout(calm); calm = setTimeout(() => { got = null; panel.redraw(); }, 1400);
  }
  /** One value. `copy` is what is copied when that is more than what is shown, `aside` a quiet word behind it. Nothing for a value that is not there. */
  const val = (id, label, value, { copy = value, paint, aside, named, under } = {}) => (value == null || value === '' ? null : h('button', { type: 'button', key: id, class: cls('val', got === id && 'got', named && 'named-so', paint && 'tint', under && 'under'), disabled: value === 'Mixed' || copy == null, 'data-tip': copy == null || value === 'Mixed' ? null : `Copy ${copy.length > 60 ? copy.slice(0, 60) + '…' : copy}`, 'aria-label': `${label || 'Name'}: ${value}`, onclick: () => take(id, copy) },
    h('span', { class: 'soft cut' }, label), paint && h('i', { class: 'swatch', style: 'background:' + Color.css(paint) }), h('span', { class: 'figure grow cut' }, value), got === id ? h('span', { class: 'said', role: 'status' }, 'Copied') : aside && h('span', { class: 'aside soft cut' }, aside), value !== 'Mixed' && copy != null && Kit.icon(got === id ? 'check' : 'copy', 14)));
  const copier = (id, title, text) => Kit.iconButton(got === id ? 'check' : 'copy', got === id ? 'Copied' : title, () => take(id, text()), { tone: got === id ? 'good' : 'quiet' });
  const part = (label, buttons, ...rows) => { const all = rows.flat(9).filter(Boolean); return all.length > 0 && h('section', { key: label, class: 'part' }, h('header', null, h('b', { class: 'cut' }, label), buttons), all); }, note = (text) => h('p', { class: 'soft', key: 'note' }, text);
  /** Text that can be chosen and copied with the keyboard, too. */
  const words = (c, title, text) => h('div', { key: 'words', class: cls(c, 'scroll'), tabindex: 0, 'data-keys': '', role: 'textbox', 'aria-readonly': 'true', 'aria-multiline': 'true', 'aria-label': title, onkeydown: (e) => { if (e.key === 'Escape') e.currentTarget.blur(); else if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'a') { e.preventDefault(); getSelection().selectAllChildren(e.currentTarget); } } }, text);

  // ---- Values as CSS writes them -------------------------------------------------------------------------------------------
  /** A colour the way the switch says. */
  function tone(color, opacity = 1) {
    if (color.length < 7) color = Color.parse(color)?.color ?? '#000000'; const a = opacity ?? 1, c = Color.rgb(color), see = a < 1 ? `, ${n2(a)})` : ')'; if (colors === 'rgb') return (a < 1 ? 'rgba(' : 'rgb(') + c.join(', ') + see;
    if (colors === 'hsl') { const [hue, s, l] = Color.toHsl(c); return `${a < 1 ? 'hsla(' : 'hsl('}${Math.round(hue) % 360}, ${Math.round(s * 100)}%, ${Math.round(l * 100)}%${see}`; }
    return color.toUpperCase() + (a < 1 ? Math.round(a * 255).toString(16).padStart(2, '0').toUpperCase() : '');
  }
  /** The same in the short form for the panel: '29, 122, 95'. How much can be seen through it is said beside it. */
  const bare = (color) => tone(color).replace(/^\w+\((.*)\)$/, '$1');
  /** A paint on a box of `w` by `t`. CSS measures a gradient from corner to corner, the design from point to point. */
  function paintOf(p, w, t) {
    if (p.type === 'solid') return tone(p.color, p.opacity); if (p.type === 'image') return `url("${Engine.imageUrl(p.image).replace(/\/thumbnail$/, '')}") center / cover no-repeat`;
    const [fx, fy] = p.from, [tx, ty] = p.to, stops = (at) => [...p.stops].sort((a, b) => a.at - b.at).map((s) => `${tone(s.color, s.opacity * (p.opacity ?? 1))} ${n2(at(s.at) * 100)}%`).join(', ');
    if (p.type === 'radial') { const long = Math.hypot(tx - fx, ty - fy), wide = long * (p.width ?? 1), lying = Math.abs(tx - fx) > Math.abs(ty - fy); return `radial-gradient(${n2((lying ? long : wide) * 100)}% ${n2((lying ? wide : long) * 100)}% at ${n2(fx * 100)}% ${n2(fy * 100)}%, ${stops((at) => at)})`; }
    const dx = (tx - fx) * w, dy = (ty - fy) * t, long = Math.hypot(dx, dy) || 0.001, full = (Math.abs(w * dx) + Math.abs(t * dy)) / long || 1, start = ((fx - 0.5) * w * dx + (fy - 0.5) * t * dy) / long / full + 0.5;
    return `linear-gradient(${n2((Math.atan2(dx, -dy) * 180 / Math.PI + 360) % 360)}deg, ${stops((at) => start + at * long / full)})`;
  }
  const four = (v) => { const [a, b, c, d] = v.map(px); return b === d ? (a === c ? (a === b ? a : `${a} ${b}`) : `${a} ${b} ${c}`) : `${a} ${b} ${c} ${d}`; }; // top, right, bottom, left as short as it goes
  const corners = ([a, b, c, d]) => (b === d ? (a === c ? (a === b ? px(a) : `${px(a)} ${px(b)}`) : `${px(a)} ${px(b)} ${px(c)}`) : [a, b, c, d].map(px).join(' '));
  const flex = (v) => ({ start: 'flex-start', end: 'flex-end' }[v] ?? v), sidesOf = (s) => (s.sides ?? []).map((w) => w ?? s.weight), uneven = (s) => sidesOf(s).some((w) => w !== sidesOf(s)[0]), width = (s) => (uneven(s) ? four(sidesOf(s)) : px(sidesOf(s)[0] ?? s.weight));
  const shade = (e, spread = true) => `${spread && e.style === 'inner' ? 'inset ' : ''}${px(e.x)} ${px(e.y)} ${px(e.blur)}${spread ? ' ' + px(e.spread) : ''} ${tone(e.color, e.opacity)}`, seen = (l) => list(l).filter((x) => !x.hidden);
  const gapOf = (l) => { const [row, col] = l.gap; return row === col ? px(row) : l.type === 'grid' || l.wrap ? `${px(row)} ${px(col)}` : px(l.dir.startsWith('column') ? row : col); }, VECTOR = ['path', 'bool', 'svg'], SIDES = ['top', 'right', 'bottom', 'left'];

  /** The CSS of one layer alone, made from its values: that costs nothing, however much is in it. */
  function cssOf(id) {
    const s = Engine.shape(id); if (!s) return ''; const more = Engine.code.layout(id), on = Engine.row(id).parent, up = on === Engine.ROOT ? null : Engine.row(on), out = [], put = (k, v) => { if (v != null && v !== '') out.push(`${k}: ${v};`); }, t = s.text, vector = VECTOR.includes(s.type), flows = s.absolute === false, along = up?.dir?.startsWith('column') ? 'v' : 'h', turn = s.rotation * Math.PI / 180;
    // x and y are those of the box around a layer that is turned; CSS turns it around its own middle
    if (up && !flows) { const c = Math.abs(Math.cos(turn)), n = Math.abs(Math.sin(turn)); put('position', 'absolute'); put('left', px(s.x + (s.w * c + s.h * n - s.w) / 2)); put('top', px(s.y + (s.w * n + s.h * c - s.h) / 2)); }
    for (const [way, name] of [['h', 'width'], ['v', 'height']]) {
      const how = s.sizing?.[way] ?? 'fix'; if (flows && how === 'fill') up.layout === 'flex' && way === along ? put('flex', '1 0 0') : put(way === 'h' && up.layout === 'grid' ? 'justify-self' : 'align-self', 'stretch');
      else if (how === 'auto' && s.layout) { if (way === 'h') put('width', 'fit-content'); } else if (!t || t.grow === 'fixed' || (way === 'h' && t.grow === 'auto-height')) put(name, px(way === 'h' ? s.w : s.h));
    }
    for (const [k, v] of Object.entries(more.limits)) put(k, px(v)); if (more.margin) put('margin', four(more.margin));
    if (s.layout) {
      const l = s.layout, grid = l.type === 'grid'; put('display', grid ? 'grid' : 'flex'); if (grid) { put('grid-template-columns', more.columns.join(' ')); put('grid-template-rows', more.rows.join(' ')); if (l.dir.startsWith('column')) put('grid-auto-flow', 'column'); } else { if (l.dir !== 'row') put('flex-direction', l.dir); if (l.wrap) put('flex-wrap', 'wrap'); put('justify-content', flex(l.justify)); put('align-items', flex(l.align)); }
      if (l.gap.some((n) => n)) put('gap', gapOf(l)); if (l.padding.some((n) => n)) put('padding', four(l.padding));
    }
    if (s.clip) put('overflow', 'hidden'); if (s.hidden) put('visibility', 'hidden');
    if (t) {
      const mixed = (v) => (v === M ? null : v); if (mixed(t.family)) put('font-family', `"${named(t)}", sans-serif`); if (mixed(t.size)) put('font-size', px(t.size)); put('font-weight', mixed(t.weight)); if (t.style === 'italic') put('font-style', 'italic'); if (mixed(t.lineHeight)) put('line-height', n2(t.lineHeight)); if (mixed(t.letterSpacing)) put('letter-spacing', px(t.letterSpacing));
      if (mixed(t.transform) && t.transform !== 'none') put('text-transform', t.transform); if (mixed(t.decoration) && t.decoration !== 'none') put('text-decoration', t.decoration); if (mixed(t.align) && t.align !== 'left') put('text-align', t.align); if (t.grow === 'auto-width') put('white-space', 'pre');
    }
    const fills = list(s.fills), paints = fills.map((p, i) => (p.type === 'solid' && i < fills.length - 1 ? `linear-gradient(${tone(p.color, p.opacity)}, ${tone(p.color, p.opacity)})` : paintOf(p, s.w, s.h)));
    if (paints.length) { if (vector) put('fill', fills[0].type === 'solid' ? paints[0] : null); else if (t && fills.length === 1 && fills[0].type === 'solid') put('color', paints[0]); else { put('background', paints.join(', ')); if (t) { put('background-clip', 'text'); put('color', 'transparent'); } } } else if (vector) put('fill', 'none');
    const edge = seen(s.strokes).find((e) => e.weight > 0 || sidesOf(e).some((w) => w > 0));
    if (edge) {
      const color = edge.type === 'solid' ? tone(edge.color, edge.opacity) : 'transparent', style = edge.style === 'mixed' ? 'dashed' : edge.style;
      if (vector) { put('stroke', edge.type === 'solid' ? color : null); put('stroke-width', px(edge.weight)); } else if (t) put('-webkit-text-stroke', `${px(edge.weight)} ${color}`);
      else if (edge.position !== 'inside') { put('outline', `${px(edge.weight)} ${style} ${color}`); if (edge.position === 'center') put('outline-offset', px(-edge.weight / 2)); } else if (uneven(edge)) sidesOf(edge).forEach((w, i) => { if (w > 0) put('border-' + SIDES[i], `${px(w)} ${style} ${color}`); }); else put('border', `${width(edge)} ${style} ${color}`);
      if (!vector && !t && edge.position === 'inside' && !uneven(edge) && edge.type !== 'solid' && edge.type !== 'image') put('border-image', paintOf(edge, s.w, s.h) + ' 1');
    }
    if (s.type === 'circle') put('border-radius', '50%'); else if (s.corners?.some((r) => r)) put('border-radius', corners(s.corners)); const shadows = seen(s.shadows), drops = shadows.filter((e) => e.style !== 'inner'), soft = [];
    if (t && drops.length) put('text-shadow', drops.map((e) => shade(e, false)).join(', ')); else if (vector) soft.push(...drops.map((e) => `drop-shadow(${shade(e, false)})`)); else if (shadows.length) put('box-shadow', shadows.map((e) => shade(e)).join(', '));
    if (s.blur && !s.blur.hidden && s.blur.value) soft.push(`blur(${px(s.blur.value)})`); put('filter', soft.join(' ')); if (s.backgroundBlur && !s.backgroundBlur.hidden && s.backgroundBlur.value) put('backdrop-filter', `blur(${px(s.backgroundBlur.value)})`);
    if (s.opacity < 1) put('opacity', n2(s.opacity)); if (s.blend !== 'normal') put('mix-blend-mode', s.blend); put('transform', [s.rotation && `rotate(${n2(s.rotation)}deg)`, (s.flipX || s.flipY) && !t && `scale(${s.flipX ? -1 : 1}, ${s.flipY ? -1 : 1})`].filter(Boolean).join(' '));
    if (t && (s.fills === M || Object.values(t).includes(M))) out.push('/* Parts of this text look different. */'); return out.join('\n');
  }
  const slug = (name) => name.toLowerCase().normalize('NFD').replace(/[^a-z0-9]+/g, '-').replace(/^-+|-+$/g, '').replace(/^(?=\d)/, 'n') || 'layer';
  function cssFor(ids) { if (ids.length === 1) return cssOf(ids[0]); const used = new Map(); return ids.map((id) => { const name = slug(Engine.row(id)?.name ?? ''), n = (used.get(name) ?? 0) + 1; used.set(name, n); return `.${name}${n > 1 ? '-' + n : ''} {\n  ${cssOf(id).replace(/\n/g, '\n  ')}\n}`; }).join('\n\n'); }

  // ---- The sections ------------------------------------------------------------------------------------------------------------
  const said = (v, fn) => (v == null ? null : v === M ? 'Mixed' : fn ? fn(v) : String(v)), HOW = { fill: 'Fill', auto: 'Hug' };
  const KINDS = { frame: 'Frame', group: 'Group', rect: 'Rectangle', circle: 'Ellipse', path: 'Path', text: 'Text', bool: 'Boolean', image: 'Image', svg: 'SVG' };
  function title(s) {
    const row = s.count === 1 ? Engine.row(s.ids[0]) : null, what = !row ? '' : row.mask ? 'Mask group' : row.componentRoot && row.component ? (row.component === 'main' ? 'Component' : 'Instance') : KINDS[row.type] ?? 'Layer';
    return h('div', { class: 'title', key: 'title' }, h('span', { class: 'soft lead' }, Kit.icon(row ? Left.kind(row) : 'layers')), h('b', { class: 'cut grow' }, row ? row.name : `${s.count} selected`), h('span', { class: 'soft' }, what));
  }
  const size = (s, more) => part('Size and position', null, val('w', 'Width', said(s.w, px), { aside: HOW[s.sizing?.h] }), val('h', 'Height', said(s.h, px), { aside: HOW[s.sizing?.v] }), Object.entries(more.limits).map(([k, v]) => val(k, k.replace('-', ' ').replace(/^m/, 'M'), px(v))), val('x', 'Left', said(s.x, px)), val('y', 'Top', said(s.y, px)), s.rotation !== 0 && val('turn', 'Rotation', said(s.rotation, (v) => n2(v) + 'deg')));
  function arrangement(s, more) {
    const l = s.layout, is = (v, fn) => said(v, fn); if (!l) return more.margin && part('Spacing', null, val('margin', 'Margin', four(more.margin))); const grid = l.type === 'grid', gap = l.gap === M || l.dir === M || l.wrap === M ? 'Mixed' : gapOf(l);
    return [part('Layout', null, val('display', 'Display', is(l.type)), !grid && val('dir', 'Direction', is(l.dir)), !grid && l.wrap === true && val('wrap', 'Wrap', 'wrap'), !grid && val('justify', 'Justify', is(l.justify, flex)), !grid && val('align', 'Align', is(l.align, flex)), val('columns', 'Columns', more.columns.join(' ')), val('rows', 'Rows', more.rows.join(' '))),
      part('Spacing', null, gap !== '0' && val('gap', 'Gap', gap), (l.padding === M || l.padding.some((n) => n)) && val('padding', 'Padding', is(l.padding, four)), more.margin && val('margin', 'Margin', four(more.margin)))];
  }
  function letters(s) {
    const t = s.text; if (!t) return null; const style = s.count === 1 ? Engine.code.textStyle(s.ids[0]) : null;
    return part('Typography', null, style && val('style', 'Style', style, { named: true }), val('family', 'Font', said(named(t))), val('size', 'Size', said(t.size, px)), val('weight', 'Weight', said(t.weight), { aside: t.style === 'italic' ? 'Italic' : null }), val('line', 'Line height', said(t.lineHeight, n2), { aside: typeof t.size === 'number' && typeof t.lineHeight === 'number' ? px(t.size * t.lineHeight) : null }), val('letter', 'Letter spacing', said(t.letterSpacing, px)),
      val('talign', 'Align', said(t.align)), t.transform !== 'none' && val('case', 'Case', said(t.transform)), t.decoration !== 'none' && val('decoration', 'Decoration', said(t.decoration)));
  }
  /** Every colour of these layers once, with the name of its style or token. */
  function palette(s) {
    const found = new Map(), add = (p, label, token, id) => { const text = p.type === 'solid' ? bare(p.color) : { linear: 'Linear gradient', radial: 'Radial gradient' }[p.type] ?? 'Picture', copy = p.type === 'image' ? null : paintOf(p, id.w || 1, id.h || 1), key = label + (copy ?? p.image); if (!found.has(key)) found.set(key, { p, label, text, copy, aside: (p.opacity ?? 1) < 1 ? n2(p.opacity * 100) + '%' : null, name: typeof token === 'string' ? token : p.library ? Engine.code.colorStyle(p) : null }); };
    for (const id of s.ids) { const o = Engine.shape(id); if (!o) continue; for (const p of list(o.fills)) add(p, o.text ? 'Text' : 'Fill', o.tokens.fill, o); for (const p of seen(o.strokes)) add(p, 'Border', o.tokens['stroke-color'], o); for (const e of seen(o.shadows)) add({ type: 'solid', color: e.color, opacity: e.opacity }, 'Shadow', null, o); if (o.fills === M) found.set('mixed', { label: 'Text', text: 'Mixed' }); }
    const all = [...found.values()], shown = all.slice(0, 24);
    return part('Colors', all.length > 0 && h('div', { class: 'kinds' }, Kit.segments([['hex', 'HEX'], ['rgb', 'RGB'], ['hsl', 'HSL']].map(([value, label]) => ({ value, label })), colors, (v) => { colors = v; keep(); }, { title: 'How colors are written' })), shown.map((c, i) => [val('color' + i, c.label, c.text, { copy: c.copy, paint: c.p, aside: c.aside }), c.name && val('named' + i, '', c.name, { named: true, under: true })]), all.length > shown.length && note(`And ${all.length - shown.length} more.`));
  }
  const borders = (s) => part('Border', null, s.strokes === M ? val('border', 'Border', 'Mixed') : seen(s.strokes).map((e, i) => [val('edge' + i, 'Width', width(e)), val('dash' + i, 'Style', e.style === 'mixed' ? 'dashed' : e.style, { aside: { inside: 'Inside', center: 'Center', outside: 'Outside' }[e.position] })]));
  const looks = (s) => part('Appearance', null, s.type === 'circle' ? val('radius', 'Radius', '50%') : s.corners && (s.corners === M || s.corners.some((r) => r)) && val('radius', 'Radius', said(s.corners, corners)), s.opacity !== 1 && val('opacity', 'Opacity', said(s.opacity, n2)), s.blend !== 'normal' && val('blend', 'Blend mode', said(s.blend)), s.shadows === M ? val('shadow', 'Shadow', 'Mixed') : seen(s.shadows).map((e, i) => val('shadow' + i, e.style === 'inner' ? 'Inner shadow' : 'Shadow', shade(e))),
    s.blur && !s.blur.hidden && val('blur', 'Blur', said(s.blur.value, px)), s.backgroundBlur && !s.backgroundBlur.hidden && val('back', 'Blur behind', said(s.backgroundBlur.value, px)));
  function content(s) { if (s.count !== 1 || !s.text) return null; const text = Engine.code.text(s.ids[0]); return text && part('Content', copier('content', 'Copy the text', () => text), words('saying', 'The text', text.slice(0, SHOWN))); }

  // ---- Code ----------------------------------------------------------------------------------------------------------------------
  // CSS of the layer alone is there at once. The rest walks through everything in it, so it is made when the choice has
  // rested for a moment, asked for when it is much, and refused when it would hold up the window.
  let turn = 0, made = null, due = '', timer = 0, allowed = '', counted = null, brief = {}; // turn: counts the changes of the page; made: {who, key, text, cost}; allowed: whose code was asked for; brief: what is shown of a text
  const calmDown = () => { clearTimeout(timer); timer = 0; due = ''; };
  function ask(what, ids, who) {
    const key = `${turn} ${who}`, mine = made?.who === who; if (made?.key === key || due === key) return mine ? made.text : undefined; calmDown(); due = key;
    timer = setTimeout(() => { const t = performance.now(); let text = null; due = ''; try { text = Engine.code.make(what, ids, colors) || null; } catch (e) { console.warn('[Studio] code', e); } made = { who, key, text, cost: performance.now() - t }; panel.redraw(); }, mine ? Math.max(300, made.cost * 8) : 300);
    return mine ? made.text : undefined;
  }
  /** What the box shows: pictures inside an SVG are left out, and so is everything after the first few hundred lines. */
  const short = (text) => (brief.text === text ? brief : (brief = { text, shown: text.replace(/(;base64,)[A-Za-z0-9+/=]{80,}/g, '$1…').slice(0, SHOWN) })).shown;
  function code(s) {
    const deep = s.ids.some((id) => Engine.row(id)?.kids), now = kind === 'all' && !deep ? 'css' : kind, who = `${now} ${colors} ${s.ids.join()}`; let text, more = null;
    if (now === 'css') { calmDown(); text = cssFor(s.ids); } else {
      const id = turn + s.ids.join(); if (counted?.id !== id) counted = { id, n: Engine.code.count(s.ids, MOST) }; const n = counted.n;
      if (n > MOST) { calmDown(); more = note(`There are more than ${Kit.count(MOST)} layers in this. Choose a smaller part of it.`); } else if (n > AUTO && allowed !== who) { calmDown(); more = h('div', { class: 'across', key: 'make' }, Kit.button(`Make the code of ${Kit.count(n)} layers`, () => { allowed = who; panel.redraw(); }, { wide: true, title: 'This can take a few seconds' })); }
      else { text = ask(now === 'all' ? 'css' : now, s.ids, who); if (text === undefined) more = note('Making the code…'); else if (text === null) { more = note('The code of this could not be made. Choose a smaller part of it.'); text = undefined; } else if (now === 'html') more = note('Its class names are those of “CSS with layers inside”.'); }
    }
    const options = [{ value: 'css', label: 'CSS' }, { value: 'all', label: 'CSS with layers inside', off: !deep }, { value: 'html', label: 'HTML' }, { value: 'svg', label: 'SVG' }], shown = short(text ?? '');
    return part('Code', [h('div', { class: 'which' }, Kit.select({ id: 'kind', title: 'Kind of code', value: now, options, onset: (v) => { kind = v; keep(); } })), text && copier('code', 'Copy the code', () => text)], text && words('codebox', 'Code', shown), shown.length >= SHOWN ? note('This is the beginning. Copying takes all of it.') : more);
  }

  // ---- Export: the way of the Design tab -------------------------------------------------------------------------------------------
  let busy = false;
  async function save(ids) { if (busy) return; busy = true; panel.redraw(); try { await Right.exportAll(ids, [{ ...file }]); } finally { busy = false; panel.redraw(); } }
  const saving = (s) => part('Export', null, h('div', { class: 'prop', key: 'file' }, /^(png|jpeg)$/.test(file.type) && h('div', { class: 'scale' }, Kit.select({ id: 'scale', title: 'Scale', value: file.scale, options: [0.5, 1, 1.5, 2, 3, 4].map((value) => ({ value, label: value + 'x' })), onset: (scale) => { file.scale = scale; keep(); } })), Kit.select({ id: 'type', title: 'File type', value: file.type, options: [['png', 'PNG'], ['jpeg', 'JPG'], ['svg', 'SVG'], ['pdf', 'PDF']].map(([value, label]) => ({ value, label })), onset: (type) => { file.type = type; keep(); } })),
    h('div', { class: 'across', key: 'go' }, Kit.button(busy ? 'Exporting…' : s.count === 1 ? 'Export this layer' : `Export ${s.count} layers`, () => save(s.ids), { wide: true, off: busy })));

  function view() {
    if (!Engine.ready()) return null; const ids = Engine.selection(), page = (...all) => h('div', { class: 'props scroll grow' }, all), say = (text) => { calmDown(); return page(h('section', { key: 'none', class: 'part alone' }, note(text))); };
    if (!ids.length) return say('Choose a layer to see its sizes, colors and code. Hold Alt to measure the distance to others.'); if (ids.length > MANY) return say(`${Kit.count(ids.length)} layers are chosen. Choose at most ${MANY} to see their values.`);
    const s = Engine.merged(ids); if (!s) return say('Choose a layer to see its sizes, colors and code.'); const more = s.count === 1 ? Engine.code.layout(ids[0]) : { margin: null, limits: {}, columns: [], rows: [] };
    return page(title(s), size(s, more), arrangement(s, more), letters(s), palette(s), borders(s), looks(s), content(s), code(s), saving(s));
  }
  const panel = Kit.panel({ name: 'inspect', on: 'file page shapes selection edition', view }); let off = null;
  return { ...panel, start() { off ??= Engine.on('page shapes', () => { turn++; }); panel.start(); }, stop() { off?.(); off = null; turn++; calmDown(); panel.stop(); } };
})();
