// The parts every panel is made of: a small way to draw, buttons, fields, menus and pop-ups.
// Drawing: `h(tag, props, ...kids)` describes a node, `Kit.draw(place, tree)` makes the page look like the tree and
// touches only what differs, so a field that is being typed in keeps its text and its focus.
const Kit = (() => {
  const h = (tag, props, ...kids) => ({ tag, props: props ?? {}, kids: kids.flat(9).filter((k) => k != null && k !== false && k !== true && k !== '') });
  const say = (e) => console.warn('[Studio]', e);

  // ---- Drawing -----------------------------------------------------------------------------------------------------
  // Props: class, style (text), html, on… (handlers), any attribute; `key` keeps a node with its data when a list
  // changes; `use` is run once for the node and `node.sync(data)` on every drawing, for parts that live on their own.
  const OWN = new Set(['key', 'use', 'data']);
  function put(n, k, v) {
    if (k === 'class') n.className = v ?? ''; else if (k === 'style') n.style.cssText = v ?? ''; else if (k === 'html') n.innerHTML = v ?? '';
    else if (k.startsWith('on')) n[k.toLowerCase()] = v ?? null; else if (v == null || v === false) n.removeAttribute(k); else n.setAttribute(k, v === true ? '' : v);
  }
  function change(n, v) {
    const was = n.nx.props, p = v.props; n.nx = v;
    for (const k in was) if (!(k in p) && !OWN.has(k)) put(n, k, null);
    for (const k in p) if (p[k] !== was[k] && !OWN.has(k)) put(n, k, p[k]);
    if (p.use) { if (!n.used) { n.used = true; p.use(n, p.data); } n.sync?.(p.data); } else if (p.html == null) fill(n, v.kids);
  }
  function make(v) { if (typeof v !== 'object') return document.createTextNode(v); const n = document.createElement(v.tag); n.nx = { tag: v.tag, props: {}, kids: [] }; change(n, v); return n; }
  function fill(n, kids) {
    let at = n.firstChild; const keyed = new Map(); for (const c of n.childNodes) if (c.nx?.props.key != null) keyed.set(c.nx.props.key, c);
    for (const v of kids) {
      const text = typeof v !== 'object', key = text ? null : v.props.key;
      let c = key != null ? keyed.get(key) ?? null : at && at.nx?.props.key == null ? at : null;
      if (c && !(text ? c.nodeType === 3 : c.nx?.tag === v.tag && c.nx.props.use === v.props.use)) { if (c === at) at = at.nextSibling; c.remove(); c = null; }
      if (key != null) keyed.delete(key);
      if (!c) n.insertBefore(make(v), at); else { if (c === at) at = at.nextSibling; else n.insertBefore(c, at); if (text) { if (c.data !== String(v)) c.data = v; } else change(c, v); }
    }
    while (at) { const next = at.nextSibling; at.remove(); at = next; }
  }
  const draw = (place, tree) => fill(place, [tree].flat(9).filter((k) => k != null && k !== false && k !== ''));

  /** A part of the window that draws itself again when one of the slices in `on` changes (see Engine.on). */
  function panel({ name, on, view }) {
    const node = document.createElement('section'); node.className = name; let stop = null, due = 0;
    const now = () => { due = 0; if (stop) try { draw(node, view()); } catch (e) { say(e); } };
    return { node, now, redraw() { if (stop && !due) due = requestAnimationFrame(now); }, start() { if (!stop) { stop = Engine.on(on, now); now(); } }, stop() { stop?.(); stop = null; } };
  }

  // ---- Small things ------------------------------------------------------------------------------------------------
  const drawn = new Map();
  /** An icon of icons.js. */
  function icon(name, size = 16) {
    const id = name + size; if (!drawn.has(id)) { const [d, w] = [].concat(ICONS[name] ?? (say('no icon ' + name), ICONS.rectangle)); drawn.set(id, `<svg viewBox="3 3 18 18" width="${size}" height="${size}" aria-hidden="true"><path d="${d}"${w === 'fill' ? ' class="solid"' : w ? ` stroke-width="${w}"` : ''}/></svg>`); }
    return h('i', { class: 'ic', html: drawn.get(id) });
  }
  const MAC = /Mac/.test(navigator.platform), NAMES = { mod: MAC ? '⌘' : 'Ctrl', shift: MAC ? '⇧' : 'Shift', alt: MAC ? '⌥' : 'Alt', enter: 'Enter', del: 'Del', esc: 'Esc' };
  /** 'mod+shift+e' as people read it. */
  const keyName = (k) => (k ? k.split('+').map((p) => NAMES[p] ?? (p.length > 1 ? p : p.toUpperCase())).join(MAC ? '' : '+').replace(/\+$/, '++') : '');
  const cls = (...a) => a.filter(Boolean).join(' ');
  /** A square button with only an icon. `title` is required: it is the tooltip and the name for screen readers. */
  const iconButton = (name, title, run, { on, key, off, small, tone } = {}) => h('button', { type: 'button', class: cls('ib', on && 'on', small && 'small', tone), 'aria-label': title, 'aria-pressed': on == null ? null : String(!!on), 'data-tip': title, 'data-key': keyName(key) || null, disabled: !!off, onclick: off ? null : (e) => run(e.currentTarget) }, icon(name));
  /** kind: 'primary', 'secondary', 'quiet' or 'danger'. */
  const button = (label, run, { kind = 'secondary', icon: name, off, wide, title } = {}) => h('button', { type: 'button', class: cls('btn', kind, wide && 'wide'), disabled: !!off, 'data-tip': title ?? null, onclick: off ? null : (e) => run(e.currentTarget) }, name && icon(name), h('span', null, label));
  /** Choices next to each other. options: [{value, icon|label, title, key}]; value null means none is chosen. */
  const segments = (options, value, run, { off, title } = {}) => h('div', { class: 'seg', role: 'radiogroup', 'aria-label': title ?? null }, options.map((o) => h('button', { type: 'button', role: 'radio', 'aria-checked': String(o.value === value), class: o.value === value ? 'on' : '', 'aria-label': o.title ?? o.label, 'data-tip': o.title ?? null, 'data-key': keyName(o.key) || null, disabled: !!off, onclick: () => run(o.value) }, o.icon ? icon(o.icon) : o.label)));
  const check = (label, value, run, { off } = {}) => h('button', { type: 'button', role: 'checkbox', class: 'check', 'aria-checked': value === Engine.MIXED ? 'mixed' : String(!!value), disabled: !!off, onclick: () => run(value !== true) }, h('span', { class: 'box' }, value === Engine.MIXED ? icon('minus', 12) : value ? icon('check', 12) : null), label);

  // ---- Fields ------------------------------------------------------------------------------------------------------
  /** Where typing belongs to the node itself: fields, and nodes with `data-keys` that handle keys of their own. */
  const isField = (n) => !!n && (/^(INPUT|TEXTAREA)$/.test(n.tagName) || n.dataset?.keys != null);
  /** Works out '100/2', '12 + 8*2' or '(3+4)*2'. Null when it is not a sum. */
  function sum(text) {
    const t = text.replace(/,/g, '.').replace(/\s+/g, '').replace(/[x×]/gi, '*'); let i = 0;
    const one = () => { if (t[i] === '-') { i++; return -one(); } if (t[i] === '+') { i++; return one(); } if (t[i] === '(') { i++; const v = add(); if (t[i++] !== ')') throw 0; return v; } const m = /^\d*\.?\d+|^\d+\.?/.exec(t.slice(i)); if (!m) throw 0; i += m[0].length; return parseFloat(m[0]); };
    const mul = () => { let v = one(); while (t[i] === '*' || t[i] === '/') { const o = t[i++], b = one(); v = o === '*' ? v * b : v / b; } return v; };
    const add = () => { let v = mul(); while (t[i] === '+' || t[i] === '-') { const o = t[i++], b = mul(); v = o === '+' ? v + b : v - b; } return v; };
    try { const v = add(); return i === t.length && Number.isFinite(v) ? v : null; } catch { return null; }
  }
  /** What typing, Enter, Escape and leaving do. The value goes to the layers that were chosen when typing began. */
  function typing(node, input, { show, commit, nudge }) {
    let held = null, dirty = false;
    node.sync = (d) => { node.data = d; input.disabled = !!d.off; if (d.title) input.setAttribute('aria-label', d.title); if (!held || !dirty) { const t = show(d); if (input.value !== t && !(held && input.value !== '')) input.value = t; else if (held && !dirty && input.value !== t) { input.value = t; input.select(); } } };
    let fresh = false; input.addEventListener('focus', () => { held = node.data; dirty = false; fresh = true; input.select(); node.classList.add('live'); });
    input.addEventListener('mouseup', (e) => { const a = input.selectionStart, b = input.selectionEnd; if (fresh && (a === b || b - a === input.value.length)) { e.preventDefault(); input.select(); } fresh = false; }); // the click that gives the focus would leave a caret, and typing would not replace the value
    input.addEventListener('input', () => { dirty = true; });
    const done = () => { if (held && dirty) { dirty = false; const d = held; held = null; commit(input.value, d); setTimeout(() => { if (root(node).activeElement !== input) input.value = show(node.data); }, 220); } held = null; };
    input.addEventListener('blur', () => { node.classList.remove('live'); done(); });
    input.addEventListener('keydown', (e) => {
      if (e.key === 'Enter' && !e.isComposing) { e.preventDefault(); input.blur(); Engine.typeOn(); } else if (e.key === 'Escape') { e.preventDefault(); dirty = false; input.value = show(node.data); input.blur(); Engine.typeOn(); }
      else if (nudge && (e.key === 'ArrowUp' || e.key === 'ArrowDown')) { e.preventDefault(); const typed = dirty ? input.value : null; dirty = false; nudge((e.key === 'ArrowUp' ? 1 : -1) * (e.shiftKey ? 10 : 1), held ?? node.data, typed); }
    });
  }
  const root = (n) => n.getRootNode();
  const tidy = (n, digits) => String(+n.toFixed(digits));
  /**
   * A number that can be typed (sums too), nudged with the arrow keys (Shift: 10) and dragged at its label.
   * {icon | label, title, value, unit, min, max, step, digits, by (shown = value * by), off, token, pick(node), onset(value)}
   */
  const number = (d) => h('label', { class: cls('num', d.wide && 'wide', d.token && 'token'), 'data-tip': d.token ? `${d.title}: ${d.token}` : d.title, 'data-key': keyName(d.key) || null, key: d.id, use: numberUse, data: d });
  function numberUse(node) {
    const lead = document.createElement('span'), input = document.createElement('input'); lead.className = 'lead'; input.spellcheck = false; input.autocomplete = 'off'; node.append(lead, input);
    const by = (d) => d.by ?? 1, inside = (v, d) => Math.min(d.max ?? Infinity, Math.max(d.min ?? -Infinity, v)), known = (d) => typeof d.value === 'number';
    const show = (d) => (d.value === Engine.MIXED ? 'Mixed' : known(d) ? tidy(d.value * by(d), d.digits ?? 2) + (d.unit ?? '') : '');
    const read = (t) => sum(t.replace(/[%°]|px$|ms$/g, ''));
    const give = (shown, d) => { const v = inside(shown / by(d), d); if (Number.isFinite(v) && v !== d.value) d.onset(+v.toFixed(4)); };
    let calm = 0; const later = () => { clearTimeout(calm); calm = setTimeout(() => { calm = 0; Engine.end(); }, 500); };
    typing(node, input, {
      show, commit: (t, d) => { const v = read(t); if (v != null) give(v, d); },
      nudge: (n, d, typed) => { let cur = node.data.ids === d.ids || !d.ids ? node.data : d; const from = typed == null ? null : read(typed); if (from != null) cur = { ...cur, value: from / by(cur) }; if (!known(cur)) return; if (!calm) Engine.begin(); later(); const v = inside(cur.value + (n * (cur.step ?? 1)) / by(cur), cur); cur.onset(+v.toFixed(4)); node.data = { ...cur, value: v }; input.value = show(node.data); input.select(); },
    });
    picks(node); const sync = node.sync; let mark = null; node.sync = (d) => { const m = d.icon ?? d.label ?? ''; if (m !== mark) { mark = m; draw(lead, d.icon ? icon(d.icon) : d.label ?? ''); } sync(d); };
    drag(lead, { start: () => (known(node.data) && !node.data.off ? { d: node.data, from: node.data.value } : null), move: (s, dx, dy, e) => { const v = inside(s.from + (Math.round(dx) * (s.d.step ?? 1) * (e.shiftKey ? 10 : 1)) / by(s.d), s.d); if (s.d.late) s.v = v; else s.d.onset(+v.toFixed(4)); if (root(node).activeElement !== input) input.value = show({ ...s.d, value: v }); }, end: (s) => s.v != null && s.d.onset(+s.v.toFixed(4)), click: () => input.focus() });
  }
  /** A field that can take a token: a right click on it, or a click with Alt, runs `data.pick(node)` and nothing else. Without `pick` it is a field like any other. */
  function picks(node) {
    node.sync ??= (d) => { node.data = d; }; const ours = (e) => node.data?.pick && !node.data.off && (e.type === 'contextmenu' || (e.altKey && !e.button));
    for (const t of ['pointerdown', 'mousedown', 'click', 'contextmenu']) node.addEventListener(t, (e) => { if (!ours(e)) return; e.preventDefault(); e.stopImmediatePropagation(); if (t === 'click' || t === 'contextmenu') node.data.pick(node); }, true);
  }
  /** A line of text. {value, title, placeholder, off, mono, lead (tree), onset(text)}; commits when it is left. `ontype` runs with every letter. */
  const text = (d) => h('label', { class: cls('txt', d.mono && 'mono', d.bare && 'bare', d.class), 'data-tip': d.tip ?? null, key: d.id, use: textUse, data: d });
  function textUse(node) {
    const lead = document.createElement('span'), input = document.createElement('input'); lead.className = 'lead'; input.spellcheck = false; input.autocomplete = 'off'; node.append(lead, input);
    typing(node, input, { show: (d) => (d.value === Engine.MIXED ? 'Mixed' : d.value ?? ''), commit: (t, d) => { if (t !== d.value) d.onset?.(t); } });
    const sync = node.sync; node.sync = (d) => { draw(lead, d.lead ?? null); lead.hidden = !d.lead; input.placeholder = d.placeholder ?? ''; sync(d); if (d.focus && !node.focused) { node.focused = true; setTimeout(() => input.focus()); } };
    input.addEventListener('input', () => node.data.ontype?.(input.value)); input.addEventListener('blur', () => node.data.onleave?.()); input.addEventListener('keydown', (e) => node.data.onkey?.(e, input));
  }
  /** Several lines of text, as high as what is in it. {value, title, placeholder, focus, onset, ontype, onkey, onleave}; what is typed is given with every letter to `ontype` and when it is left to `onset`. */
  const area = (d) => h('label', { class: cls('txt area', d.class), key: d.id, use: areaUse, data: d });
  function areaUse(node) {
    const input = document.createElement('textarea'), fit = () => { input.style.height = 'auto'; input.style.height = input.scrollHeight + 'px'; }; let live = false; input.rows = 1; input.spellcheck = false; node.append(input);
    node.sync = (d) => { node.data = d; input.placeholder = d.placeholder ?? ''; input.disabled = !!d.off; input.setAttribute('aria-label', d.title ?? d.placeholder ?? ''); if (!live && input.value !== (d.value ?? '')) input.value = d.value ?? ''; queueMicrotask(fit); if (d.focus && !node.focused) { node.focused = true; setTimeout(() => { input.focus(); input.setSelectionRange(input.value.length, input.value.length); }); } };
    input.addEventListener('focus', () => { live = true; node.classList.add('live'); }); input.addEventListener('input', () => { fit(); node.data.ontype?.(input.value); });
    input.addEventListener('blur', () => { live = false; node.classList.remove('live'); if (input.value !== (node.data.value ?? '')) node.data.onset?.(input.value); node.data.onleave?.(); }); input.addEventListener('keydown', (e) => node.data.onkey?.(e, input));
    node.clear = () => { input.value = ''; fit(); };
  }
  /** A field that opens a menu. {value, title, options: [{value, label, icon} | '-'], shown, off, onset(value), open(node)} */
  const select = (d) => { const o = (d.options ?? []).find((x) => x.value === d.value); return h('button', { type: 'button', class: cls('sel', d.wide && 'wide'), key: d.id, 'aria-label': d.title, 'aria-haspopup': 'menu', 'data-tip': d.title, disabled: !!d.off, onclick: (e) => (d.open ? d.open(e.currentTarget) : menu(e.currentTarget, d.options.map((x) => (x === '-' ? x : { ...x, checked: x.value === d.value, run: () => d.onset(x.value) })))) }, o?.icon && icon(o.icon), h('span', null, d.shown ?? (d.value === Engine.MIXED ? 'Mixed' : o?.label ?? '')), icon('chevron-down', 12)); };

  /**
   * Dragging. start(event) returns what to remember, or null for no drag; move(memory, dx, dy, event) runs at most
   * every 50 ms; the whole drag is one step of undo unless `free`. click() runs when it was no drag.
   */
  const swallow = (e) => { e.preventDefault(); e.stopPropagation(); }; // the click that follows a drag is no click: on a label it would put the keyboard into the field
  function drag(node, { start, move, end, click, free }) {
    node.addEventListener('pointerdown', (e) => {
      if (e.button) return; const s = start(e); if (!s) return click?.(e);
      let on = false, last = 0, timer = 0, ev = e; const go = () => { timer = 0; last = performance.now(); move(s, ev.clientX - e.clientX, ev.clientY - e.clientY, ev); };
      try { node.setPointerCapture(e.pointerId); } catch { /* the pointer is gone already */ }
      const moved = (m) => { ev = m; if (!on) { if (Math.hypot(m.clientX - e.clientX, m.clientY - e.clientY) < 3) return; on = true; if (!free) Engine.begin(); } if (!timer) timer = setTimeout(go, Math.max(0, 50 - (performance.now() - last))); };
      const over = (u) => { node.removeEventListener('pointermove', moved); node.removeEventListener('pointerup', over); node.removeEventListener('pointercancel', over); if (!on) return click?.(u); addEventListener('click', swallow, true); setTimeout(() => removeEventListener('click', swallow, true)); if (timer) { clearTimeout(timer); go(); } end?.(s, u); if (!free) Engine.end(); };
      node.addEventListener('pointermove', moved); node.addEventListener('pointerup', over); node.addEventListener('pointercancel', over);
    });
  }

  // ---- Above everything: menus, pop-ups, questions, messages and tooltips --------------------------------------------
  const layer = document.createElement('div'); layer.className = 'above'; const open = []; // what is open, the newest last
  /** True while a menu or a question is open: the keyboard belongs to it and not to the canvas. */
  const busy = () => open.some((o) => o.keys);
  const close = (from = 0) => { while (open.length > from) { const o = open.pop(); o.node.remove(); o.closed?.(); if (!open.length) giveBack(); } };
  /** While a text on the canvas is being edited the keyboard goes back to it, as soon as nothing of ours needs it. */
  const giveBack = () => setTimeout(() => { if (!open.length && !float && !isField(layer.getRootNode().activeElement)) Engine.typeOn(); });
  const inWindow = (n, x, y) => { const b = n.getBoundingClientRect(); n.style.left = Math.max(8, Math.min(x, innerWidth - b.width - 8)) + 'px'; n.style.top = Math.max(8, Math.min(y, innerHeight - b.height - 8)) + 'px'; };
  /**
   * items: '-' or {label, key, icon (a name, or a tree), checked, off, danger, note, run, over, items: [...], closed}; falsy ones are left out. `over` runs when the pointer comes to it, `closed` when its own `items` are gone.
   * at: a node (the menu opens below it) or {x, y}. options: {width, right, gap, search: 'Find a font', top: () => tree (above the entries), closed}. Without room below, it opens above the node.
   */
  function menu(at, items, options = {}) {
    const from = at.nodeType ? open.findLastIndex((o) => o.node.className === 'veil' && o.node.contains(at)) + 1 : 0, again = open[from]?.at === at && at.nodeType; close(from); // the window that `at` is in stays open below it
    if (!again) show(at, items, from ? { ...options, from, closed: () => { options.closed?.(); setTimeout(() => { if (at.isConnected && open.length === from && !isField(layer.getRootNode().activeElement)) at.focus({ preventScroll: true }); }); } } : options, from);
  }
  function show(at, items, options, depth) {
    items = items.filter(Boolean).filter((m, i, a) => m !== '-' || (a[i + 1] && a[i + 1] !== '-' && a.slice(0, i).some((x) => x !== '-')));
    if (!options.search && items.length > 200) options = { ...options, search: 'Find' }; // no more than that are drawn
    const node = document.createElement('div'), me = { node, at, keys: true, closed: options.closed }; node.className = 'menu'; node.tabIndex = -1; node.setAttribute('role', 'menu'); if (options.width) node.style.width = options.width + 'px'; if (options.search && items.length > 14) node.style.maxHeight = 'min(400px, calc(100vh - 16px))'; // it stays below its field while the list gets shorter
    let on = -1, find = '', timer = 0; const LIMIT = 200, seen = () => (find ? items.filter((m) => m !== '-' && m.label.toLowerCase().includes(find.toLowerCase())) : items);
    const enter = (m, i, row, keyed) => { clearTimeout(timer); if (on !== i) { on = i; paint(); m.over?.(); } timer = setTimeout(() => { if (open[depth] !== me) return; const had = open[depth + 1]; close(depth + 1); if (m.items && !m.off) { const b = row.getBoundingClientRect(); show({ x: b.right + 4, y: b.top - 8, from: b.left }, m.items, { first: keyed, closed: m.closed, from: options.from }, depth + 1); if (!keyed) node.focus(); } else if (had) node.focus(); }, keyed ? 0 : 120); };
    const run = (m) => { if (m.off || m.items) return; close(options.from); try { m.run?.(); } catch (e) { say(e); } };
    const paint = () => { const rows = seen(); draw(node, [options.top?.(), options.search && text({ id: 'find', title: options.search, placeholder: options.search, focus: true, value: '', lead: icon('search'), ontype: (t) => { find = t; on = t ? 0 : -1; paint(); }, class: 'find' }),
      h('div', { class: 'rows' }, rows.slice(0, LIMIT).map((m, i) => (m === '-' ? h('hr') : h('div', { role: m.checked == null ? 'menuitem' : 'menuitemcheckbox', 'aria-checked': m.checked == null ? null : String(!!m.checked), 'aria-disabled': m.off ? 'true' : null, class: cls('mi', i === on && 'on', m.off && 'off', m.danger && 'danger'), onpointerenter: (e) => enter(m, i, e.currentTarget), onclick: () => run(m) }, h('span', { class: 'tick' }, m.checked ? icon('check', 12) : m.icon ? (m.icon.tag ? m.icon : icon(m.icon, 14)) : null), h('span', { class: 'what' }, m.label), m.key && h('kbd', null, keyName(m.key)), m.note && h('kbd', null, m.note), m.items && icon('chevron-right', 12)))), rows.length > LIMIT && h('div', { class: 'more' }, `${rows.length - LIMIT} more. Type to find them.`), !rows.length && h('div', { class: 'more' }, 'Nothing found'))]); };
    function keys(e) {
      if (open[depth] !== me) return; // the field above the entries has closed the menu
      if (options.search && e.key === 'Enter') node.querySelector('input').focus(); // the field has let go of the keyboard
      const into = () => enter(rows[on], on, node.querySelectorAll('.mi')[rows.slice(0, on).filter((m) => m !== '-').length], true), back = () => { close(depth); open[depth - 1]?.node.focus({ preventScroll: true }); };
      const rows = seen().slice(0, LIMIT), step = (d) => { if (!rows.some((m) => m !== '-' && !m.off)) return; const set = rows.flatMap((m, i) => (m.checked ? [i] : [])); let i = on >= 0 ? on : set.length === 1 ? set[0] : d < 0 ? 0 : -1; do i = (i + d + rows.length) % rows.length; while (rows[i] === '-' || rows[i]?.off); on = i; paint(); node.querySelector('.mi.on')?.scrollIntoView({ block: 'nearest' }); };
      if (!rows.length && e.key !== 'Escape') return; if (e.key === 'ArrowDown') step(1); else if (e.key === 'ArrowUp') step(-1); else if (e.key === 'Enter') { if (rows[on]?.items) into(); else if (rows[on]) run(rows[on]); } else if (e.key === 'Escape') back(); else if (e.key === 'ArrowLeft' && depth && !find) back(); else if (e.key === 'ArrowRight' && rows[on]?.items) into(); else return;
      e.preventDefault(); e.stopPropagation();
    }
    node.addEventListener('keydown', keys); if (options.first) on = items.findIndex((m) => m !== '-' && !m.off); paint(); layer.append(node); open.push(me);
    const b = at.nodeType ? at.getBoundingClientRect() : null, w = node.offsetWidth, gap = options.gap ?? 4; if (b) inWindow(node, options.right ? b.right - w : b.left, b.bottom + gap + node.offsetHeight > innerHeight - 8 && b.top > innerHeight / 2 ? b.top - gap - node.offsetHeight : b.bottom + gap); else inWindow(node, at.from != null && at.x + w > innerWidth - 8 ? at.from - w - 4 : at.x, at.y);
    if (!options.search) node.focus({ preventScroll: true }); if (items.every((m) => m === '-' || m.checked != null)) node.querySelector('[aria-checked="true"]')?.scrollIntoView({ block: 'center' }); // a list to choose from
  }
  /** Puts a part (something with `node`, `start` and `stop`) into the tree of another. Whoever shows it starts and stops it. */
  const hold = (part) => h('div', { key: 'part ' + (part.name ??= part.node.className), class: 'hold', use: (part.hold ??= (n) => n.append(part.node)) });
  let float = null;
  /** A small window next to the panel `at` is in. {at, title, width, view, closed, head: () => tree (stands in the place of the title, for tabs)}: returns {redraw, close}. Only one at a time. */
  function popover({ at, title, width = 240, view, closed, head }) {
    float?.close(); const node = document.createElement('div'), body = document.createElement('div'); node.className = 'pop'; node.style.width = width + 'px'; node.setAttribute('role', 'dialog'); node.setAttribute('aria-label', title);
    const me = { node, at, redraw: () => { try { draw(top, [head?.() ?? h('b', null, title), iconButton('close', 'Close', () => me.close())]); draw(body, view()); } catch (e) { say(e); } const b = node.getBoundingClientRect(); if (node.isConnected && b.bottom > innerHeight - 8) inWindow(node, b.left, b.top); }, close: () => { if (float !== me) return; float = null; node.remove(); closed?.(); giveBack(); } };
    const top = document.createElement('header'); body.className = 'body'; node.append(top, body); node.addEventListener('keydown', (e) => { if (e.target.tagName === 'BUTTON' && ['Enter', ' ', 'Tab'].includes(e.key)) e.stopPropagation(); }); // a button that was reached with the Tab key; the canvas has a use of its own for these
    drag(top, { free: true, start: (e) => (e.target.closest('button') ? null : node.getBoundingClientRect()), move: (b, dx, dy) => inWindow(node, b.left + dx, b.top + dy) });
    float = me; me.redraw(); layer.append(node); const b = at.getBoundingClientRect(), panelEdge = at.closest('.right')?.getBoundingClientRect().left, start = at.closest('.left')?.getBoundingClientRect().right, beside = panelEdge ?? start; inWindow(node, panelEdge != null ? panelEdge - width - 8 : start != null ? start + 8 : b.left, beside != null ? b.top - 40 : b.bottom + 4); return me;
  }
  /** Asks before something that cannot be taken back. Resolves true or false. */
  const ask = ({ title, body, yes, danger }) => new Promise((answer) => {
    close(); const node = document.createElement('div'); node.className = 'veil'; let said = false; const me = { node, keys: true, closed: () => answer(said) }, go = (v) => { said = v; close(); };
    draw(node, h('div', { class: 'ask', role: 'alertdialog', 'aria-label': title }, h('h2', null, title), h('p', null, body), h('footer', null, button('Cancel', () => go(false)), button(yes, () => go(true), { kind: danger ? 'danger' : 'primary' }))));
    node.tabIndex = -1; node.addEventListener('keydown', (e) => { if (e.key === 'Escape') go(false); else if (e.key === 'Enter') { if (!e.repeat) { if (e.target.closest?.('button')) return; go(true); } } else return; e.preventDefault(); e.stopPropagation(); }); node.addEventListener('pointerdown', (e) => { if (e.target === node) go(false); }); layer.append(node); open.push(me); node.focus();
  });
  /**
   * A window in the middle for work that takes more than one answer. view() draws its inside, foot() its buttons. {title, width, view, foot, closed, stay}:
   * returns {redraw, close}. With `stay` a click beside it does not close it.
   */
  function dialog({ title, width = 480, view, foot, closed, stay }) {
    close(); const node = document.createElement('div'); node.className = 'veil'; node.tabIndex = -1;
    const me = { node, keys: true, closed }, box = { node, close: () => { if (open.includes(me)) close(open.indexOf(me)); }, redraw: () => { try { draw(node, h('div', { class: 'ask dialog', role: 'dialog', 'aria-label': title, style: `width:${width}px` }, h('header', null, h('h2', null, title), iconButton('close', 'Close', () => box.close())), h('div', { class: 'body scroll' }, view()), foot && h('footer', null, foot()))); } catch (e) { say(e); } } };
    node.addEventListener('keydown', (e) => { e.stopPropagation(); if (e.key === 'Escape' && !e.defaultPrevented) { e.preventDefault(); box.close(); } }); node.addEventListener('pointerdown', (e) => { if (e.target === node && !stay) box.close(); });
    box.redraw(); layer.append(node); open.push(me); node.focus(); return box;
  }
  /** On or off, for settings that count at once. {title, value, off, run(now)} */
  const toggle = ({ title, value, off, run }) => h('button', { type: 'button', class: 'switch', role: 'switch', 'aria-checked': String(!!value), 'aria-label': title, disabled: !!off, onclick: () => run(!value) }, h('i'));
  /** A large field with its name above it, for forms. `props` are those of the input; {beside: at the right of the name, inside: at the end of the field, note: a line below it}. */
  const entry = (label, props, { beside, inside, note } = {}) => h('label', { class: 'field', key: props.name }, h('span', { class: 'pair' }, h('b', { class: 'grow' }, label), beside), h('span', { class: 'well' }, h('input', { spellcheck: 'false', autocapitalize: 'off', ...props }), inside), note && h('small', { class: 'soft' }, note));
  /**
   * A window with fields. view(redraw) draws them, mostly `entry`s; what is in them stays in the fields, so a password is kept nowhere else. send(values) gets {name: text} and
   * answers with a sentence when something is wrong, with nothing when it is done: then the window closes. Resolves true when it was sent.
   */
  const form = ({ title, width = 400, yes, danger, view, send, extra }) => new Promise((answer) => {
    const id = 'f' + Math.random().toString(36).slice(2); let busyNow = false, wrong = null, done = false, gone = false; // gone: closed while it was on its way, which does not call it back
    const box = dialog({ title, width, stay: true, closed: () => { gone = true; if (!busyNow) answer(done); }, view: () => h('form', { id, novalidate: true, onsubmit: async (e) => {
      e.preventDefault(); if (busyNow) return; const f = e.currentTarget, values = Object.fromEntries([...new FormData(f)].map(([k, v]) => [k, String(v)])); busyNow = true; wrong = null; box.redraw();
      try { wrong = (await send(values)) || null; } catch (x) { say(x); wrong = 'That did not work. Try again in a moment.'; } busyNow = false; if (!wrong) { done = true; f.reset(); } if (gone) return answer(done); if (done) box.close(); else { box.redraw(); f.querySelector('input')?.focus(); }
    } }, view(() => box.redraw()), wrong && h('p', { class: 'wrong', role: 'alert', key: 'wrong' }, icon('warning'), h('span', null, wrong))),
    foot: () => [extra?.(), h('span', { class: 'grow' }), button('Cancel', () => box.close()), h('button', { type: 'submit', form: id, class: cls('btn', danger ? 'danger' : 'primary'), disabled: busyNow, key: 'yes' }, busyNow ? h('i', { class: 'turn' }) : null, h('span', null, yes))] });
    setTimeout(() => box.node.querySelector('form input:not([type=hidden])')?.focus(), 30);
  });
  /** Lets the person pick files of this computer. accept: '.ttf,.otf' or 'image/png,…'. Resolves with a list, empty when nothing was picked. */
  const files = ({ accept = '', multiple } = {}) => new Promise((answer) => { const input = Object.assign(document.createElement('input'), { type: 'file', accept, multiple: !!multiple }); input.addEventListener('cancel', () => answer([])); input.addEventListener('change', () => answer([...input.files])); input.click(); });
  /** Asks for one line of text, for example a name. Resolves with it, or with null. */
  const line = ({ title, label, value = '', yes }) => new Promise((answer) => {
    let now = value, said = null; const go = () => { if (!now.trim()) return; said = now.trim(); box.close(); };
    const box = dialog({ title, width: 360, closed: () => answer(said), view: () => text({ id: 'line', class: 'big', title: label, placeholder: label, value, focus: true, ontype: (t) => { now = t; box.redraw(); }, onkey: (e) => { if (e.key === 'Enter' && !e.isComposing) go(); else if (e.key === 'Escape') box.close(); } }), foot: () => [button('Cancel', () => box.close()), button(yes, go, { kind: 'primary', off: !now.trim() })] });
  });
  let note = null, noteEnds = 0;
  /** A short message above the toolbar. action: {label, run}. */
  function toast(message, { action, bad, stay } = {}) { clearTimeout(noteEnds); note?.remove(); note = make(h('div', { class: cls('toast', bad && 'bad'), role: 'status' }, bad && icon('warning'), h('span', null, message), action && h('button', { type: 'button', onclick: () => { note.remove(); action.run(); } }, action.label))); layer.append(note); if (!stay) noteEnds = setTimeout(() => note.remove(), bad ? 8000 : 4000); }
  let tip = null, tipDue = 0, tipFrom = null;
  function tips(e) {
    const from = e.type === 'pointerover' ? e.composedPath().find((n) => n.dataset?.tip) : null; if (from === tipFrom && from) return; tipFrom = from ?? null; clearTimeout(tipDue); const warm = !!tip; tip?.remove(); tip = null; if (!from || e.buttons) return;
    tipDue = setTimeout(() => { if (!from.isConnected || open.length) return; const key = from.dataset.key; tip = make(h('div', { class: 'tip' }, from.dataset.tip, key && h('kbd', null, key))); layer.append(tip); const b = from.getBoundingClientRect(), t = tip.getBoundingClientRect(), up = b.bottom + t.height + 14 > innerHeight; inWindow(tip, b.left + b.width / 2 - t.width / 2, up ? b.top - t.height - 6 : b.bottom + 6); }, warm ? 60 : 550);
  }
  /** Called once by the shell with the place all of this is shown in. */
  function attach(place) {
    place.append(layer); for (const t of ['pointerover', 'pointerdown', 'pointerleave']) place.addEventListener(t, tips); place.addEventListener('click', giveBack);
    // A window keeps the keyboard: a press beside a field, or a field that goes away, must not hand the keys to the canvas.
    layer.addEventListener('focusout', () => setTimeout(() => { const o = open.at(-1); if (o && !layer.contains(place.getRootNode().activeElement)) o.node.focus({ preventScroll: true }); }));
    document.addEventListener('pointerdown', (e) => {
      const path = e.composedPath(), active = place.getRootNode().activeElement; if (isField(active) && !path.includes(active) && !path.includes(active.parentNode)) active.blur(); // the value goes to the layers it was typed for
      if (open.length && !open.some((o) => path.includes(o.node)) && !path.includes(open[0].at)) close(); const i = open.findLastIndex((o) => path.includes(o.node)); if (open[i]?.node.className === 'veil' && open[i + 1] && !path.includes(open[i + 1].at)) close(i + 1); if (float && !path.includes(layer) && !path.includes(float.at) && path.some((n) => n.id === 'viewport-controls' || n.classList?.contains('left'))) float.close();
    }, true);
  }

  // ---- Dates, numbers, people --------------------------------------------------------------------------------------------
  // The engine switches the toLocale… functions of dates and numbers off (they answer 'Thu Jan 01 2026 09:00:00 GMT+0000'), so everything is written by these.
  const writers = new Map(), TONES = ['#73659E', '#4C7C95', '#A8574A', '#4C7A64', '#9C5668', '#8A6A2F'];
  const written = (Kind, lang, o) => { const key = Kind.name + JSON.stringify(o); if (!writers.has(key)) writers.set(key, new Kind(lang, o)); return writers.get(key); };
  /** 28 December, with the year when it is another one; `o` are the options of Intl.DateTimeFormat. */
  const date = (t, o = { day: 'numeric', month: 'long' }) => written(Intl.DateTimeFormat, 'en-GB', o.month && !o.year && new Date(t).getFullYear() !== new Date().getFullYear() ? { ...o, year: 'numeric' } : o).format(new Date(t));
  const time = (t) => date(t, { hour: '2-digit', minute: '2-digit' }), number3 = (n) => written(Intl.NumberFormat, 'en', {}).format(n);
  /** The colour of a person: always the same calm one. */
  const tone = (id) => TONES[[...(id ?? '')].reduce((n, c) => (n * 31 + c.charCodeAt(0)) >>> 0, 7) % TONES.length];
  /** A person: the picture, or the first letter. `live` is the colour of the cursor on the canvas, drawn as a ring. */
  const face = (p, { live, tip, key = 'face' } = {}) => h('span', { key, class: cls('face', live && 'live'), style: `background:${tone(p?.id)}${live ? `;--live:${live}` : ''}`, 'data-tip': tip }, [...(p?.name?.trim() || '?')][0].toUpperCase(), p?.photo && h('img', { src: p.photo, alt: '', draggable: 'false', onerror: (e) => { e.currentTarget.style.display = 'none'; } }));

  return { h, draw, panel, date, time, count: number3, tone, face, icon, iconButton, button, segments, check, number, text, area, select, sum, drag, hold, menu, popover, ask, dialog, line, form, entry, toggle, files, toast, close, busy, attach, isField, keyName, cls, get float() { return float; } };
})();
const { h } = Kit;
