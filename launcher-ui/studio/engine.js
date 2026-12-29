// The only place that touches Penpot's own code, together with the engine-*.js files, which add `Engine.library`,
// `Engine.flow`, `Engine.talk`, `Engine.tokens` and so on with the helpers in `Engine._`. Everything else talks to `Engine`.
//
// Penpot 2.20.0 is used as an engine: it opens the file, draws the canvas, saves and keeps people in sync. Its module
// `shared.js` hands out `$APP`, the functions and the state its own panels use. The names in there belong to ONE build,
// so `Engine.start()` checks the version and every name first. If anything is missing it says so, and the app keeps
// showing Penpot's own panels instead of ours.
const Engine = (() => {
  const BUILD = '2.20.0', DW = '$app$main$data$workspace$', arity = (n) => `$cljs$core$IFn$_invoke$arity$${n}$`;
  let A, ctx, state; // the module, Penpot's plugin context (used for reading), and the state atom
  const say = (e) => console.warn('[Studio]', e?.message ?? e);

  // ---- Names ------------------------------------------------------------------------------------------------------
  const NEEDS = ['shapes$update_shapes', 'update_shape_flags', 'shapes$relocate_shapes', 'update_dimensions', 'update_positions', 'increase_rotation',
    'align_objects', 'distribute_objects', 'flip_horizontal_selected', 'flip_vertical_selected', 'vertical_order_selected', 'delete_selected',
    'groups$group_selected', 'groups$ungroup_selected', 'mask_group', 'unmask_group', 'variants$duplicate_or_add_variant', 'libraries$add_component',
    'libraries$detach_component', 'clipboard$copy_selected', 'paste_from_clipboard', 'undo$undo', 'undo$redo', 'undo$start_undo_transaction', 'undo$commit_undo_transaction',
    'selection$select_shapes', 'selection$select_all', 'highlight$highlight_shape', 'highlight$dehighlight_shape', 'drawing$select_for_drawing', 'drawing$common$clear_drawing',
    'edition$clear_edition_mode', 'layout$toggle_layout_flag', 'layout$remove_layout_flag', 'layout$set_options_mode', 'zoom$set_zoom', 'zoom$zoom_to_fit_all', 'zoom$zoom_to_selected_shape',
    'pages$create_page', 'pages$delete_page', 'pages$rename_page', 'shape_layout$create_layout', 'shape_layout$remove_layout', 'shape_layout$update_layout',
    'shape_layout$update_layout_child', 'texts$update_attrs', 'texts$current_text_values', 'texts$current_paragraph_values', 'texts$v2_update_text_shape_content', 'hide_context_menu']
    .map((n) => DW + n).concat(['$app$main$store$emit_BANG_', '$app$main$store$state', '$app$main$data$common$go_to_workspace', '$app$main$data$dashboard$rename_file',
      '$app$common$uuid$parse', '$app$common$uuid$next', '$app$common$data$ordered_set', '$app$common$types$text$transform_nodes', '$app$common$types$text$content__GT_text', '$app$main$fonts$fontsdb', '$app$main$refs$permissions',
      '$cljs$core$keyword', '$cljs$core$get', '$cljs$core$assoc', '$cljs$core$dissoc', '$cljs$core$conj', '$cljs$core$to_array', '$cljs$core$map_QMARK_', '$cljs$core$coll_QMARK_',
      '$cljs$core$name', '$cljs$core$seq', '$cljs$core$Keyword', '$cljs$core$keys', '$cljs$core$add_watch', '$cljs$core$_deref', '$cljs$core$PersistentArrayMap$EMPTY', '$cljs$core$PersistentHashSet$EMPTY', '$cljs$core$PersistentVector$fromArray']);
  const FIXED = '$cljs$0core$0IFn$0_invoke$0arity$0';
  /** A function of the engine for `n` arguments, whichever way the compiler wrote it. */
  function find(name, n) {
    const f = A[name + '$$'];
    if (f != null) return typeof f === 'function' && f[arity(n)] ? f[arity(n)].bind(f) : f;
    const exact = A[`${name}${FIXED}${n}$$`], rest = A[`${name}${FIXED}variadic$$`]; // the last kind takes its arguments as one list
    return exact ?? (rest && ((...a) => rest(core('seq', vec(a)))));
  }
  const known = (name) => A[name + '$$'] != null || [0, 1, 2, 3, 4, 5, 6, 7].some((n) => A[`${name}${FIXED}${n}$$`]) || !!A[`${name}${FIXED}variadic$$`];
  const core = (name, ...a) => find('$cljs$core$' + name, a.length)(...a);
  /** An event of the workspace, ready to be sent. Some are functions, some are the event itself. */
  const event = (name, ...a) => { const f = find(DW + name, a.length); return typeof f === 'function' ? f(...a) : f; };

  // ---- Between JavaScript and the engine's data --------------------------------------------------------------------
  const kws = new Map(), kw = (n) => { let k = kws.get(n); if (!k) kws.set(n, k = core('keyword', n)); return k; };
  const isKw = (v) => v instanceof A.$cljs$core$Keyword$$;
  const get = (m, ...ks) => { for (const k of ks) { if (m == null) return null; m = core('get', m, typeof k === 'string' ? kw(k) : k); } return m ?? null; };
  const list = (c) => (c == null ? [] : Array.from(core('to_array', c)));
  const uuids = new Map();
  const uuid = (s) => { let u = uuids.get(s); if (!u) uuids.set(s, u = find('$app$common$uuid$parse', 1)(s)); return u; };
  const ZERO = '00000000-0000-0000-0000-000000000000';
  const word = (v) => (v == null ? null : isKw(v) ? core('name', v) : v); // a keyword as text
  const vec = (a) => A.$cljs$core$PersistentVector$fromArray$$(a, true);
  const map = (o) => Object.entries(o).reduce((m, [k, v]) => core('assoc', m, kw(k), v), A.$cljs$core$PersistentArrayMap$EMPTY$$);
  const setOf = (a) => a.reduce((s, x) => core('conj', s, x), A.$cljs$core$PersistentHashSet$EMPTY$$);
  const ordered = (a) => a.reduce((s, x) => core('conj', s, x), find('$app$common$data$ordered_set', 0)());
  const ids = (a) => vec([].concat(a).map(uuid));
  const deref = (a) => A.$cljs$core$_deref$$(a);
  const patch = (m, o) => { for (const [k, v] of Object.entries(o)) m = v === undefined ? m : v === null ? core('dissoc', m, kw(k)) : core('assoc', m, kw(k), v); return m; };
  const now = () => (state ? deref(state) : null), S = (...ks) => get(now(), ...ks);
  function emit(...events) { try { for (const e of events) if (e != null) find('$app$main$store$emit_BANG_', 1)(e); return true; } catch (e) { say(e); tell('error', e); return false; } }

  // ---- Listening ---------------------------------------------------------------------------------------------------
  const listeners = new Map(); let due = null;
  /** `on('selection shapes', fn)`: fn runs once per frame after any of these changed. Returns a function that stops it. */
  function on(names, fn) { const all = names.split(' '); for (const n of all) { if (!listeners.has(n)) listeners.set(n, new Set()); listeners.get(n).add(fn); } return () => { for (const n of all) listeners.get(n).delete(fn); }; }
  const tell = (name, what) => { for (const fn of [...(listeners.get(name) ?? [])]) try { fn(what); } catch (e) { say(e); } };
  function changed(name) {
    if (due) { due.add(name); return; }
    due = new Set([name]);
    const run = () => { const names = due, fns = new Set(); due = null; for (const n of names) for (const fn of listeners.get(n) ?? []) fns.add(fn); for (const fn of fns) try { fn(names); } catch (e) { say(e); } };
    document.hidden ? setTimeout(run, 60) : requestAnimationFrame(run);
  }
  const fileOf = (s) => get(get(s, 'files'), get(s, 'current-file-id'));
  const pageOf = (s) => get(fileOf(s), 'data', 'pages-index', get(s, 'current-page-id'));
  const pageNames = (file) => list(get(file, 'data', 'pages')).map((id) => String(id) + get(file, 'data', 'pages-index', id, 'name')).join('\n');
  const SLICES = {
    file: (s) => get(s, 'current-file-id'), page: (s) => get(s, 'current-page-id'), shapes: (s) => get(pageOf(s), 'objects'), background: (s) => get(pageOf(s), 'background'),
    selection: (s) => get(s, 'workspace-local', 'selected'), zoom: (s) => get(s, 'workspace-local', 'zoom'), tool: (s) => get(s, 'workspace-drawing', 'tool'),
    save: (s) => get(s, 'persistence', 'status'), people: (s) => get(s, 'workspace-presence'), menu: (s) => get(s, 'workspace-local', 'context-menu'),
    edition: (s) => get(s, 'workspace-local', 'edition'), panels: (s) => get(s, 'workspace-layout'), name: (s) => get(fileOf(s), 'name'),
    view: (s) => get(s, 'workspace-local', 'vbox'), pagesIndex: (s) => get(fileOf(s), 'data', 'pages-index'), team: (s) => get(s, 'current-team-id'), rights: (s) => get(s, 'workspace-global', 'preview-id') ?? get(s, 'workspace-global', 'persistence-lock') ?? (get(s, 'render-state', 'lost') || get(s, 'permissions')), claude: (s) => get(s, 'mcp'),
  };
  /** For the engine-*.js files: one more thing to listen to, and names without which this is not the engine we know. */
  const slice = (name, fn) => { SLICES[name] = fn; }, needs = (...names) => { NEEDS.push(...names); }, waiting = [], started = (fn) => { waiting.push(fn); };
  function watch() {
    const last = {}; let names = '';
    const look = (s) => {
      for (const n in SLICES) {
        const v = SLICES[n](s); if (v === last[n]) continue; last[n] = v;
        if (n === 'pagesIndex') { const t = pageNames(fileOf(s)); if (t !== names) { names = t; changed('pages'); } } else changed(n);
      }
    };
    look(now());
    core('add_watch', state, kw('nx-studio'), (_k, _a, _old, s) => { try { look(s); } catch (e) { say(e); } });
    const live = A.$app$main$refs$workspace_wasm_modifiers$$; // where shapes are while they are being dragged
    if (live) core('add_watch', live, kw('nx-studio'), () => changed('live'));
    try { const letters = A.$app$main$refs$workspace_wasm_editor_styles$$; if (letters) core('add_watch', letters, kw('nx-studio'), () => changed('edition')); } catch (e) { say(e); } // the caret moved to letters that look different
  }

  // ---- Reading -----------------------------------------------------------------------------------------------------
  const objects = () => get(pageOf(now()), 'objects'), raw = (id) => get(objects(), uuid(id));
  const TYPES = { frame: 'frame', group: 'group', rect: 'rect', circle: 'circle', path: 'path', text: 'text', bool: 'bool', image: 'image', 'svg-raw': 'svg' };
  const role = (s) => (get(s, 'main-instance') ? 'main' : get(s, 'component-id') || get(s, 'shape-ref') ? 'copy' : null);
  /** What a row of the layer list needs. Cheap: no copy of the whole shape. */
  /** What tells a variant from the others of its set: [{name, value}]; null for every other layer. */
  const variantOf = (s) => (get(s, 'variant-id') && get(s, 'main-instance') ? list(get(fileOf(now()), 'data', 'components', get(s, 'component-id'), 'variant-properties')).map((p) => ({ name: get(p, 'name') ?? '', value: get(p, 'value') ?? '' })) : null);
  function row(id) {
    const s = raw(id); if (!s) return null;
    return { id, name: (get(s, 'variant-id') && get(s, 'main-instance') && (get(s, 'variant-error') || get(s, 'variant-name'))) || (get(s, 'name') ?? ''), get writes() { const v = variantOf(s); return v?.length > 1 && !get(s, 'variant-error') ? v.map((p) => `${p.name}=${p.value}`).join(', ') : this.name; }, // writes: what stands in the field when it is renamed
      type: TYPES[word(get(s, 'type'))] ?? 'rect', hidden: !!get(s, 'hidden'), locked: !!get(s, 'blocked'), kids: get(s, 'shapes') ? list(get(s, 'shapes')).length : 0,
      component: role(s), componentRoot: !!get(s, 'component-root'), mask: !!get(s, 'masked-group'), cover: !!get(s, 'use-for-thumbnail'), layout: word(get(s, 'layout')), variants: !!get(s, 'is-variant-container'), parent: String(get(s, 'parent-id') ?? ZERO),
      head: !!get(s, 'component-id'), dir: word(get(s, 'layout-flex-dir')), get picture() { return list(get(s, 'fills')).some((f) => !!get(f, 'fill-image')); } };
  }
  /** Ids of the layers inside `id` (the page itself when left out), the topmost first. */
  const children = (id = ZERO) => list(get(raw(id), 'shapes')).map(String).reverse();
  /** Ids of everything `id` sits in, the nearest first. */
  function parents(id) { const out = []; for (let p = String(get(raw(id), 'parent-id') ?? ZERO); p !== ZERO && out.length < 99; p = String(get(raw(p), 'parent-id') ?? ZERO)) out.push(p); return out; }
  const selection = () => list(S('workspace-local', 'selected')).map(String).filter((id) => raw(id));
  const point = (p) => ({ x: get(p, 'x'), y: get(p, 'y') });

  /** A colour as our panels see it. `_` keeps the original, so whatever we don't know survives a change. `library` and `file` are the ids of the colour style it follows and of the file that has it. */
  function paint(o, pre) {
    const g = get(o, pre + '-color-gradient'), img = get(o, pre + '-image'), op = get(o, pre + '-opacity') ?? 1, [library, file] = [get(o, pre + '-color-ref-id'), get(o, pre + '-color-ref-file')].map((x) => (x ? String(x) : null));
    if (g) return { type: word(get(g, 'type')), opacity: op, from: [get(g, 'start-x'), get(g, 'start-y')], to: [get(g, 'end-x'), get(g, 'end-y')], width: get(g, 'width'), stops: list(get(g, 'stops')).map((s) => ({ color: get(s, 'color'), opacity: get(s, 'opacity') ?? 1, at: get(s, 'offset') })), library, file, _: o };
    if (img) return { type: 'image', opacity: op, image: String(get(img, 'id')), library, file, _: o };
    return { type: 'solid', color: get(o, pre + '-color') ?? '#000000', opacity: op, library, file, _: o };
  }
  /** The other way round. Only what our panels changed is written over the original. The link to a style stays when only the opacity is another, a new one is put on, and any other change cuts it. */
  function unpaint(p, pre) {
    const was = p._ ? paint(p._, pre) : null, same = was && JSON.stringify({ ...was, _: 0 }) === JSON.stringify({ ...strip(p), _: 0 });
    if (same) return p._;
    const out = { [pre + '-opacity']: p.opacity ?? 1, [pre + '-color']: null, [pre + '-color-gradient']: null, [pre + '-image']: null, [pre + '-color-ref-id']: null, [pre + '-color-ref-file']: null };
    if (p.library && p.file) { const ref = pre + '-color-ref-', held = p.library === was?.library && p.file === was.file; if (!held) { out[ref + 'id'] = uuid(p.library); out[ref + 'file'] = uuid(p.file); } else if (bareLook(p) === bareLook(was)) { delete out[ref + 'id']; delete out[ref + 'file']; } }
    if (p.type === 'solid') out[pre + '-color'] = p.color.toLowerCase();
    else if (p.type === 'image') { if (!p._) throw new Error('A picture can only be changed, not made, here'); out[pre + '-image'] = get(p._, pre + '-image'); }
    else out[pre + '-color-gradient'] = map({ type: kw(p.type), 'start-x': p.from[0], 'start-y': p.from[1], 'end-x': p.to[0], 'end-y': p.to[1], width: p.width ?? 1, stops: vec(p.stops.map((s) => map({ color: s.color.toLowerCase(), opacity: s.opacity ?? 1, offset: s.at }))) });
    return patch(p._ ?? map({}), out);
  }
  const strip = (p) => Object.fromEntries([...(p.type === 'solid' ? ['type', 'color', 'opacity'] : p.type === 'image' ? ['type', 'opacity', 'image'] : ['type', 'opacity', 'from', 'to', 'width', 'stops']), 'library', 'file'].map((k) => [k, p[k] ?? null])), bareLook = (p) => JSON.stringify({ ...strip(p), opacity: 1 });
  const stroke = (o) => ({ ...paint(o, 'stroke'), weight: get(o, 'stroke-width') ?? 1, position: { inner: 'inside', outer: 'outside' }[word(get(o, 'stroke-alignment'))] ?? 'center', style: word(get(o, 'stroke-style')) ?? 'solid', hidden: !!get(o, 'hidden'),
    dash: get(o, 'stroke-dash'), gap: get(o, 'stroke-gap'), sides: ['top', 'right', 'bottom', 'left'].map((s) => get(o, 'stroke-width-' + s)), start: word(get(o, 'stroke-cap-start')), end: word(get(o, 'stroke-cap-end')) });
  function unstroke(s) {
    const was = s._ ? stroke(s._) : null; let out = unpaint(Object.assign(strip(s), { _: s._ }), 'stroke');
    if (!was) out = patch(out, { 'stroke-style': kw('solid'), 'stroke-alignment': kw('inner'), 'stroke-width': 1 });
    const p = {}; if (s.weight !== was?.weight) { p['stroke-width'] = s.weight; for (const side of ['top', 'right', 'bottom', 'left']) p['stroke-width-' + side] = null; }
    if (s.position !== was?.position) p['stroke-alignment'] = kw({ inside: 'inner', outside: 'outer' }[s.position] ?? 'center');
    if (s.style !== was?.style) p['stroke-style'] = kw(s.style ?? 'solid');
    if (!!s.hidden !== !!was?.hidden) p.hidden = !!s.hidden;
    if (s.dash !== was?.dash) p['stroke-dash'] = s.dash ?? null; if (s.gap !== was?.gap) p['stroke-gap'] = s.gap ?? null;
    return patch(out, p);
  }
  const shadow = (o) => ({ style: word(get(o, 'style')) === 'inner-shadow' ? 'inner' : 'drop', x: get(o, 'offset-x'), y: get(o, 'offset-y'), blur: get(o, 'blur'), spread: get(o, 'spread'), hidden: !!get(o, 'hidden'), color: get(o, 'color', 'color') ?? '#000000', opacity: get(o, 'color', 'opacity') ?? 1, _: o });
  const unshadow = (s) => patch(s._ ?? map({ id: find('$app$common$uuid$next', 0)() }), { style: kw(s.style === 'inner' ? 'inner-shadow' : 'drop-shadow'), 'offset-x': s.x, 'offset-y': s.y, blur: Math.max(0, s.blur), spread: s.spread, hidden: !!s.hidden,
    color: s._ && shadow(s._).color === s.color ? patch(get(s._, 'color'), { opacity: s.opacity }) : map({ color: s.color.toLowerCase(), opacity: s.opacity }) });
  /** How a layer is saved as a file. It is kept on the layer, so everybody who opens the file has it. `suffix` goes behind the name. */
  const saveAs = (o) => ({ type: word(get(o, 'type')) ?? 'png', scale: get(o, 'scale') ?? 1, suffix: get(o, 'suffix') ?? '', _: o });
  const blurOf = (o) => (o ? { value: get(o, 'value'), hidden: !!get(o, 'hidden') } : null);
  const TEXT = ['font-id', 'font-family', 'font-variant-id', 'font-size', 'font-weight', 'font-style', 'line-height', 'letter-spacing', 'text-transform', 'text-decoration'];
  const TEXT_KEYS = { fontId: 'font-id', family: 'font-family', variant: 'font-variant-id', size: 'font-size', weight: 'font-weight', style: 'font-style', lineHeight: 'line-height', letterSpacing: 'letter-spacing', transform: 'text-transform', decoration: 'text-decoration', align: 'text-align' }, LINK = ['typography-ref-id', 'typography-ref-file'], STYLED = ['fontId', 'family', 'variant', 'size', 'weight', 'style', 'lineHeight', 'letterSpacing', 'transform']; // STYLED: what a text style says
  const MIXED = 'mixed'; // the value of a field when the chosen layers, or the letters of a text, differ
  function textOf(s, id) {
    const editing = String(S('workspace-local', 'edition') ?? '') === id, styles = editing && A.$app$main$refs$workspace_wasm_editor_styles$$ ? deref(A.$app$main$refs$workspace_wasm_editor_styles$$) : null;
    const ask = (name, attrs) => event(name, map({ shape: s, attrs: vec(attrs.map(kw)), ...(styles && get(styles, uuid(id)) ? { 'editor-styles': get(styles, uuid(id)) } : {}) }));
    const v = ask('texts$current_text_values', [...TEXT, ...LINK, 'fills']), p = ask('texts$current_paragraph_values', ['text-align', 'line-height']), out = {};
    const plain = (x) => { const w = word(x); return w === 'multiple' ? MIXED : w; };
    for (const [k, n] of Object.entries(TEXT_KEYS)) out[k] = plain(get(k === 'align' ? p : v, n));
    for (const k of ['size', 'lineHeight', 'letterSpacing']) if (out[k] !== MIXED && out[k] != null) out[k] = parseFloat(out[k]);
    [out.library, out.file] = LINK.map((n) => { const x = plain(get(v, n)); return x == null || x === MIXED ? x : String(x); });
    out.valign = word(get(s, 'content', 'vertical-align')) ?? 'top'; out.grow = word(get(s, 'grow-type')) ?? 'fixed';
    const fills = get(v, 'fills'); out.fills = word(fills) === 'multiple' ? MIXED : list(fills).map((f) => paint(f, 'fill'));
    return out;
  }
  const round = (n) => (typeof n === 'number' ? Math.round(n * 100) / 100 : n);
  function box(s) { const p = list(get(s, 'points')).map(point); return p.length ? { x: Math.min(...p.map((q) => q.x)), y: Math.min(...p.map((q) => q.y)) } : { x: get(s, 'x') ?? 0, y: get(s, 'y') ?? 0 }; }
  function moving(s, id) { // a shape while it is dragged: the store changes only when it is dropped
    const m = A.$app$main$refs$workspace_wasm_modifiers$$ && deref(A.$app$main$refs$workspace_wasm_modifiers$$); if (!m) return s;
    const hit = list(m).find((e) => String(core('nth', e, 0)) === id); return hit ? A.$app$common$geom$shapes$apply_transform$$(s, core('nth', hit, 1)) : s;
  }
  /** Everything the right panel shows about one layer, as plain values. X and Y are measured from the frame it sits in. */
  function shape(id) {
    let s = raw(id); if (!s) return null; try { s = moving(s, id); } catch (e) { say(e); }
    const type = TYPES[word(get(s, 'type'))] ?? 'rect', b = box(s), f = String(get(s, 'frame-id') ?? ZERO), o = f === ZERO ? { x: 0, y: 0 } : { x: get(raw(f), 'x') ?? 0, y: get(raw(f), 'y') ?? 0 }, sel = get(s, 'selrect'), parent = raw(String(get(s, 'parent-id') ?? ZERO));
    const flow = word(get(s, 'layout')), inside = word(get(parent, 'layout')), own = String(get(s, 'parent-id') ?? ZERO) === f, pad = get(s, 'layout-padding'), corners = ['r1', 'r2', 'r3', 'r4'].map((r) => get(s, r) ?? 0), text = type === 'text' ? textOf(s, id) : null;
    const tokens = {}; for (const k of list(core('keys', get(s, 'applied-tokens') ?? map({})))) tokens[word(k)] = String(get(s, 'applied-tokens', k));
    return { id, name: get(s, 'name') ?? '', type, x: round(b.x - o.x), y: round(b.y - o.y), w: round(get(sel, 'width') ?? get(s, 'width')), h: round(get(sel, 'height') ?? get(s, 'height')), rotation: round(get(s, 'rotation') ?? 0), flipX: !!get(s, 'flip-x'), flipY: !!get(s, 'flip-y'),
      ratio: !!get(s, 'proportion-lock'), hidden: !!get(s, 'hidden'), locked: !!get(s, 'blocked'), opacity: get(s, 'opacity') ?? 1, blend: word(get(s, 'blend-mode')) ?? 'normal', corners: ['frame', 'rect', 'image'].includes(type) ? corners : null, clip: type === 'frame' ? !get(s, 'show-content') : null, shown: type === 'frame' && String(get(s, 'parent-id') ?? ZERO) === ZERO ? !get(s, 'hide-in-viewer') : null,
      fills: text ? text.fills : list(get(s, 'fills')).map((p) => paint(p, 'fill')), strokes: list(get(s, 'strokes')).map(stroke), shadows: list(get(s, 'shadow')).map(shadow), blur: blurOf(get(s, 'blur')), backgroundBlur: blurOf(get(s, 'background-blur')), text,
      layout: flow ? { type: flow, dir: word(get(s, flow === 'grid' ? 'layout-grid-dir' : 'layout-flex-dir')) ?? 'row', wrap: word(get(s, 'layout-wrap-type')) === 'wrap', gap: [get(s, 'layout-gap', 'row-gap') ?? 0, get(s, 'layout-gap', 'column-gap') ?? 0], padding: ['p1', 'p2', 'p3', 'p4'].map((k) => get(pad, k) ?? 0), align: word(get(s, 'layout-align-items')) ?? 'start', justify: word(get(s, 'layout-justify-content')) ?? 'start' } : null,
      sizing: flow || inside ? { h: word(get(s, 'layout-item-h-sizing')) ?? 'fix', v: word(get(s, 'layout-item-v-sizing')) ?? 'fix', canHug: !!flow, canFill: !!inside && !get(s, 'layout-item-absolute') } : null, absolute: inside ? !!get(s, 'layout-item-absolute') : null,
      constraints: f !== ZERO && (!inside || get(s, 'layout-item-absolute')) ? { h: word(get(s, 'constraints-h')) ?? (own ? 'left' : 'scale'), v: word(get(s, 'constraints-v')) ?? (own ? 'top' : 'scale') } : null, component: role(s), componentRoot: !!get(s, 'component-root'), mask: !!get(s, 'masked-group'), exports: list(get(s, 'exports')).map(saveAs), inExports: type === 'frame' ? !get(s, 'hide-fill-on-export') : null, tokens };
  }
  /** The chosen layers as one: a value that differs is `Engine.MIXED`, a value not every layer has is null. */
  function merged(which = selection()) {
    const all = which.map(shape).filter(Boolean); if (!all.length) return null; if (all.length === 1) return { ...all[0], ids: which, count: 1, types: [all[0].type] };
    const bare = (v) => JSON.stringify(v, (k, x) => (k === '_' ? undefined : x)), out = { ids: which, count: all.length, types: [...new Set(all.map((s) => s.type))] };
    const join = (vs) => { if (vs.some((v) => v == null)) return null; const a = vs[0]; if (vs.every((v) => bare(v) === bare(a))) return a; return typeof a === 'object' && !Array.isArray(a) ? Object.fromEntries(Object.keys(a).map((k) => [k, vs.every((v) => bare(v[k]) === bare(a[k])) ? a[k] : MIXED])) : MIXED; };
    for (const k of Object.keys(all[0])) if (k !== 'id') out[k] = join(all.map((s) => s[k]));
    return out;
  }
  const file = () => ({ id: String(S('current-file-id') ?? ''), team: String(S('current-team-id') ?? ''), project: String(get(fileOf(now()), 'project-id') ?? S('current-project-id') ?? ''), name: get(fileOf(now()), 'name') ?? '' });
  const pages = () => { const f = fileOf(now()), cur = String(S('current-page-id') ?? ''); return list(get(f, 'data', 'pages')).map((id) => ({ id: String(id), name: get(f, 'data', 'pages-index', id, 'name') ?? '', current: String(id) === cur })); };
  /** Also false while an earlier version is shown on the canvas (Engine.versions), and while the engine holds the file because saving fails or the canvas is dark (Engine.notice). */
  const canEdit = () => { try { if (S('workspace-global', 'preview-id') || S('workspace-global', 'persistence-lock') || S('render-state', 'lost')) return false; const p = deref(A.$app$main$refs$permissions$$); return p == null || get(p, 'can-edit') !== false; } catch { return true; } };
  /** 'saved', 'saving' or 'error'. */
  const saveState = () => { const s = word(S('persistence', 'status')); return s == null || s === 'saved' ? 'saved' : s === 'error' || s === 'retrying' ? 'error' : 'saving'; };
  /** Nothing waits to be sent: only now may the file be left. */
  const clean = () => { try { const p = globalThis.debug.persistenceState(); return p.clean === true || (p.crashed && !p.queued && !p.buffered && !p.leaveWarning && (p.status ?? 'saved') === 'saved'); } catch { return saveState() === 'saved'; } }; // after an error the engine never calls it clean
  function people() {
    try { const me = ctx.currentUser, all = [me, ...Array.from(ctx.activeUsers ?? [])], seen = new Set(); return all.filter((u) => u?.id && !seen.has(String(u.id)) && seen.add(String(u.id))).map((u, i) => ({ id: String(u.id), name: u.name ?? '', color: u.color ?? null, photo: /\/assets\/by-id\//.test(u.avatarUrl ?? '') ? u.avatarUrl : null, me: i === 0 })); } catch (e) { say(e); return []; }
  }
  const TOOL = { frame: 'frame', rect: 'rect', circle: 'ellipse', text: 'text', path: 'pen', line: 'line', arrow: 'arrow', curve: 'pencil', comments: 'comment' }, TOOL_BACK = Object.fromEntries(Object.entries(TOOL).map(([a, b]) => [b, a]));
  const tool = () => TOOL[word(S('workspace-drawing', 'tool'))] ?? 'move';
  const zoom = () => S('workspace-local', 'zoom') ?? 1;
  const menu = () => { const m = S('workspace-local', 'context-menu'); return m ? { kind: word(get(m, 'kind')) ?? 'viewport', ...point(get(m, 'position')), under: list(get(m, 'hover-ids')).map(String), chosen: !!get(m, 'has-selection?') } : null; };
  /** What the canvas shows, in the numbers of the page (x, y, w, h), its zoom, and where it is in the window (left, top, width, height). Null while there is no canvas. */
  function view() { const v = S('workspace-local', 'vbox'), n = document.getElementById('viewport-controls'); if (!v || !n) return null; const b = n.getBoundingClientRect(); return b.width ? { x: get(v, 'x'), y: get(v, 'y'), w: get(v, 'width'), h: get(v, 'height'), zoom: zoom(), left: b.left, top: b.top, width: b.width, height: b.height } : null; }
  /** From a point of the page to one of the window, and back. */
  const toScreen = (p, v = view()) => v && { x: v.left + (p.x - v.x) * v.zoom, y: v.top + (p.y - v.y) * v.zoom }, toPage = (p, v = view()) => v && { x: v.x + (p.x - v.left) / v.zoom, y: v.y + (p.y - v.top) / v.zoom };
  let fontList = [], fontsFrom = null;
  /** All fonts of this server, by name: `{id, name, own}`. `own` fonts were uploaded by the team. */
  function fonts() { const db = deref(A.$app$main$fonts$fontsdb$$); if (db !== fontsFrom) { fontsFrom = db; fontList = list(core('keys', db)).map((k) => { const f = core('get', db, k); return { id: String(k), name: get(f, 'name') ?? get(f, 'family') ?? String(k), own: word(get(f, 'backend')) === 'custom' }; }).sort((a, b) => (a.name < b.name ? -1 : 1)); } return fontList; }
  function font(id) { const f = core('get', deref(A.$app$main$fonts$fontsdb$$), id); return f ? { id, family: get(f, 'family') ?? get(f, 'name'), name: get(f, 'name') ?? get(f, 'family'), variants: list(get(f, 'variants')).map((v) => ({ id: get(v, 'id'), name: get(v, 'name'), weight: String(get(v, 'weight')), style: word(get(v, 'style')) ?? 'normal' })) } : null; }

  // ---- Writing -----------------------------------------------------------------------------------------------------
  let open = null, closing = 0;
  /** Everything between begin() and end() becomes one step of undo. Keep it as short as one drag: the engine closes it after 20 s. */
  function begin() { dispatchEvent(new Event('studio-user-writes')); if (closing) { clearTimeout(closing); finish(); } if (!open) { open = Symbol('nx'); emit(event('undo$start_undo_transaction', open)); } }
  const finish = () => { closing = 0; if (open) { emit(event('undo$commit_undo_transaction', open)); open = null; } };
  function end(now) { if (now && open) { clearTimeout(closing); finish(); } else if (open && !closing) closing = setTimeout(finish, 160); } // the engine may still hold back the last value of a drag for a moment
  /** Closes the open step and takes it back, for a drag that is given up. Older steps stay when nothing was written in it. */
  function giveUp() { const some = !!open && list(S('workspace-undo', 'transaction', 'undo-changes')).length > 0; end(true); if (some && !S('workspace-undo', 'transaction')) emit(event('undo$undo')); }
  function together(fn) { const own = !open; if (own) begin(); try { return fn(); } finally { if (own) finish(); } }
  // Claude writes into the same history (mcp-canvas-bridge.js), and no step may hold work of both, so steps that are still open end before it starts. The engine
  // keeps one open for as long as a text is edited, which goes on once Claude has written. It notes a text that is typed for the first time only when it is
  // left, on the step on top, and that one is Claude's by then. So the text is noted here, the way the engine does it, and counts as any other from here on.
  let typing = null;
  function note(id) {
    const content = get(raw(String(id)), 'content'); // the engine would delete a text without any letter
    if (content && find('$app$common$types$text$content__GT_text', 1)(content).trim()) emit(A[`${DW}texts$v2_update_text_shape_content${FIXED}variadic$$`](id, content, core('seq', vec([kw('finalize?'), true]))));
  }
  addEventListener('studio-claude-starts', () => {
    if (!state) return; end(true); const steps = list(core('keys', S('workspace-undo', 'transactions-pending') ?? map({}))), at = S('workspace-local', 'edition');
    if (at && row(String(at))?.type === 'text') note(at);
    typing = steps.find((id) => String(id) === String(at)) ?? null;
    for (const id of steps) emit(event('undo$commit_undo_transaction', id)); emit((s) => patch(s, { 'workspace-new-text-shapes': null, 'workspace-text-session-geom': null }));
  });
  addEventListener('studio-claude-ends', () => {
    const at = state && S('workspace-local', 'edition'); if (at && !raw(String(at))) emit(event('edition$clear_edition_mode')); // Claude deleted what was open, and the engine would stay in it
    else if (typing && String(at) === String(typing)) emit(event('undo$start_undo_transaction', typing, kw('timeout'), null)); typing = null;
  });
  /** `part`: what of a list or a padding is another, so that the engine takes only the token of that off ('none': no token goes). Without it all tokens of what changed go. */
  const change = (which, fn, part) => emit(event('shapes$update_shapes', ids(which), fn, ...(part ? [map({ 'changed-sub-attr': vec([kw(part)]) })] : [])));
  const under = (id) => { const out = []; (function walk(i) { for (const k of children(i)) { out.push(k); walk(k); } })(id); return out; };
  const fit = (n, low, high) => Math.min(high, Math.max(low, n));
  /** Which part of the first stroke is another. Null when both its paint and its weight are, or when it is a new one: then both of its tokens go. */
  function strokePart(id, v) {
    const l = list(get(raw(id), 'strokes')), was = l[0] && stroke(l[0]), n = v[0]; if (!was || !n?._ || v.length < l.length) return null;
    const heavy = n.weight !== was.weight; return JSON.stringify(strip(n)) !== JSON.stringify(strip(was)) ? (heavy ? null : 'stroke-color') : heavy ? 'stroke-width' : 'none';
  }
  const HOW = {
    x: (w, v) => emit(event('update_positions', ids(w), map({ x: v }))), y: (w, v) => emit(event('update_positions', ids(w), map({ y: v }))),
    w: (w, v) => emit(event('update_dimensions', ids(w), kw('width'), Math.max(0.01, v))), h: (w, v) => emit(event('update_dimensions', ids(w), kw('height'), Math.max(0.01, v))),
    rotation: (w, v) => emit(event('increase_rotation', ids(w), ((v % 360) + 360) % 360)), ratio: (w, v) => change(w, (s) => patch(s, v ? { 'proportion-lock': true, proportion: (get(s, 'selrect', 'width') ?? 1) / (get(s, 'selrect', 'height') || 1) } : { 'proportion-lock': false })),
    hidden: (w, v) => emit(event('update_shape_flags', ids(w), map({ hidden: !!v }))),
    locked: (w, v) => { emit(event('update_shape_flags', ids(w.flatMap((i) => [i, ...under(i)])), map({ blocked: !!v }))); if (v) select(selection().filter((i) => !w.includes(i))); },
    name: (w, v) => { for (const i of w) { const of = variantOf(raw(i)); if (of) { const plain = of.length === 1 && !v.includes('='), t = plain ? v.replace(/,/g, '').trim().slice(0, 60).trim() : v.trim(); if (t) emit(event('rename_shape_or_variant', null, null, uuid(i), plain ? `${of[0].name}=${t}` : t)); continue; } const p = ctx.currentPage.getShapeById(i); if (p && v.trim()) p.name = v.trim(); } },
    opacity: (w, v) => change(w, (s) => patch(s, { opacity: fit(v, 0, 1) })), blend: (w, v) => change(w, (s) => patch(s, { 'blend-mode': kw(v) })), clip: (w, v) => change(w, (s) => patch(s, { 'show-content': !v })), shown: (w, v) => change(w, (s) => patch(s, { 'hide-in-viewer': v ? null : true })),
    corners: (w, v) => change(w, (s) => patch(s, Object.fromEntries(v.map((r, i) => ['r' + (i + 1), r == null ? undefined : Math.max(0, r)])))),
    fills: (w, v) => { const f = vec(v.map((p) => unpaint(p, 'fill'))), text = w.filter((i) => row(i)?.type === 'text'), rest = w.filter((i) => !text.includes(i)); for (const i of text) letters(i, { fills: f }); if (rest.length) change(rest, (s) => patch(s, { fills: f })); },
    strokes: (w, v) => { const l = vec(v.map(unstroke)); change(w, (s) => patch(s, { strokes: l }), strokePart(w[0], v)); }, shadows: (w, v) => { const l = vec(v.map(unshadow)); change(w, (s) => patch(s, { shadow: v.length ? l : null })); },
    blur: (w, v) => blurTo(w, 'blur', 'layer-blur', v), backgroundBlur: (w, v) => blurTo(w, 'background-blur', 'background-blur', v),
    exports: (w, v) => { const l = vec(v.map((o) => patch(o._ ?? map({}), { type: kw(o.type), scale: o.scale, suffix: o.suffix ?? '' }))); change(w, (s) => patch(s, { exports: l })); }, inExports: (w, v) => change(w.filter((i) => row(i)?.type === 'frame'), (s) => patch(s, { 'hide-fill-on-export': !v })),
    constraints: (w, v) => change(w, (s) => patch(s, { 'constraints-h': v.h ? kw(v.h) : undefined, 'constraints-v': v.v ? kw(v.v) : undefined })),
    sizing: (w, v) => emit(event('shape_layout$update_layout_child', ids(w), map({ ...(v.h ? { 'layout-item-h-sizing': kw(v.h) } : {}), ...(v.v ? { 'layout-item-v-sizing': kw(v.v) } : {}) }))),
    absolute: (w, v) => emit(event('shape_layout$update_layout_child', ids(w), map({ 'layout-item-absolute': !!v }))),
    layout: (w, v) => {
      if (v === null) return emit(event('shape_layout$remove_layout', ids(w)));
      const has = w.filter((i) => row(i)?.layout); if (!has.length) return emit(event('shape_layout$create_layout', kw(v.type ?? 'flex')));
      const p = {}; if (v.dir) p[row(has[0]).layout === 'grid' ? 'layout-grid-dir' : 'layout-flex-dir'] = kw(v.dir); if (v.wrap != null) p['layout-wrap-type'] = kw(v.wrap ? 'wrap' : 'nowrap');
      if (v.gap) p['layout-gap'] = map({ ...(v.gap[0] != null ? { 'row-gap': Math.max(0, v.gap[0]) } : {}), ...(v.gap[1] != null ? { 'column-gap': Math.max(0, v.gap[1]) } : {}) });
      if (v.padding) { const was = shape(has[0])?.layout?.padding ?? [], to = v.padding.map((n, i) => Math.max(0, n ?? was[i] ?? 0)); p['layout-padding'] = map(Object.fromEntries(to.map((n, i) => ['p' + (i + 1), n]).filter((_, i) => v.padding[i] != null))); p['layout-padding-type'] = kw(to[0] === to[2] && to[1] === to[3] ? 'simple' : 'multiple'); } // null: this side stays, and keeps its token
      if (v.align) p['layout-align-items'] = kw(v.align); if (v.justify) p['layout-justify-content'] = kw(v.justify);
      const off = ['row-gap', 'column-gap'].filter((_, i) => v.gap?.[i] != null), worn = off.length ? has.filter((i) => off.some((k) => get(raw(i), 'applied-tokens', k) != null)) : []; // the engine forgets to take the token of a gap off
      return together(() => { const ok = emit(event('shape_layout$update_layout', ids(has), map(p))); if (worn.length) change(worn, (s) => patch(s, { 'applied-tokens': patch(get(s, 'applied-tokens'), Object.fromEntries(off.map((k) => [k, null]))) })); return ok; });
    },
    text: (w, v) => {
      const attrs = {}, free = v.library === null || (!v.library && STYLED.some((k) => v[k] !== undefined)); for (const [k, n] of Object.entries(TEXT_KEYS)) if (v[k] !== undefined) attrs[n] = String(v[k]); if (v.valign) attrs['vertical-align'] = v.valign; if (v.library && v.file) { attrs[LINK[0]] = uuid(v.library); attrs[LINK[1]] = uuid(v.file); }
      if (free) for (const i of w) if (textOf(raw(i), i).library) loosen(i); // the next change of the style would take back what is set here
      const load = v.fontId && A.$app$main$fonts$ensure_loaded_BANG_$$; if (load) try { load(v.fontId); } catch (e) { say(e); }
      if (Object.keys(attrs).length) for (const i of w) letters(i, attrs); if (v.grow) change(w, (s) => patch(s, { 'grow-type': kw(v.grow) }));
    },
  };
  /** The letters that are chosen in the text editor, or the whole text. The editor does not tell what it was given, so the panel would keep the old value. */
  function letters(id, attrs) { const m = map(attrs); if (String(S('workspace-local', 'edition') ?? '') === id) try { emit(event('texts_v3$v3_update_text_editor_styles', uuid(id), m)); } catch (e) { say(e); } emit(event('texts$update_attrs', uuid(id), m)); }
  /** Lets go of a text style; the letters keep their look. The engine writes the link on paragraphs too, where its own way of taking it off forgets it. */
  function loosen(id) { const none = Object.fromEntries(LINK.map((k) => [k, null])); if (String(S('workspace-local', 'edition') ?? '') === id) letters(id, none); else change([id], (s) => patch(s, { content: find('$app$common$types$text$transform_nodes', 2)((n) => patch(n, none), get(s, 'content')) })); }
  /** Gives the keyboard back to the text that is being edited, after a field of ours. */
  function typeOn() { if (S('workspace-local', 'edition')) document.getElementById('text-editor-wasm-input')?.focus({ preventScroll: true }); }
  const blurTo = (w, key, type, v) => change(w, (s) => patch(s, { [key]: v ? patch(get(s, key) ?? map({ id: find('$app$common$uuid$next', 0)(), type: kw(type) }), { value: Math.max(0, v.value), hidden: !!v.hidden }) : null }));
  /** `set(ids, {opacity: 0.5})`. The keys are those of `shape()`; several keys in one call are one step of undo. */
  function set(which, values) {
    which = [].concat(which).filter((i) => raw(i)); const keys = Object.keys(values).filter((k) => HOW[k]); if (!which.length || !keys.length || !canEdit()) return false;
    try { keys.length === 1 && !['text', 'fills', 'locked', 'name'].includes(keys[0]) ? HOW[keys[0]](which, values[keys[0]]) : together(() => { for (const k of keys) HOW[k](which, values[k]); }); return true; } catch (e) { say(e); tell('error', e); return false; }
  }
  const select = (which) => emit(event('selection$select_shapes', ordered([].concat(which).filter((i) => raw(i)).map(uuid))));
  let lit = null; function highlight(id) { if (lit === id) return; if (lit) emit(event('highlight$dehighlight_shape', uuid(lit))); lit = id; if (id && raw(id)) emit(event('highlight$highlight_shape', uuid(id))); }
  function useTool(name) { const t = TOOL_BACK[name]; emit(kw('interrupt'), event('edition$clear_edition_mode')); emit(t ? event('drawing$select_for_drawing', kw(t)) : event('drawing$common$clear_drawing', null)); }
  /** What a menu or a shortcut can do with the chosen layers. */
  const DO = {
    undo: () => { end(true); return emit(event('undo$undo')); }, redo: () => { end(true); return emit(event('undo$redo')); }, copy: () => emit(event('clipboard$copy_selected')), cut: () => emit(event('clipboard$copy_selected')) && emit(event('delete_selected')), paste: () => emit(event('paste_from_clipboard')),
    duplicate: () => emit(event('variants$duplicate_or_add_variant')), delete: () => emit(event('delete_selected')), selectAll: () => emit(event('selection$select_all')),
    group: () => emit(event('groups$group_selected')), ungroup: () => emit(event('groups$ungroup_selected')), mask: () => emit(event('mask_group')), unmask: () => emit(event('unmask_group')), component: () => emit(event('libraries$add_component', null, null)),
    frame: () => emit(event('shapes$create_artboard_from_selection', null, null, null, null, null)), detach: () => together(() => { for (const i of selection()) if (row(i).component === 'copy' && row(i).head) emit(event('libraries$detach_component', uuid(i))); }),
    forward: () => emit(event('vertical_order_selected', kw('up'), null)), backward: () => emit(event('vertical_order_selected', kw('down'), null)), front: () => emit(event('vertical_order_selected', kw('top'), null)), back: () => emit(event('vertical_order_selected', kw('bottom'), null)),
    flipX: () => emit(event('flip_horizontal_selected')), flipY: () => emit(event('flip_vertical_selected')),
    autoLayout: () => emit(event('shape_layout$create_layout', kw('flex'))), hide: () => { const w = selection(), v = !w.every((i) => row(i).hidden); set(w, { hidden: v }); }, lock: () => { const w = selection(), v = !w.every((i) => row(i).locked); set(w, { locked: v }); },
    zoomIn: () => zoomTo(zoom() * 1.5), zoomOut: () => zoomTo(zoom() / 1.5), zoomFit: () => emit(event('zoom$zoom_to_fit_all')), zoomSelection: () => emit(event('zoom$zoom_to_selected_shape')), zoom100: () => zoomTo(1),
  };
  /** Cut, copy, paste or choose all in the text that is being edited. The engine keeps these to itself, but its own menu, which nobody sees, has them. */
  const textAct = (name) => document.querySelectorAll('[data-testid="context-menu"] li[class*="menu-item"]')[['cut', 'copy', 'paste', 'all'].indexOf(name)]?.click();
  /** Whether there is a step to undo or to redo. */
  const history = () => { const u = S('workspace-undo'), n = list(get(u, 'items')).length, i = get(u, 'index') ?? n - 1; return { undo: n > 0 && i > -1, redo: i < n - 1 }; };
  function act(name) { if (!DO[name]) return say('No action ' + name); try { return DO[name](); } catch (e) { say(e); tell('error', e); return false; } }
  /** 1 is 100 %. The engine's own action takes how many times larger it becomes. */
  const zoomTo = (z) => emit(event('zoom$set_zoom', null, fit(z, 0.01, 200) / (zoom() || 1)));
  /** 'left', 'hcenter', 'right', 'top', 'vcenter' or 'bottom'; 'horizontal' and 'vertical' share the space out evenly. */
  const align = (how) => (how === 'horizontal' || how === 'vertical' ? emit(event('distribute_objects', kw(how), null)) : emit(event('align_objects', kw({ left: 'hleft', hcenter: 'hcenter', right: 'hright', top: 'vtop', vcenter: 'vcenter', bottom: 'vbottom' }[how]), null)));
  /** Puts layers into `parent` (null is the page) at `index`, counted from the bottom. */
  const move = (which, parent, index) => emit(event('shapes$relocate_shapes', setOf(which.map(uuid)), uuid(parent ?? ZERO), index, false));
  /**
   * Where layers may go: `fits(ids)` returns (parent | null) => yes or no. A copy keeps its structure, a component is never
   * inside itself, a main component sits in no other one. `move` does not ask: the engine would then drop the move and
   * still change the layers, or make a file the server refuses to save.
   */
  function fits(which) {
    const moved = new Set(which), all = which.flatMap((i) => [i, ...under(i)]).map(raw), of = (s) => String(get(s, 'component-id') ?? ''), kinds = new Set(all.map(of).filter(Boolean)), has = (k) => all.some((s) => get(s, k)), main = has('main-instance'), sets = has('is-variant-container');
    const home = (i) => String(get(raw(i), 'parent-id') ?? ZERO), stuck = which.some((i) => get(raw(home(i)), 'shape-ref'));
    return (parent) => {
      if (stuck) return false; const to = parent ?? ZERO, up = to === ZERO ? [] : [to, ...parents(to)]; if (up.some((i) => moved.has(i))) return false; if (which.every((i) => home(i) === to)) return true;
      const over = up.map(raw); if (get(over[0], 'is-variant-container') && !which.every((i) => get(raw(i), 'main-instance'))) return false;
      return !over.some((s) => get(s, 'shape-ref') || kinds.has(of(s)) || (main && of(s)) || (sets && (of(s) || get(s, 'is-variant-container'))));
    };
  }
  const goTo = (o) => emit(find('$app$main$data$common$go_to_workspace', 99)(...Object.entries(o).flatMap(([k, v]) => [kw(k), uuid(v)])));
  const page = {
    open: (id) => goTo({ 'page-id': id }), add: () => emit(event('pages$create_page', map({ 'file-id': S('current-file-id') }))), rename: (id, name) => name.trim() && emit(event('pages$rename_page', uuid(id), name.trim())),
    remove: (id) => pages().length > 1 && emit(event('pages$delete_page', uuid(id))), background: () => get(pageOf(now()), 'background') ?? '#e8e9ea', setBackground: (hex) => { try { ctx.currentPage.background = hex; } catch (e) { say(e); } },
  };
  const renameFile = (name) => name.trim() && emit(find('$app$main$data$dashboard$rename_file', 1)(map({ id: S('current-file-id'), name: name.trim() })));
  const showMenu = (v) => { if (!v) emit(event('hide_context_menu')); };
  /** What the engine drew. When it could not, its answer is nothing, or the four letters "null". */
  const drawn = (bytes) => { if (!(bytes?.length > 4)) throw new Error('nothing was drawn'); return bytes; };
  /** Draws one layer into a picture file: type is png, jpeg, webp, svg or pdf. */
  const picture = async (id, type, scale) => new Blob([await embed(type, drawn(await ctx.currentPage.getShapeById(id).export({ type, scale })))], { type: { png: 'image/png', jpeg: 'image/jpeg', webp: 'image/webp', svg: 'image/svg+xml', pdf: 'application/pdf' }[type] });
  /** An SVG only names its pictures and fonts, by the address of this app, which works nowhere else: they are put into the file. What the server no longer has stays a name. */
  async function embed(type, bytes) {
    if (type !== 'svg') return bytes; let text = new TextDecoder().decode(bytes);
    for (const url of new Set(Array.from(text.matchAll(/(?:href=|url\()"([^"]+)"/g), (m) => m[1]).filter((u) => u.startsWith(location.origin + '/')))) {
      const r = await fetch(url.replaceAll('&amp;', '&')); if (r.status === 404) continue; if (!r.ok) throw new Error('a picture or font did not come'); const blob = await r.blob();
      const data = await new Promise((done, no) => { const f = new FileReader(); f.onload = () => done(f.result); f.onerror = () => no(f.error); f.readAsDataURL(blob); }); text = text.replaceAll(`"${url}"`, () => `"${data}"`);
    }
    return text;
  }
  /** Several frames as the pages of one PDF, in this order. It is drawn beside the page, so the canvas goes on. `onturn(done, all)` hears how far it is, `signal` stops it. */
  const booklet = (which, onturn, signal) => new Promise((done, no) => {
    const id = find('$app$common$uuid$next', 0)(), all = new Set(which.flatMap((i) => [i, ...under(i)])), message = { cmd: kw('exports/run-local'), 'job-id': id, kind: kw('pdf-frames'), name: 'pages', background: page.background(), objects: [...all].reduce((m, i) => core('assoc', m, uuid(i), raw(i)), map({})), exports: vec(which.map((i) => map({ 'object-id': uuid(i), type: kw('pdf'), scale: 1, name: row(i).name, suffix: '' }))) };
    signal?.addEventListener('abort', () => { try { find('$app$main$worker$emit_BANG_', 1)(map({ cmd: kw('exports/cancel'), 'job-id': id })); } catch (e) { say(e); } no(new Error('stopped')); }, { once: true });
    find('$app$main$worker$ask_many_BANG_', 1)(map(message)).subscribe({ next: (m) => { const what = word(get(m, 'type')); if (what === 'progress') onturn?.(get(m, 'done'), get(m, 'total')); else if (what === 'done') done(get(m, 'blob')); else if (what) no(new Error(get(m, 'hint') ?? what)); }, error: no, complete: () => no(new Error('no answer')) });
  });
  /** What saving needs to know of a layer; x and y are those of the page. */
  const forExport = (id) => { const s = raw(id), b = get(s, 'selrect'); return s && { id, name: get(s, 'name') ?? '', frame: word(get(s, 'type')) === 'frame', hidden: !!get(s, 'hidden'), x: get(b, 'x') ?? 0, y: get(b, 'y') ?? 0, w: get(b, 'width') ?? 0, h: get(b, 'height') ?? 0, exports: list(get(s, 'exports')).map(saveAs) }; };
  /** The layers of this page that say how they are saved, the topmost first. */
  const exporting = () => under(ZERO).filter((i) => list(get(raw(i), 'exports')).length > 0);
  const canBooklet = () => known('$app$main$worker$ask_many_BANG_') && known('$app$main$worker$emit_BANG_');

  /** Where the small version of a picture is, for `image` of a paint. */
  const imageUrl = (id) => new URL(`assets/by-file-media-id/${id}/thumbnail`, document.baseURI).href;

  // ---- Penpot's own panels -----------------------------------------------------------------------------------------
  const flag = (n) => { const f = S('workspace-layout'); return !!f && list(f).some((k) => word(k) === n); };
  /** Takes Penpot's panels away; it mounts them with every start. Guides that are no longer drawn must not catch shapes either. */
  function hidePanels() {
    if (!S('workspace-layout')) return false; if (flag('hide-ui')) return true;
    emit(find(DW + 'layout$toggle_layout_flag', 99)(kw('hide-ui'), kw('force?'), true)); if (flag('snap-ruler-guides')) emit(event('layout$remove_layout_flag', kw('snap-ruler-guides'))); return flag('hide-ui');
  }

  /** The left edge of the canvas moved by `px`. The places remembered for the other pages and files move with it, so that their drawing is found where it was in the window. */
  const shiftViews = (px) => emit((s) => {
    const all = get(s, 'workspace-cache'); if (!all) return s;
    return patch(s, { 'workspace-cache': list(core('keys', all)).reduce((m, k) => { const l = core('get', m, k), x = get(l, 'vbox', 'x'); return x == null ? m : core('assoc', m, k, patch(l, { vbox: patch(get(l, 'vbox'), { x: x + px / (get(l, 'zoom') || 1) }) })); }, all) });
  });

  // ---- Around the file -----------------------------------------------------------------------------------------------
  // Only some menus need these. `can(name)` says whether this build has it; what is missing is left out of the menu.
  const DATA = '$app$main$data$', call = (name, ...a) => { const f = find(DATA + name, a.length); return emit(typeof f === 'function' ? f(...a) : f); };
  const EXTRA = { present: 'common$go_to_viewer', placeImages: 'workspace$media$upload_media_workspace', claude: 'workspace$mcp$connect_mcp', cover: 'workspace$shapes$toggle_file_thumbnail_selected', theme: 'profile$persist_profile' };
  const can = (name) => !!A && !!EXTRA[name] && known(DATA + EXTRA[name]);
  /** The file as a presentation, in this window. See engine-viewer.js. */
  const present = () => Engine.show.open();
  /** Sends what still waits to be sent. True when the server has all of it, false when that did not work in ten seconds. */
  async function sendAll() { if (S('workspace-local', 'edition')) { useTool('move'); await wait(120); } emit(kw('app.main.data.persistence/force-persist')); for (let i = 0; i < 100; i++) { await wait(i ? 100 : 40); if (clean()) return true; } return false; } // a text is stored when its editor closes
  /** Somebody joined the team of the open file: the engine reads again who is in it, so that a comment can mention them. */
  const mates = () => loaded() && S('current-team-id') && known(DATA + 'team$fetch_members') && call('team$fetch_members', S('current-team-id'));
  /** The chosen frame becomes the picture of the file, or is no longer (`row.cover`). There is one for the whole file. */
  const cover = () => call(EXTRA.cover);
  /** Dark to light and back. The engine's own switch goes round three (dark, light, as the system) and would save each of them. */
  const toggleTheme = (want = theme() === 'dark' ? 'light' : 'dark') => S('profile') && emit(find(DATA + 'profile$set_profile', 1)(core('assoc', S('profile'), kw('theme'), want)), find(DATA + EXTRA.theme, 0)());
  /** 'light' or 'dark'; null until the engine has read the profile and decided. */
  const theme = () => { if (!S('profile')) return null; const c = document.body?.classList; return c?.contains('light') ? 'light' : c?.contains('default') ? 'dark' : null; };
  /** Puts pictures from the computer in the middle of what is visible. */
  function placeImages(files) { const v = deref(A.$app$main$refs$vbox$$), at = map({ x: get(v, 'x') + get(v, 'width') / 2, y: get(v, 'y') + get(v, 'height') / 2 }), P = find('$app$common$geom$point$point', 2); return call(EXTRA.placeImages, map({ 'file-id': S('current-file-id'), blobs: core('seq', vec([...files])), position: P ? P(get(at, 'x'), get(at, 'y')) : at })); }
  /** Null when this server or account has no MCP, otherwise {key: a valid key exists, state: 'connected' | 'connecting' | 'disconnected'}. */
  const claude = () => { const m = S('mcp'); return m && get(m, 'enabled') ? { key: !!get(m, 'token-valid'), state: word(get(m, 'connection-status')) ?? 'disconnected' } : null; };
  const connectClaude = (yes) => call(yes ? EXTRA.claude : 'workspace$mcp$user_disconnect_mcp');
  /** What was done on the server is done, also when the engine cannot be told: then it hears it at the next start. */
  const tellIt = (fn) => { const go = () => { try { return !!fn(); } catch (e) { say(e); return false; } }; return state ? go() : (started(go), false); };
  /** Claude was switched on or off, or got another key, on the server: every window of this app hears it. Until the engine is there it waits. */
  const claudeChanged = (yes) => tellIt(() => emit(find('$app$main$broadcast$event', 2)(kw(yes ? 'mcp/enable' : 'mcp/disable'), map({}))));
  /** The profile is another one on the server (name, picture, theme, settings): the engine reads it again. */
  let stale = false; const profileChanged = () => { if (!state && stale) return; stale = true; tellIt(() => call('profile$refresh_profile')); };
  /** Shows a theme without saving it. False while the engine does not know the person. */
  const wear = (want) => !!state && !!S('profile') && tellIt(() => emit(find(DATA + 'profile$set_profile', 1)(core('assoc', S('profile'), kw('theme'), want))));
  /** Switches of the canvas: 'rulers', 'show-pixel-grid', 'snap-pixel-grid', 'display-guides', 'dynamic-alignment', 'snap-guides'. */
  const option = (name) => flag(name), setOption = (name, yes) => (flag(name) === !!yes ? true : yes ? emit(find(DW + 'layout$toggle_layout_flag', 99)(kw(name), kw('force?'), true)) : emit(event('layout$remove_layout_flag', kw(name))));
  /** The arrows between frames are drawn while this is on. */
  const prototype = (yes) => emit(event('layout$set_options_mode', kw(yes ? 'prototype' : 'design')));
  /** A picture of a file that is not open, drawn beside the page: resolves with {image: a data URL, background}. `revn` is the version of the file. */
  const sketch = (id, revn, width = 504) => new Promise((done, no) => {
    const late = setTimeout(() => no(new Error('the picture took too long')), 90000), end = (fn) => (v) => { clearTimeout(late); try { fn(v); } catch (e) { no(e); } };
    find('$app$main$worker$ask_BANG_', 1)(map({ cmd: kw('thumbnails/generate-for-file-wasm'), revn, 'file-id': uuid(id), width })).subscribe({
      next: end((m) => { const svg = String(get(m, 'data') ?? ''), image = /href="(data:image\/[a-z]+;base64,[^"]+)"/.exec(svg)?.[1]; image ? done({ image, background: /background(?:-color)?:\s*([^;"]+)/.exec(svg)?.[1] ?? '#fff' }) : no(new Error('no picture')); }), error: end(no),
    });
  });
  /** New frames are called "Frame", as everywhere here; the engine would say "Board". */
  function named() { const key = '$app$common$types$shape$setup_shape$$', make = A[key]; if (typeof make !== 'function' || make.nx) return; A[key] = Object.assign((p) => { const s = make(p); return get(s, 'name') === 'Board' && !get(p, 'name') && word(get(s, 'type')) === 'frame' ? patch(s, { name: 'Frame' }) : s; }, { nx: true }); }
  /** The renderer can show a debug label in the corner of the canvas (SHOW_WASM_INFO). This keeps it off. */
  function hush() { const m = A.$app$common$render_wasm$wasm$internal_module$$, f = m?._set_render_options; if (!f || f.nx) return; m._set_render_options = Object.assign((flags, dpr) => f(flags & ~8, dpr), { nx: true }); try { m._set_render_options(0, devicePixelRatio); } catch (e) { say(e); } }

  /** The page of the engine sometimes hears "the canvas is ready" before "it is not ready yet", when another promise of its own is just being kept. It then waits forever and
   *  the canvas stays empty. So what it still has to hear comes first. */
  function inOrder() { const key = '$app$render_wasm$api$init_canvas_context$$', init = A[key]; if (typeof init !== 'function' || init.nx) return; A[key] = Object.assign((canvas) => { const s = A.$rumext$v2$scheduler$$; if (s?.queue?.length && !s.depth) { const late = s.queue; s.queue = []; for (const f of late) f(); } return init(canvas); }, { nx: true }); }

  // ---- Start -------------------------------------------------------------------------------------------------------
  const wait = (ms) => new Promise((r) => setTimeout(r, ms));
  /** Resolves with what the page is built from. An import before the page's import map is read would load a second engine. */
  async function load(slow) {
    while (document.readyState === 'loading') await wait(20);
    const key = '__nx' + Math.random().toString(36).slice(2), s = document.createElement('script'), base = new URL('./js/shared.js', document.baseURI).href;
    s.type = 'module'; s.textContent = `import * as m from ${JSON.stringify(base)}; globalThis[${JSON.stringify(key)}] = m.$APP;`; document.head.append(s);
    let broken = false; s.onerror = () => { broken = true; }; for (let i = 0; !globalThis[key] && !broken; i++) { await wait(i < 1500 ? 40 : 400); if (i === 1500) slow?.(); } s.remove(); const app = globalThis[key]; delete globalThis[key]; return app;
  }
  /** `{ok: true}` when this is the Penpot we know, otherwise `{ok: false, why}`; `away`: it did not arrive at all. `slow` is called when it takes more than a minute. */
  async function start(slow) {
    const app = await load(slow); for (let i = 0; i < 50 && globalThis.penpotVersion == null; i++) await wait(40); const version = String(globalThis.penpotVersion ?? ''); if (version && !version.startsWith(BUILD)) return { ok: false, why: `Penpot ${version} is not ${BUILD}` }; // the page says its version just before it asks for the engine
    A = app; if (!A) return { ok: false, away: true, why: 'the engine did not load' };
    const missing = NEEDS.filter((n) => !known(n)); if (missing.length) return { ok: false, why: 'missing: ' + missing.join(' ') };
    state = A.$app$main$store$state$$; watch(); on('page shapes zoom viewer', hush); hush(); named(); inOrder(); for (const fn of waiting) try { fn(); } catch (e) { say(e); } return { ok: true };
  }
  /** True when the engine knows its pages. Without that (the server was away when it started) it cannot open a file. */
  const routed = () => !!S('router');
  /** True while a file is open and its page can be shown. */
  const ready = () => hasPanels() && !!objects(), hasPanels = () => !!S('workspace-layout') && !!(ctx ??= globalThis.ɵcontext); // the context comes with the first file
  /** True once the engine is here, with or without a file. */
  const loaded = () => !!state;
  /** True while the engine shows an error page instead of the file, for example because the file was deleted. When its drawing breaks, only the page itself shows it. What it is: engine-notice.js. */
  const failed = () => !!S('exception') || !!document.querySelector('#app .main_ui_static__main-message');

  return { start, loaded, routed, ready, hasPanels, failed, on, MIXED, ROOT: ZERO, row, children, parents, under, selection, shape, merged, file, pages, canEdit, saveState, clean, people, tool, zoom, view, toScreen, toPage, menu, fonts, font,
    set, begin, end, giveUp, together, select, highlight, useTool, act, textAct, history, align, move, fits, page, renameFile, showMenu, zoomTo, picture, forExport, exporting, booklet, canBooklet, sendAll, imageUrl, hidePanels, shiftViews, goTo, can, present, cover, theme, toggleTheme, placeImages, claude, connectClaude, claudeChanged, profileChanged, wear, option, setOption, prototype, sketch, mates,
    editing: () => !!S('workspace-local', 'edition'), typeOn, has: (id) => !!raw(id), 
    _: { get, S, kw, event, emit, find, known, core, map, list, word, vec, setOf, uuid, ids, patch, deref, now, raw, objects, fileOf, pageOf, point, paint, unpaint, stroke, unstroke, change, changed, tell, slice, needs, started, say, DW, DATA, get app() { return A; } } };
})();
