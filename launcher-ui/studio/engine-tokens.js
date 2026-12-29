// Design tokens and the guides of the page: `Engine.tokens` and `Engine.guides`, and `Engine.space` for what lies on a layer.
//
// A token is a named value ("color.brand.main") in a set. Sets stand in an order: when two that are on have a token of the
// same name, the lower one wins. A theme is a choice of sets; of the themes in one group at most one is on. A layer keeps
// the NAME of a token per property, and the engine writes the value into the layer again whenever the token changes.
//
// The engine works values out (sums, references). That is the only expensive part, so it is done once per state of the
// token data, and never in a file without tokens. What we write goes in as the engine's own changes, all of one act in one
// step of undo together with what the engine then does to the layers.
{
  const { get, S, kw, event, emit, find, core, map, list, word, vec, setOf, uuid, patch, deref, now, raw, objects, fileOf, pageOf, change, slice, needs, say, DW } = Engine._;
  const LIB = '$app$common$types$tokens_lib$', STATUS = '$app$common$types$tokens_status$', TOKEN = '$app$common$types$token$', USE = 'tokens$application$', COMMIT = '$app$main$data$changes$commit_changes', WORK = '$app$main$data$tokenscript$resolve_tokens', LIVE = '$app$main$refs$workspace_wasm_modifiers', FEATURE = '$app$main$features$active_feature_QMARK_', MOVED = '$app$common$geom$shapes$apply_transform';
  needs(...['get_sets', 'get_set', 'get_set_tree', 'get_tokens_', 'get_id', 'get_name', 'get_description', 'get_themes', 'make_token', 'make_token_set'].map((n) => LIB + n), STATUS + 'get_active_set_ids', STATUS + 'theme_active_QMARK_', TOKEN + 'shape_type__GT_attributes',
    ...[USE + 'apply_token', USE + 'attr__GT_shape_update', USE + 'update_stroke_width', 'tokens$propagation$propagate_workspace_tokens', 'tokens$library_edit$set_tokens_source', 'guides$update_guides', 'guides$remove_guide'].map((n) => DW + n), COMMIT, WORK, LIVE, FEATURE, MOVED, ...['into', 'count', 'vals', 'nth', 'vector_QMARK_', '_EQ_'].map((n) => '$cljs$core$' + n));
  const T = (name, ...a) => find(LIB + name, a.length)(...a), newId = () => find('$app$common$uuid$next', 0)(), named = (m, name) => core('get', m, name), NONE = '00000000-0000-0000-0000-000000000000', own = () => String(S('current-file-id') ?? '');

  // ---- What there is ----------------------------------------------------------------------------------------------------
  // The tokens are those of this file or, when the file follows a library, those of the library. What is on is always kept in this file.
  const dataOf = (s) => get(fileOf(s), 'data'), sourceOf = (s) => get(dataOf(s), 'tokens-source'), libOf = (s) => { const from = sourceOf(s), d = from ? get(s, 'files', from, 'data') : dataOf(s); return get(d, 'tokens-lib'); };
  let stamp = 0, seen = [];
  slice('tokens', (s) => { const d = dataOf(s), next = [get(d, 'tokens-source'), libOf(s), get(d, 'tokens-status')]; if (next.some((v, i) => v !== seen[i])) { seen = next; stamp++; } return stamp; });
  const kept = new Map(); function once(key, make) { const k = kept.get(key); if (k && k.stamp === stamp) return k.out; const out = make(); kept.set(key, { stamp, out }); return out; }
  /** A value of the engine as plain text, numbers, lists and objects. */
  const plain = (v) => (v == null || typeof v !== 'object' ? v ?? null : core('map_QMARK_', v) ? Object.fromEntries(list(core('keys', v)).map((k) => [word(k), plain(core('get', v, k))])) : core('coll_QMARK_', v) ? list(v).map(plain) : word(v));
  const read = (t, set) => ({ id: String(get(t, 'id')), name: get(t, 'name'), type: word(get(t, 'type')), value: plain(get(t, 'value')), note: get(t, 'description') ?? '', set, _: t });
  /** Everything there is: the sets with their tokens in the order of the file, by name too. */
  const all = () => once('all', () => {
    const lib = libOf(now()), status = get(dataOf(now()), 'tokens-status'); if (!lib) return { lib: null, status, sets: [], byId: new Map() };
    const on = status ? new Set(list(find(STATUS + 'get_active_set_ids', 1)(status)).map(String)) : new Set();
    const sets = list(T('get_sets', lib)).map((s) => { const id = String(T('get_id', s)), name = T('get_name', s), path = name.split('/'); return { id, name, path: path.slice(0, -1), label: path.at(-1), note: T('get_description', s) ?? '', on: on.has(id), tokens: new Map(list(core('vals', T('get_tokens_', s))).map((t) => [get(t, 'name'), read(t, id)])), _: s }; });
    return { lib, status, sets, byId: new Map(sets.map((s) => [s.id, s])) };
  });
  const has = () => !!libOf(now()) && once('has', () => all().sets.some((s) => s.tokens.size));
  /** True when the tokens can be changed here: not while they are those of a library. Which theme is on can always be chosen. */
  const editable = () => Engine.canEdit() && !sourceOf(now());
  /** The sets in their order, a later one wins: {id, name, path: the groups it is in, label, on, count, note}. */
  const sets = () => once('sets', () => all().sets.map(({ id, name, path, label, on, note, tokens }) => ({ id, name, path, label, on, note, count: tokens.size })));
  const rawThemes = () => once('rawThemes', () => { const { lib } = all(); return lib ? list(T('get_themes', lib)).filter((t) => String(get(t, 'id')) !== NONE) : []; }); // the engine has one of its own for the sets that are on without a theme
  const themeOn = (t) => { const { status } = all(); return !!status && !!find(STATUS + 'theme_active_QMARK_', 2)(status, get(t, 'id')); };
  /** {id, name, group, on, sets: names, note}. */
  const themes = () => once('themes', () => rawThemes().map((t) => ({ id: String(get(t, 'id')), name: get(t, 'name'), group: get(t, 'group') ?? '', on: themeOn(t), sets: list(get(t, 'sets')), note: get(t, 'description') ?? '' })));

  // ---- Values worked out --------------------------------------------------------------------------------------------------
  /** What is wrong, in plain words. The codes are the engine's. */
  const WRONG = {
    'empty-input': () => 'Enter a value.', 'direct-self-reference': () => 'A token cannot refer to itself.', 'circular-reference': () => 'These tokens refer to each other in a circle.', 'name-collision': () => 'Another token has a name inside this one.',
    'missing-reference': (v) => { const n = [].concat(v)[0]; return !n ? 'It refers to a token that is not there.' : all().sets.some((s) => s.tokens.has(n)) ? `“${n}” is in a set that is off.` : `There is no token called “${n}”.`; },
    'invalid-color': () => 'This is not a color.', 'number-too-large': () => 'This number is too large.', 'division-by-zero': () => 'It divides by zero.', 'incompatible-units': (v) => `These units do not go together${[].concat(v ?? []).length ? ': ' + [].concat(v).join(', ') : ''}.`, 'unknown-function': (v) => `“${v}” is not something it can work out.`, 'function-argument-out-of-range': () => 'A number in it is out of range.',
    'value-with-units': () => 'Leave out the unit.', 'value-with-percent': () => 'Leave out the percent sign.', 'invalid-token-value-opacity': () => 'Enter 0 to 1, or a percentage.', 'invalid-token-value-stroke-width': () => 'Enter a number, 0 or more.', 'invalid-token-value-text-case': () => 'Enter none, uppercase, lowercase or capitalize.', 'invalid-token-value-text-decoration': () => 'Enter none, underline or strike-through.',
    'invalid-token-value-font-weight': () => 'Enter a weight such as 400, or a name such as Bold.', 'invalid-token-value-font-family': () => 'Enter the name of a font.', 'composite-line-height-needs-font-size': () => 'A line height needs a font size.', 'invalid-token-value-shadow-blur': () => 'The blur cannot be less than 0.', 'invalid-token-value-shadow-spread': () => 'The spread cannot be less than 0.',
  };
  const NUMBERS = ['border-radius', 'dimensions', 'font-size', 'letter-spacing', 'number', 'rotation', 'sizing', 'spacing', 'stroke-width'], odd = (type) => (type === 'color' ? 'This is not a color.' : NUMBERS.includes(type) ? 'Enter a number.' : 'This value does not work here.');
  const wrong = (e, type) => WRONG[word(get(e, 'error/code'))]?.(plain(get(e, 'error/value'))) ?? odd(type);
  const references = (v, out = new Set()) => { if (typeof v === 'string') for (const m of v.matchAll(/\{([^}]*)\}/g)) out.add(m[1].trim()); else if (v && typeof v === 'object') for (const x of Object.values(v)) references(x, out); return out; };
  const work = (tokens) => find(WORK, 1)(tokens.reduce((m, t) => core('assoc', m, get(t, 'name'), t), map({})));
  const tidy = (n, digits = 2) => String(+(+n).toFixed(digits)), title = (s) => s && s[0].toUpperCase() + s.slice(1).replace(/-/g, ' ');
  const hex = (v) => { const m = typeof v === 'string' && /^#([0-9a-f]{6})([0-9a-f]{2})?$/i.exec(v); return m ? { color: '#' + m[1].toUpperCase(), opacity: m[2] ? Math.round(parseInt(m[2], 16) / 2.55) / 100 : 1 } : null; };
  /** A value as it is written on a chip or below a field. */
  function shown(type, v) {
    if (v == null) return ''; const n = typeof v === 'number', c = hex(v);
    if (c) return c.opacity < 1 ? `${c.color} ${Math.round(c.opacity * 100)}%` : c.color; if (type === 'opacity' && n) return tidy(v * 100) + '%'; if (type === 'rotation' && n) return tidy(v) + '°'; if (n) return tidy(v, 3);
    if (type === 'font-family') return [].concat(v)[0] ?? ''; if (type === 'text-case' || type === 'text-decoration' || type === 'font-weight') return title(String(v));
    if (type === 'typography' && typeof v === 'object') { const high = v['line-height'], size = v['font-size']; return [[].concat(v['font-family'] ?? [])[0], v['font-weight'] && title(String(v['font-weight'])), size != null && tidy(size) + (typeof high === 'number' ? '/' + tidy(high * size) : '')].filter(Boolean).join(' '); }
    if (type === 'shadow' && Array.isArray(v)) return v.map((s) => ['offset-x', 'offset-y', 'blur', 'spread'].map((k) => tidy(s[k] ?? 0)).join(' ')).join(', ');
    return typeof v === 'object' ? '' : String(v);
  }
  const answer = (type, r) => { const e = r && get(r, 'errors'), v = r && !e ? plain(get(r, 'resolved-value')) : null; return { shown: shown(type, v), color: type === 'color' ? hex(v) : null, error: e ? wrong(list(e)[0], type) : v == null ? odd(type) : null }; };
  /** A color or number as it is needs no working out, and most tokens are one. */
  const simple = (t) => (typeof t.value !== 'string' ? null : t.type === 'color' && hex(t.value) ? t.value.toLowerCase() : NUMBERS.includes(t.type) && /^-?\d{1,5}(\.\d+)?(px)?$/.test(t.value) && (t.type !== 'stroke-width' || t.value[0] !== '-') && (t.type !== 'number' || !t.value.endsWith('px')) ? parseFloat(t.value) : null);
  /** These tokens worked out: only what is not simple goes to the engine, with what it leads to. `look(name)` finds what is referred to. */
  function worked(tokens, look) {
    const out = new Map(), rest = [], needed = new Map(); for (const t of tokens) { const v = simple(t); if (v == null) rest.push(t); else out.set(t.name, { shown: shown(t.type, v), color: hex(v), error: null }); }
    const todo = rest.map((t) => t.name), mine = new Map(rest.map((t) => [t.name, t])); while (todo.length) { const n = todo.pop(), t = needed.has(n) ? null : mine.get(n) ?? look(n); if (!t) continue; needed.set(n, t); todo.push(...references(t.value)); }
    const done = rest.length ? work([...needed.values()].map((t) => t._)) : null; for (const t of rest) out.set(t.name, answer(t.type, named(done, t.name))); return out;
  }
  /** The tokens that count, by name: those of the sets that are on, the last one of each name, worked out. */
  const effective = () => once('effective', () => { const out = new Map(); for (const s of all().sets) if (s.on) for (const t of s.tokens.values()) out.set(t.name, t); const done = worked(out.values(), (n) => out.get(n)); for (const [n, t] of out) out.set(n, { ...t, ...done.get(n) }); return out; });
  /** Tokens worked out where they count for less, or not at all: with their own set on top of those that are on. */
  const apart = (tokens, setId) => { const { sets: l, byId } = all(), home = byId.get(setId); return worked(tokens, (n) => home?.tokens.get(n) ?? effective().get(n) ?? (home?.on ? null : l.map((s) => s.tokens.get(n)).findLast(Boolean))); };
  /**
   * The tokens of a set in the order of the file: {id, name, type, value, note, set, shown: the value as text, color: {color, opacity} | null,
   * error: what is wrong | null, over: a set further down has the last word}. `value` is what was typed: text, a list of fonts, or an object for typography and a list of them for shadows.
   */
  const tokens = (setId) => once('tokens ' + setId, () => {
    const s = all().byId.get(setId); if (!s) return []; const best = effective(), here = [...s.tokens.values()], counts = (t) => s.on && best.get(t.name)?.set === s.id, rest = here.filter((t) => !counts(t)), done = rest.length ? apart(rest, setId) : null;
    return here.map((t) => (counts(t) ? { ...best.get(t.name), over: false } : { ...t, ...done.get(t.name), over: s.on }));
  });

  // ---- Where a token goes ---------------------------------------------------------------------------------------------------
  const CORNERS = ['r1', 'r2', 'r3', 'r4'], SIDES = ['top', 'right', 'bottom', 'left'].map((s) => 'stroke-width-' + s), GAPS = ['column-gap', 'row-gap'], PADS = ['p1', 'p2', 'p3', 'p4'], MARGINS = ['m1', 'm2', 'm3', 'm4'], SIZES = ['width', 'height'], LIMITS = ['layout-item-min-w', 'layout-item-max-w', 'layout-item-min-h', 'layout-item-max-h'];
  /** Where a type can be used, in the order of a menu. */
  const PLACES = { color: ['fill', 'stroke-color'], 'border-radius': CORNERS, spacing: [...GAPS, ...PADS, ...MARGINS], sizing: [...SIZES, ...LIMITS], dimensions: [...SIZES, ...LIMITS, ...GAPS, ...PADS, ...MARGINS, ...CORNERS, ...SIDES, 'x', 'y'], 'stroke-width': SIDES, opacity: ['opacity'], rotation: ['rotation'], number: ['rotation', 'line-height'], shadow: ['shadow'],
    typography: ['typography'], 'font-family': ['font-family'], 'font-size': ['font-size'], 'font-weight': ['font-weight'], 'letter-spacing': ['letter-spacing'], 'text-case': ['text-case'], 'text-decoration': ['text-decoration'] };
  /** Where a click puts it. */
  const USUAL = { ...PLACES, color: ['fill'], spacing: GAPS, sizing: SIZES, dimensions: SIZES, number: ['rotation'] };
  /** The layers a token is written on: a group has no look of its own, so what is in it. */
  const bearers = (ids) => ids.flatMap((id) => { const s = raw(id); return !s ? [] : word(get(s, 'type')) === 'group' ? bearers(Engine.children(id)) : [id]; });
  const able = new Map(); // what a type of layer can take
  function takes(id, prop) {
    const s = raw(id), type = word(get(s, 'type')), flow = word(get(s, 'layout')), inside = !!get(raw(String(get(s, 'parent-id'))), 'layout'), key = type + ' ' + flow; if (!able.has(key)) able.set(key, new Set(list(find(TOKEN + 'shape_type__GT_attributes', 2)(kw(type), get(s, 'layout'))).map(word)));
    return MARGINS.includes(prop) || LIMITS.includes(prop) ? inside || (LIMITS.includes(prop) && !!flow) : able.get(key).has(prop);
  }
  const used = (id, prop) => { const n = get(raw(id), 'applied-tokens', prop); return n == null ? null : String(n); };
  /** The name of the token a property of the layers has: null for none, `Engine.MIXED` when they differ. */
  function at(prop, ids = Engine.selection()) { const l = bearers(ids).filter((id) => takes(id, prop)).map((id) => used(id, prop)); return !l.length ? null : l.every((n) => n === l[0]) ? l[0] : Engine.MIXED; }
  /** Where a token of this type can go on these layers: [{prop, name: the token that is there now, see `at`}]. Margins only where one is used: nothing here shows them. */
  function places(type, ids = Engine.selection()) { const l = bearers(ids); return (PLACES[type] ?? []).filter((p) => l.some((id) => takes(id, p) && (!MARGINS.includes(p) || used(id, p)))).map((prop) => ({ prop, name: at(prop, ids) })); }
  /** The tokens that can be used for a property: those that count, without the ones that do not work. */
  const fitting = (prop) => (has() ? [...effective().values()].filter((t) => !t.error && PLACES[t.type]?.includes(prop)) : []);
  const sided = (id) => ['rect', 'frame'].includes(word(get(raw(id), 'type'))); // only these have a stroke per side

  /**
   * Puts the token called `name` on layers, on the given properties or on the usual ones. Resolves with false when it cannot be done:
   * the token is in no set that is on, or none of the layers has such a property.
   */
  async function apply(name, props, ids = Engine.selection()) {
    const t = effective().get(name), l = bearers(ids); props = (props ?? USUAL[t?.type] ?? []).filter((p) => PLACES[t?.type]?.includes(p) && l.some((id) => takes(id, p))); if (!t || t.error || !props.length || !Engine.canEdit()) return false;
    if (Engine.editing()) { emit(event('edition$clear_edition_mode')); await new Promise((r) => setTimeout(r, 60)); } // the engine takes no tokens while a text is being written
    const update = find(DW + USE + 'attr__GT_shape_update', 0), groups = new Map(), add = (key, fn, prop, on) => { const g = groups.get(key) ?? { fn, props: [], on: new Set() }; g.props.push(prop); for (const id of on) g.on.add(id); groups.set(key, g); };
    const sides = props.filter((p) => SIDES.includes(p)), split = sides.length < 4 ? l.filter((id) => sided(id)) : [], whole = l.filter((id) => !split.includes(id)); // a layer without a stroke per side has them all at once
    for (const p of sides) if (split.length) add('sides', core('get', update, kw(p)), p, split); if (sides.length && whole.length) for (const p of SIDES) add('whole', find(DW + USE + 'update_stroke_width', 3), p, whole);
    for (const p of props) if (!SIDES.includes(p)) { const fn = core('get', update, kw(p)); add(fn, fn, p, l.filter((id) => takes(id, p))); }
    const pads = props.filter((p) => PADS.includes(p)), uneven = pads.includes('p1') !== pads.includes('p3') || pads.includes('p2') !== pads.includes('p4');
    return held(() => {
      if (uneven) change(l.filter((id) => takes(id, 'p1')), apartPads, 'none'); for (const g of groups.values()) emit(event(USE + 'apply_token', map({ attributes: setOf(g.props.map(kw)), token: t._, 'shape-ids': vec([...g.on].map(uuid)), 'on-update-shape': g.fn })));
    }, groups.size);
  }
  /** The engine lets one side stand for two until it is told that they differ. */
  const apartPads = (s) => (word(get(s, 'layout-padding-type')) === 'multiple' ? s : patch(s, { 'layout-padding-type': kw('multiple'), 'layout-padding': patch(get(s, 'layout-padding') ?? map({}), { p3: get(s, 'layout-padding', 'p1') ?? 0, p4: get(s, 'layout-padding', 'p2') ?? 0 }) }));
  /** Takes the tokens off these properties. The layers keep how they look. */
  function takeOff(props, ids = Engine.selection()) { const l = bearers(ids).filter((id) => props.some((p) => used(id, p) != null)), none = Object.fromEntries(props.map((p) => [p, null])); return !!l.length && Engine.canEdit() && change(l, (s) => patch(s, { 'applied-tokens': patch(get(s, 'applied-tokens') ?? map({}), none) })); }

  // ---- One step of undo ---------------------------------------------------------------------------------------------------
  // The engine works a value out in its own time and then writes it into the layers in a step of its own. So a step of ours is kept
  // open around it until the last one of the engine has been closed.
  let watcher = null; const waiting = [], pending = (s) => list(core('keys', get(s, 'workspace-undo', 'transactions-pending') ?? map({})));
  slice('tokensHeld', (s) => { watcher?.(s); return null; });
  /** Runs `fn` and resolves with true when the engine has finished `n` steps after it. */
  async function held(fn, n = 1) {
    const file = own(); while (watcher) await new Promise((go) => waiting.push(go)); if (own() !== file) return false; const key = Symbol('nx-tokens'), before = new Set([...pending(now()), key]), met = new Set(); let calm = 0, last = held; // last: nothing is the same as this
    return new Promise((done) => {
      const finish = () => { clearTimeout(calm); clearTimeout(late); watcher = null; emit(event('undo$commit_undo_transaction', key)); done(true); for (const go of waiting.splice(0)) go(); }, late = setTimeout(finish, 12000);
      // The state also changes with the pointers of others and with scrolling, which says nothing about steps.
      const look = (s) => { const undo = get(s, 'workspace-undo'); if (undo === last) return; last = undo; const mine = pending(s).filter((k) => !before.has(k)); mine.forEach((k) => met.add(k)); clearTimeout(calm); if (!mine.length) calm = setTimeout(finish, met.size >= n ? 160 : 1500); };
      watcher = look; dispatchEvent(new Event('studio-user-writes')); emit(event('undo$start_undo_transaction', key)); try { fn(); } catch (e) { say(e); Engine._.tell('error', e); } look(now());
    });
  }
  /** The function, but only once no step is open: it works out what to write from the data as it is by then. One after the other, and not in another file. */
  const inTurn = (fn) => async (...a) => { const file = own(); while (watcher) await new Promise((go) => waiting.push(go)); return own() === file ? fn(...a) : false; };
  /** Runs `fn`, which does several of these things, as one step of undo. */
  const oneStep = inTurn(async (fn) => { const key = Symbol('nx-tokens-all'); dispatchEvent(new Event('studio-user-writes')); emit(event('undo$start_undo_transaction', key)); try { return await fn(); } finally { emit(event('undo$commit_undo_transaction', key)); } });
  /**
   * Writes changes of the engine: `steps` are pairs [what to do, how to undo it], each a list of plain objects. `spread`: the values of layers follow.
   * Resolves when all of it is done; the data itself is there at once.
   */
  function commit(steps, spread = true) {
    if (!steps.length) return Promise.resolve(false); const made = (o) => map({ ...o, type: kw(o.type) }), redo = steps.flatMap((s) => s[0]).map(made), undo = [...steps].reverse().flatMap((s) => s[1]).map(made);
    return held(() => { emit(find(COMMIT, 1)(map({ 'redo-changes': vec(redo), 'undo-changes': vec(undo) }))); if (spread) emit(event('tokens$propagation$propagate_workspace_tokens', null)); }, spread ? 1 : 0);
  }
  const asMap = (record) => core('into', map({}), record);
  const tokenStep = (setId, id, attrs, was) => [[{ type: 'set-token', 'set-id': uuid(setId), 'token-id': uuid(id), attrs }], [{ type: 'set-token', 'set-id': uuid(setId), 'token-id': uuid(id), attrs: was }]];
  const setAttrs = (s, more = {}) => map({ id: uuid(s.id), name: s.name, description: s.note ?? '', tokens: T('get_tokens_', s._), ...more }), setChange = (id, attrs) => ({ type: 'set-token-set', id: uuid(id), attrs }), themeChange = (id, attrs) => ({ type: 'set-token-theme', id: uuid(id), attrs });
  /** Which sets and themes are on, as a change and its opposite. */
  function statusStep(themeIds, setIds) { const so = (t, s) => ({ type: 'set-tokens-status', 'theme-ids': setOf(t.map(uuid)), 'set-ids': setOf(s.map(uuid)) }), { status } = all(), was = status ? list(find(STATUS + 'get_active_set_ids', 1)(status)).map(String) : []; return [[so(themeIds, setIds)], [so(status ? themes().filter((t) => t.on).map((t) => t.id) : [], was)]]; }
  /** The sets of these themes; `l` is how the themes will be. */
  const setsOf = (l) => { const names = new Set(l.flatMap((t) => t.sets)); return sets().filter((s) => names.has(s.name)).map((s) => s.id); };

  // ---- Tokens ----------------------------------------------------------------------------------------------------------------
  const NAME = /^[a-zA-Z0-9_-][a-zA-Z0-9$_-]*(\.[a-zA-Z0-9$_-]+)*$/;
  /** The way a name is written: 'Color / Brand main' → 'Color.Brand-main'. */
  const cleanName = (n) => String(n ?? '').trim().replace(/\s*[/.]\s*/g, '.').replace(/\s+/g, '-').replace(/^\.+|\.+$/g, '');
  /** What a value of ours is for the engine. Empty parts of a typography are left out. */
  function made(type, v) {
    if (typeof v === 'number' || typeof v === 'boolean') v = String(v); const ref = typeof v === 'string' && /^\s*\{[^}]*\}\s*$/.test(v), fonts = (f) => (Array.isArray(f) ? vec(f) : /^\s*\{[^}]*\}\s*$/.test(f) ? f.trim() : vec(String(f).split(',').map((x) => x.trim().replace(/^(['"])(.*)\1$/, '$2')).filter(Boolean)));
    if (ref) return v.trim(); if (type === 'font-family') return v == null || v === '' ? '' : fonts(v);
    if (type === 'typography' && v && typeof v === 'object') return map(Object.fromEntries(Object.entries(v).filter(([, x]) => x != null && String(x).trim() !== '').map(([k, x]) => [k, k === 'font-family' ? fonts(x) : String(x).trim()])));
    if (type === 'shadow' && Array.isArray(v)) return vec(v.map((s) => map({ ...Object.fromEntries(['offset-x', 'offset-y', 'blur', 'spread'].map((k) => [k, String(s[k] ?? '').trim() || '0'])), color: String(s.color ?? '').trim() || '#000000', inset: s.inset === true || s.inset === 'true' })));
    return typeof v === 'string' ? v.trim() : plain(v) == null ? '' : String(v);
  }
  const make = (o) => find(LIB + 'make_token', 1)(map({ ...(o.id ? { id: uuid(o.id) } : {}), name: o.name, type: kw(o.type), value: made(o.type, o.value), description: o.note ?? '' }));
  const empty = (type, v) => (type === 'typography' && v && typeof v === 'object' ? !Object.values(v).some((x) => String(x ?? '').trim()) : type === 'shadow' && Array.isArray(v) ? !v.length : !String(v ?? '').trim());
  /** What is wrong with a name, or null. `id`: the token that will have it. */
  function nameError(setId, id, name) {
    const n = cleanName(name), l = all().sets; if (!n) return 'Give it a name.'; if (n.length > 255) return 'This name is too long.'; if (!NAME.test(n)) return 'Use letters, numbers, dashes, and dots for groups.';
    const twin = l.find((s) => s.id === setId)?.tokens.get(n); if (twin && twin.id !== id) return `This set has a “${n}” already.`; const was = l.find((s) => s.id === setId)?.tokens; if (id && [...(was?.values() ?? [])].some((t) => t.id === id && t.name === n)) return null;
    for (const s of l) for (const [other, t] of s.tokens) { if (t.id === id) continue; if (other.startsWith(n + '.')) return `“${n}” is a group already.`; if (n.startsWith(other + '.')) return `“${other}” is a token, so nothing can be inside it.`; }
    return null;
  }
  /** Looks at what is being typed: {name, value: what is wrong or null, shown, color}. */
  function check(setId, id, { name, type, value }) {
    const said = nameError(setId, id, name), n = NAME.test(cleanName(name)) ? cleanName(name) : 'x-nx-new'; if (empty(type, value)) return { name: said, value: 'Enter a value.', shown: '', color: null };
    if (references(value).has(n)) return { name: said, value: 'A token cannot refer to itself.', shown: '', color: null };
    if (type === 'shadow' && Array.isArray(value)) for (const k of ['blur', 'spread']) if (value.some((s) => parseFloat(s[k]) < 0)) return { name: said, value: `The ${k} cannot be less than 0.`, shown: '', color: null };
    try { const t = make({ name: n, type, value }), r = apart([{ name: n, type, value: plain(get(t, 'value')), _: t }], setId).get(n); return { name: said, value: r.error, shown: r.shown, color: r.color }; } catch (e) { say(e); return { name: said, value: odd(type), shown: '', color: null }; }
  }
  /** A step that adds a set called "Global", for the first token of a file. */
  function firstSet() { const s = find(LIB + 'make_token_set', 1)(map({ id: newId(), name: 'Global' })), id = String(T('get_id', s)); return { id, steps: [[[setChange(id, asMapOfSet(s))], [setChange(id, null)]], statusStep(themes().filter((t) => t.on).map((t) => t.id), [...sets().filter((x) => x.on).map((x) => x.id), id])] }; }
  const asMapOfSet = (s) => map({ id: T('get_id', s), name: T('get_name', s), description: '', tokens: T('get_tokens_', s) });
  /** Makes a token {name, type, value, note} in a set, or in a first set when there is none. Resolves with {id, set}. */
  async function makeToken(setId, o) { if (!editable()) return null; const first = setId ? null : firstSet(), t = make({ ...o, name: cleanName(o.name) }), id = String(get(t, 'id')); setId ??= first.id; await commit([...(first?.steps ?? []), tokenStep(setId, id, asMap(t), null)]); return { id, set: setId }; }
  /** Other tokens with the same name as this one: in how many sets. */
  const twins = (setId, name) => all().sets.filter((s) => s.id !== setId && s.tokens.has(name)).length;
  /** The same value with every {from} in it as {to}. */
  const pointed = (v, from, to) => (typeof v === 'string' ? v.replace(/\{([^}]*)\}/g, (ref, n) => (n.trim() === from ? `{${to}}` : ref)) : v == null || typeof v !== 'object' ? v : core('map_QMARK_', v) ? list(core('keys', v)).reduce((m, k) => core('assoc', m, k, pointed(core('get', v, k), from, to)), v) : core('vector_QMARK_', v) ? vec(list(v).map((x) => pointed(x, from, to))) : v);
  /**
   * Changes a token: {name, type, value, note}, what is left out stays. With another name, the layers and tokens that use it follow, unless another set still has the old one;
   * `everywhere` changes the name in those sets too.
   */
  function changeToken(setId, id, o, everywhere = true) {
    const s = all().byId.get(setId), t = [...(s?.tokens.values() ?? [])].find((x) => x.id === id); if (!t || !editable()) return Promise.resolve(false); const name = o.name == null ? t.name : cleanName(o.name), from = t.name, moved = name !== from;
    const next = new Map(), put = (set, tok, fn) => { const k = tok.id + set; next.set(k, { set, id: tok.id, was: tok._, now: fn(next.get(k)?.now ?? tok._) }); }; // several changes of one token are one
    put(setId, t, (m) => patch(m, { name, type: o.type ? kw(o.type) : undefined, value: o.value === undefined ? undefined : made(o.type ?? t.type, o.value), description: o.note })); if (moved && everywhere) for (const x of all().sets) if (x.id !== setId && x.tokens.has(from) && !x.tokens.has(name)) put(x.id, x.tokens.get(from), (m) => patch(m, { name }));
    const left = moved && all().sets.some((x) => x.tokens.has(from) && !next.has(x.tokens.get(from).id + x.id)), follow = moved && !left; if (follow) for (const x of all().sets) for (const y of x.tokens.values()) if (references(y.value).has(from)) put(x.id, y, (m) => patch(m, { value: pointed(get(m, 'value'), from, name) }));
    const only = !moved && (o.value === undefined || core('_EQ_', made(o.type ?? t.type, o.value), get(t._, 'value'))) && (!o.type || o.type === t.type); if (only && (o.note ?? t.note) === t.note) return Promise.resolve(true);
    return commit([...[...next.values()].map((x) => tokenStep(x.set, x.id, asMap(x.now), asMap(x.was))), ...(follow ? renamed(from, name) : [])], !only);
  }
  /** The layers and pages that use a token, with its new name. The only thing here that looks through all layers of the file. */
  function renamed(from, to) {
    const steps = [], d = dataOf(now()); for (const pid of list(get(d, 'pages'))) {
      const p = get(d, 'pages-index', pid); if (get(p, 'background-token') === from) steps.push([[{ type: 'mod-page', id: pid, 'background-token': to }], [{ type: 'mod-page', id: pid, 'background-token': from }]]);
      for (const s of list(core('vals', get(p, 'objects')))) { const was = get(s, 'applied-tokens'); if (!was || !core('count', was)) continue; const keys = list(core('keys', was)).filter((k) => core('get', was, k) === from); if (!keys.length) continue; const op = (val) => ({ type: 'mod-obj', 'page-id': pid, id: get(s, 'id'), operations: vec([map({ type: kw('set'), attr: kw('applied-tokens'), val, 'ignore-touched': true })]) }); steps.push([[op(keys.reduce((m, k) => core('assoc', m, k, to), was))], [op(was)]]); }
    }
    return steps;
  }
  /** Deletes tokens; the layers that use them keep how they look. */
  function removeTokens(setId, ids) { const s = all().byId.get(setId), gone = [...(s?.tokens.values() ?? [])].filter((t) => ids.includes(t.id)); if (!gone.length || !editable()) return Promise.resolve(false); return commit([[gone.map((t) => ({ type: 'set-token', 'set-id': uuid(setId), 'token-id': uuid(t.id), attrs: null })), [setChange(setId, setAttrs(s))]]]); } // the whole set comes back, so that they stand where they stood
  const free = (name, taken) => { for (let i = 1; ; i++) { const n = name + (i > 1 ? '-' + i : ''); if (!taken(n)) return n; } };
  /** A second one beside it, called "…-copy". Resolves with its id. */
  async function copyToken(setId, id) { const s = all().byId.get(setId), t = [...(s?.tokens.values() ?? [])].find((x) => x.id === id); if (!t || !editable()) return null; const n = newId(); await commit([tokenStep(setId, String(n), patch(asMap(t._), { id: n, name: free(t.name + '-copy', (x) => nameError(setId, null, x)), 'modified-at': null }), null)]); return String(n); }

  // ---- Sets -------------------------------------------------------------------------------------------------------------------
  /** 'Brand/ Dark ' → 'Brand/Dark': a slash makes a group. */
  const cleanSet = (n) => String(n ?? '').split('/').map((p) => p.trim()).filter(Boolean).join('/');
  const setError = (id, name) => { const n = cleanSet(name); return !n ? 'Give it a name.' : n.length > 255 ? 'This name is too long.' : sets().some((s) => s.name === n && s.id !== id) ? `There is a set called “${n}” already.` : null; };
  /** On at once, unless themes say which sets are on. Resolves with its id. */
  async function makeSet(name) { if (!editable() || setError(null, name)) return null; const s = find(LIB + 'make_token_set', 1)(map({ id: newId(), name: cleanSet(name) })), id = String(T('get_id', s)), byTheme = themes().some((t) => t.on); await commit([[[setChange(id, asMapOfSet(s))], [setChange(id, null)]], ...(byTheme ? [] : [statusStep([], [...sets().filter((x) => x.on).map((x) => x.id), id])])], false); return id; }
  function renameSet(id, name) { const s = all().byId.get(id), n = cleanSet(name); if (!s || !editable() || setError(id, name)) return Promise.resolve(false); return n === s.name ? Promise.resolve(true) : commit([[[setChange(id, setAttrs(s, { name: n }))], [setChange(id, setAttrs(s))]]], false); }
  /** `path` is the way to a group of sets, `name` the new name of its last part. */
  function renameGroup(path, name) { const n = String(name).replace(/\//g, ' ').trim(), to = [...path.slice(0, -1), n], taken = sets().some((s) => s.path.slice(0, to.length).join('/') === to.join('/')); if (!n || !editable() || taken) return Promise.resolve(false); return commit([[[{ type: 'rename-token-set-group', 'set-group-path': vec(path), 'set-group-fname': n }], [{ type: 'rename-token-set-group', 'set-group-path': vec(to), 'set-group-fname': path.at(-1) }]]], false); }
  /** A set with the same tokens, off at first. Resolves with its id. */
  async function copySet(id) {
    const s = all().byId.get(id); if (!s || !editable()) return null; const name = [...s.path, free(s.label + ' copy', (n) => sets().some((x) => x.name === [...s.path, n].join('/')))].join('/'), fresh = find(LIB + 'make_token_set', 1)(map({ id: newId(), name })), to = String(T('get_id', fresh));
    const copies = [...s.tokens.values()].reduce((m, t) => core('assoc', m, t.name, make({ ...t, id: null })), T('get_tokens_', fresh)); await commit([[[setChange(to, map({ id: uuid(to), name, description: s.note, tokens: copies }))], [setChange(to, null)]]], false); return to;
  }
  // The order in the file: sets and groups stand beside each other, so what a set is put before can be a group.
  const level = (path) => { let m = T('get_set_tree', all().lib); for (const p of path) m = core('get', m, 'G-' + p); return m ? list(core('keys', m)) : []; }, spot = (path, key) => (key ? { 'before-path': vec([...path, key.slice(2)]), 'before-group': key[0] === 'G' } : { 'before-path': null, 'before-group': null });
  const moveStep = (path, label, group, before) => { const l = level(path), me = (group ? 'G-' : 'S-') + label, i = l.indexOf(me), full = vec([...path, label]), type = group ? 'move-token-set-group' : 'move-token-set', go = (k) => ({ type, 'from-path': full, 'to-path': full, ...spot(path, k) }); return i < 0 ? null : [[go(before)], [go(l[i + 1] ?? null)]]; };
  /** Moves a set, or a group of them, one place up (-1) or down (1) among those beside it. `can`: only tell whether that is possible. */
  function step(path, label, group, by, can) { if (!all().lib) return false; const l = level(path), i = l.indexOf((group ? 'G-' : 'S-') + label); if (i < 0 || i + by < 0 || i + by >= l.length) return false; return can ? true : editable() && commit([moveStep(path, label, group, by < 0 ? l[i - 1] : l[i + 2] ?? null)]); }
  /** Deletes sets. The layers that use their tokens keep how they look; undo brings back the order and the themes as well. */
  function removeSets(ids) {
    const gone = all().sets.filter((s) => ids.includes(s.id)); if (!gone.length || !editable()) return Promise.resolve(false); const names = new Set(gone.map((s) => s.name)), had = rawThemes().filter((t) => list(get(t, 'sets')).some((n) => names.has(n)));
    const place = (path, label, group) => { const l = level(path), next = l[l.indexOf((group ? 'G-' : 'S-') + label) + 1], full = vec([...path, label]); return next ? [{ type: group ? 'move-token-set-group' : 'move-token-set', 'from-path': full, 'to-path': full, ...spot(path, next) }] : []; };
    const back = [...gone].reverse().flatMap((s) => [setChange(s.id, setAttrs(s)), ...place(s.path, s.label, false), ...s.path.map((g, i) => [s.path.slice(0, i), g]).reverse().flatMap(([path, g]) => place(path, g, true))]);
    return commit([[gone.map((s) => setChange(s.id, null)), [...back, ...had.map((t) => themeChange(String(get(t, 'id')), asMap(t)))]], statusStep(themes().filter((t) => t.on).map((t) => t.id), sets().filter((s) => s.on && !ids.includes(s.id)).map((s) => s.id))]);
  }
  /** Puts sets on or off by hand. No theme is on after that: it would say something else. */
  function switchSets(ids, yes) { const on = new Set(sets().filter((s) => s.on).map((s) => s.id)); for (const id of ids) yes ? on.add(id) : on.delete(id); return Engine.canEdit() ? commit([statusStep([], sets().filter((s) => on.has(s.id)).map((s) => s.id))]) : Promise.resolve(false); }

  // ---- Themes ------------------------------------------------------------------------------------------------------------------
  /** Puts a theme on, and the others of its group off. With `yes` false: only the sets of the themes that are left stay on, or all as they are when it was the last. */
  function switchTheme(id, yes = true) {
    const l = themes(), t = l.find((x) => x.id === id); if (!t || !Engine.canEdit() || t.on === yes) return Promise.resolve(false); const on = yes ? [...l.filter((x) => x.on && x.group !== t.group), t] : l.filter((x) => x.on && x.id !== id);
    return commit([statusStep(on.map((x) => x.id), on.length ? setsOf(on) : sets().filter((s) => s.on).map((s) => s.id))]);
  }
  const themeError = (id, { name, group = '' }) => (!String(name ?? '').trim() ? 'Give it a name.' : themes().some((t) => t.id !== id && t.group === group.trim() && t.name === name.trim()) ? 'There is a theme with this name already.' : null);
  const themeMap = (id, o, was) => patch(was ?? map({ id: uuid(id), 'is-source': false, 'external-id': id }), { name: o.name?.trim(), group: o.group == null ? (was ? undefined : '') : o.group.trim(), description: o.note ?? (was ? undefined : ''), sets: o.sets ? setOf(o.sets) : was ? undefined : setOf([]) });
  /** {name, group, sets: names, note}. It is put on at once. Resolves with its id. */
  async function makeTheme(o) { if (!editable() || themeError(null, o)) return null; const id = String(newId()), on = [...themes().filter((t) => t.on && t.group !== (o.group ?? '').trim()), { id, sets: o.sets ?? [] }]; await commit([[[themeChange(id, themeMap(id, o))], [themeChange(id, null)]], statusStep(on.map((t) => t.id), setsOf(on))]); return id; }
  function changeTheme(id, o) {
    const l = themes(), t = l.find((x) => x.id === id), was = rawThemes().find((x) => String(get(x, 'id')) === id); if (!t || !editable() || themeError(id, { name: o.name ?? t.name, group: o.group ?? t.group })) return Promise.resolve(false);
    const next = { ...t, ...o, group: (o.group ?? t.group).trim() }, on = l.filter((x) => x.on && (x.id === id || !t.on || x.group !== next.group)).map((x) => (x.id === id ? next : x)); return commit([[[themeChange(id, themeMap(id, o, asMap(was)))], [themeChange(id, asMap(was))]], ...(t.on ? [statusStep(on.map((x) => x.id), setsOf(on))] : [])], t.on);
  }
  const copyTheme = async (id) => { const t = themes().find((x) => x.id === id); if (!t || !editable()) return null; const to = String(newId()), name = free(t.name + ' copy', (n) => themeError(null, { name: n, group: t.group })); await commit([[[themeChange(to, themeMap(to, { ...t, name }))], [themeChange(to, null)]]], false); return to; };
  /** The sets it had on stay on. */
  function removeTheme(id) { const t = themes().find((x) => x.id === id), was = rawThemes().find((x) => String(get(x, 'id')) === id); if (!t || !editable()) return Promise.resolve(false); const on = themes().filter((x) => x.on && x.id !== id); return commit([[[themeChange(id, null)], [themeChange(id, asMap(was))]], ...(t.on ? [statusStep(on.map((x) => x.id), on.length ? setsOf(on) : sets().filter((s) => s.on).map((s) => s.id))] : [])], t.on); }

  // ---- Tokens of a library, and files --------------------------------------------------------------------------------------------
  /** The connected libraries that have tokens: [{id, name, on}]. `on`: this file uses those instead of its own. */
  function sources() { const from = String(sourceOf(now()) ?? ''), id = own(); return list(core('vals', S('files') ?? map({}))).filter((f) => String(get(f, 'library-of') ?? '') === id && String(get(f, 'id')) !== id && (get(f, 'data', 'tokens-lib') && (String(get(f, 'id')) === from || list(T('get_sets', get(f, 'data', 'tokens-lib'))).some((s) => core('count', T('get_tokens_', s)))))).map((f) => ({ id: String(get(f, 'id')), name: get(f, 'name') ?? '', on: String(get(f, 'id')) === from })); }
  /** Uses the tokens of a library, or those of this file again (null). */
  const useSource = (id) => (Engine.canEdit() ? held(() => emit(event('tokens$library_edit$set_tokens_source', id ? uuid(id) : null))) : Promise.resolve(false));

  // The file is the JSON of the Design Tokens Community Group, as the engine, Tokens Studio and others write it.
  const FORMAT = { 'border-radius': 'borderRadius', color: 'color', dimensions: 'dimension', 'font-family': 'fontFamilies', 'font-size': 'fontSizes', 'font-weight': 'fontWeights', 'letter-spacing': 'letterSpacing', number: 'number', opacity: 'opacity', rotation: 'rotation', shadow: 'shadow', sizing: 'sizing', spacing: 'spacing', 'stroke-width': 'borderWidth', 'text-case': 'textCase', 'text-decoration': 'textDecoration', typography: 'typography', boolean: 'boolean', string: 'string', other: 'other' };
  const BACK = { ...Object.fromEntries(Object.entries(FORMAT).map(([a, b]) => [b, a])), dimensions: 'dimensions', fontWeight: 'font-weight', fontSize: 'font-size', fontFamily: 'font-family', boxShadow: 'shadow', strokeWidth: 'stroke-width', radius: 'border-radius' }, PARTS = { ...BACK, lineHeights: 'line-height', lineHeight: 'line-height' }, LETTERS = ['font-family', 'font-size', 'font-weight', 'line-height', 'letter-spacing', 'text-case', 'text-decoration'];
  const LIGHT = { offsetX: 'offset-x', x: 'offset-x', offsetY: 'offset-y', y: 'offset-y', blur: 'blur', spread: 'spread', color: 'color' };
  const outward = (type, v) => (type === 'typography' && v && typeof v === 'object' ? Object.fromEntries(Object.entries(v).map(([k, x]) => [k === 'line-height' ? 'lineHeights' : FORMAT[k] ?? k, x])) : type === 'shadow' && Array.isArray(v) ? v.map((s) => ({ offsetX: s['offset-x'], offsetY: s['offset-y'], blur: s.blur, spread: s.spread, color: s.color, inset: !!s.inset })) : v);
  /** All tokens, sets and themes as the text of a file. */
  function write() {
    const out = {}, l = themes(); for (const s of all().sets) { const top = (out[s.name] = {}); for (const t of s.tokens.values()) { const way = t.name.split('.'), last = way.pop(); let group = top; for (const p of way) group = group[p] ??= {}; group[last] = { $value: outward(t.type, t.value), $type: FORMAT[t.type] ?? t.type, $description: t.note }; } }
    out.$themes = l.map((t) => ({ id: t.id, name: t.name, group: t.group, description: t.note, isSource: false, selectedTokenSets: Object.fromEntries(t.sets.map((n) => [n, 'enabled'])) }));
    out.$metadata = { tokenSetOrder: sets().map((s) => s.name), activeThemes: l.filter((t) => t.on).map((t) => (t.group ? `${t.group}/${t.name}` : t.name)), activeSets: sets().filter((s) => s.on).map((s) => s.name) }; return JSON.stringify(out, null, 2);
  }
  /** A value from a file as ours: also colours and lengths written as objects. */
  function inward(type, v) {
    if (v && typeof v === 'object' && !Array.isArray(v)) { if ('value' in v && 'unit' in v) return `${v.value}${v.unit}`; if (v.colorSpace || v.components || v.hex) { const a = v.alpha ?? 1, base = v.hex ?? '#' + (v.components ?? [0, 0, 0]).map((n) => Math.round(Math.min(1, Math.max(0, +n || 0)) * 255).toString(16).padStart(2, '0')).join(''); return a < 1 ? base + Math.round(a * 255).toString(16).padStart(2, '0') : base; } }
    if (type === 'typography' && v && typeof v === 'object') return Object.fromEntries(Object.entries(v).map(([k, x]) => [PARTS[k] ?? k, inward(PARTS[k], x)]).filter(([k]) => LETTERS.includes(k)));
    if (type === 'shadow' && v && typeof v === 'object') return [].concat(v).map((s) => (s && typeof s === 'object' ? { ...Object.fromEntries(Object.entries(s).filter(([k]) => LIGHT[k]).map(([k, x]) => [LIGHT[k], inward(k === 'color' ? 'color' : null, x)])), inset: s.inset === true || s.inset === 'true' || s.type === 'innerShadow' } : {}));
    return Array.isArray(v) ? v.map(String) : v;
  }
  /**
   * Reads a file: {sets: [{name, tokens}], themes, on: {themes, sets} | null, count, left: tokens it cannot take}. Throws with plain words when it is no such file.
   * `name` is that of the file, for a file that holds one set only.
   */
  function parse(text, name) {
    let json; try { json = JSON.parse(text); } catch { throw new Error('This file is not JSON.'); } const isMap = (v) => !!v && typeof v === 'object' && !Array.isArray(v); if (!isMap(json)) throw new Error('There are no tokens in this file.'); let left = 0;
    const flat = (node, way, type, out) => { for (const [k, v] of Object.entries(node)) { if (!isMap(v) || k[0] === '$') continue; const legacy = !('$value' in v) && 'value' in v && ('type' in v || !isMap(v.value)), kind = v.$type ?? (legacy ? v.type : null) ?? type, path = [...way, k]; if (!('$value' in v) && !legacy) { flat(v, path, v.$type ?? type, out); continue; }
      const full = path.join('.').replace(/\s+/g, '-'), t = BACK[kind], value = t && inward(t, legacy ? v.value : v.$value); if (!t || !NAME.test(full) || value == null || out.some((x) => x.name === full)) { left++; continue; } out.push({ name: full, type: t, value, note: String((legacy ? v.description : v.$description) ?? '') }); } return out; };
    const many = '$metadata' in json || '$themes' in json, order = json.$metadata?.tokenSetOrder ?? [], names = many ? [...new Set([...order.filter((n) => isMap(json[n])), ...Object.keys(json).filter((k) => k[0] !== '$' && isMap(json[k]))])] : null;
    const found = many ? names.map((n) => ({ name: cleanSet(n), tokens: flat(json[n], [], null, []) })) : [{ name: cleanSet(String(name ?? '').replace(/\.json$/i, '')) || 'Global', tokens: flat(json, [], null, []) }], count = found.reduce((n, s) => n + s.tokens.length, 0), known = new Set(found.map((s) => s.name));
    const l = (Array.isArray(json.$themes) ? json.$themes : []).filter((t) => t?.name).map((t) => ({ name: String(t.name), group: String(t.group ?? ''), note: String(t.description ?? ''), sets: Object.entries(t.selectedTokenSets ?? {}).filter(([, v]) => v !== 'disabled').map(([n]) => cleanSet(n)).filter((n) => known.has(n)) })); if (!count) throw new Error('There are no tokens in this file.');
    const m = json.$metadata; return { sets: found, themes: l, on: m && (m.activeSets || m.activeThemes) ? { themes: (m.activeThemes ?? []).map(String), sets: (m.activeSets ?? []).map(cleanSet) } : null, count, left };
  }
  /** Takes in what `parse` read. A set or theme that is there already is replaced by the one with the same name, everything else stays. One step of undo. */
  function take(found) {
    if (!editable()) return Promise.resolve(false); const steps = [], had = new Map(all().sets.map((s) => [s.name, s])), ids = new Map([...had].map(([n, s]) => [n, s.id])), bare = T('get_tokens_', find(LIB + 'make_token_set', 1)(map({ name: 'x' }))), l = themes(), fresh = !had.size;
    for (const s of found.sets) { const was = had.get(s.name), id = was?.id ?? String(newId()); ids.set(s.name, id); const read = s.tokens.reduce((m, t) => { try { return core('assoc', m, t.name, make({ ...t, id: was?.tokens.get(t.name)?.id })); } catch (e) { say(e); return m; } }, bare); steps.push([[setChange(id, map({ id: uuid(id), name: s.name, description: was?.note ?? '', tokens: read }))], [setChange(id, was ? setAttrs(was) : null)]]); }
    const after = new Map(l.map((t) => [`${t.group}/${t.name}`, t])); for (const t of found.themes) { const key = `${t.group}/${t.name}`, was = after.get(key), old = was && rawThemes().find((x) => String(get(x, 'id')) === was.id), id = was?.id ?? String(newId()); after.set(key, { ...t, id, on: !!was?.on }); steps.push([[themeChange(id, themeMap(id, t, old && asMap(old)))], [themeChange(id, old ? asMap(old) : null)]]); }
    const themesNow = [...after.values()], named = fresh && found.on ? themesNow.filter((t) => found.on.themes.includes(t.group ? `${t.group}/${t.name}` : t.name)) : themesNow.filter((t) => t.on), byName = (names) => [...new Set(names)].map((n) => ids.get(n)).filter(Boolean);
    const on = named.length ? byName(named.flatMap((t) => t.sets)) : fresh && found.on ? byName(found.on.sets) : [...sets().filter((s) => s.on).map((s) => s.id), ...found.sets.filter((s) => !had.has(s.name)).map((s) => ids.get(s.name))]; steps.push(statusStep(named.map((t) => t.id), on)); return commit(steps);
  }

  const writes = Object.fromEntries(Object.entries({ makeToken, changeToken, removeTokens, copyToken, makeSet, renameSet, renameGroup, copySet, removeSets, switchSets, makeTheme, changeTheme, copyTheme, removeTheme, switchTheme, take }).map(([name, fn]) => [name, inTurn(fn)])), steps = inTurn(step);
  Engine.tokens = { PLACES, USUAL, has, editable, sets, themes, tokens, effective, references, fitting, places, at, apply, takeOff, cleanName, cleanSet, check, twins, setError, themeError, sources, useSource, write, parse, shown, oneStep, ...writes, step: (path, label, group, by, can) => (can ? step : steps)(path, label, group, by, can) };

  // ---- Guides --------------------------------------------------------------------------------------------------------------------
  // The page keeps them. One that belongs to a frame moves with it. The engine draws them only among its own panels, so ours are drawn by rulers.js.
  slice('guides', (s) => get(pageOf(s), 'guides'));
  let guidesFrom = null, guideList = []; const rawGuides = () => get(pageOf(now()), 'guides');
  /** The guides of this page: {id, axis: 'x' (stands upright) | 'y' (lies flat), at: where, in the numbers of the page, frame: id | null, color | null}. */
  const guides = () => { const m = rawGuides(); if (m !== guidesFrom) { guidesFrom = m; guideList = m ? list(core('vals', m)).map((g) => ({ id: String(get(g, 'id')), axis: word(get(g, 'axis')), at: get(g, 'position'), frame: get(g, 'frame-id') ? String(get(g, 'frame-id')) : null, color: get(g, 'color') })) : []; } return guideList; };
  /** Makes a guide {axis, at, frame}, or changes the one with this `id`. Returns the id. */
  function put({ id, axis, at: where, frame = null }) { if (!Engine.canEdit()) return null; const was = id && get(rawGuides(), uuid(id)), g = patch(was || map({ id: id ? uuid(id) : newId() }), { axis: kw(axis), position: where, 'frame-id': frame ? uuid(frame) : null }); return emit(event('guides$update_guides', g)) ? String(get(g, 'id')) : null; }
  const remove = (id) => { const g = get(rawGuides(), uuid(id)); return !!g && Engine.canEdit() && emit(event('guides$remove_guide', g)); };
  /** Removes all of this page, as one step of undo. */
  const clear = () => Engine.canEdit() && Engine.together(() => guides().map((g) => g.id).forEach(remove)) !== false;
  /** The frame a guide dropped at a point of the page belongs to: one that lies on the page itself and is not turned. */
  function frameAt(p) { for (const id of Engine.children()) { const s = raw(id); if (word(get(s, 'type')) !== 'frame' || get(s, 'hidden') || (get(s, 'rotation') ?? 0) % 360) continue; const b = get(s, 'selrect'); if (p.x >= get(b, 'x1') && p.x <= get(b, 'x2') && p.y >= get(b, 'y1') && p.y <= get(b, 'y2')) return id; } return null; }
  /** A frame that has guides, where it is now, also while it is dragged: {x, y, w, h, dx, dy: how far it is from where the guides think it is}. Null when it is gone or hidden. */
  function place(id) { const s = raw(id), was = s && !get(s, 'hidden') && get(s, 'selrect'), b = was && get(current(id), 'selrect'), n = (k) => get(b, k); return b ? { x: n('x'), y: n('y'), w: n('width'), h: n('height'), dx: n('x') - get(was, 'x'), dy: n('y') - get(was, 'y') } : null; }
  Engine.guides = { list: guides, put, remove, clear, frameAt, place };

  // ---- The room of a layer --------------------------------------------------------------------------------------------------------
  let liveFrom = null, liveMap = null; const live = () => { const m = deref(find(LIVE, 0)); if (m !== liveFrom) { liveFrom = m; liveMap = m ? new Map(list(m).map((e) => [String(core('nth', e, 0)), core('nth', e, 1)])) : null; } return liveMap; }; // where layers are while they are dragged
  const current = (id, m = live()) => { const s = raw(id), turn = s && m?.get(id); return turn ? find(MOVED, 2)(s, turn) : s; };
  /**
   * From 0 to 1 across a layer to points of the page and back, turned and mirrored as the layer is: {out([u, v]) → {x, y}, in({x, y}) → [u, v], w, h}. Gradients are
   * measured this way. Null when the layer is gone. For a radial gradient `wide(from, to, width)` is the point of the page its other radius ends at, and `width(from, to, p)`
   * is the width that brings it to a point. The engine draws with two kinds of code, and these do not agree on what the width of a turned gradient means.
   */
  Engine.space = (id) => {
    const s = current(id), b = s && get(s, 'selrect'); if (!b) return null; const x = get(b, 'x'), y = get(b, 'y'), w = get(b, 'width') || 0.01, h = get(b, 'height') || 0.01, t = get(s, 'transform'), [m11, m12, m21, m22, dx, dy] = ['a', 'b', 'c', 'd', 'e', 'f'].map((k, i) => (t && get(t, k)) ?? [1, 0, 0, 1, 0, 0][i]), cx = x + w / 2, cy = y + h / 2, det = m11 * m22 - m12 * m21 || 1;
    const out = ([u, v]) => { const px = w * (u - 0.5), py = h * (v - 0.5); return { x: m11 * px + m21 * py + dx + cx, y: m12 * px + m22 * py + dy + cy }; }, into = (p) => { const px = p.x - cx - dx, py = p.y - cy - dy; return [(m22 * px - m21 * py) / det / w + 0.5, (m11 * py - m12 * px) / det / h + 0.5]; };
    /** From the start to where the other radius ends with a width of 1, from 0 to 1 across the layer. */
    const bend = find(FEATURE, 2)(now(), 'render-wasm/v1') ? (w / h) ** 2 : 1, side = ([u, v], [a, b]) => [b - v, (u - a) * bend];
    return { w, h, out, in: into, wide: (from, to, width) => { const [x, y] = side(from, to); return out([from[0] + x * width, from[1] + y * width]); }, width: (from, to, p) => { const [x, y] = side(from, to), [u, v] = into(p), sx = x * w, sy = y * h, long = sx * sx + sy * sy; return long ? Math.abs((u - from[0]) * w * sx + (v - from[1]) * h * sy) / long : 1; } };
  };
  let extentOf = [], extent = null;
  /** Where the chosen layers are, with all corners of turned ones: {x1, y1, x2, y2} on the page, also during a drag. Null without a choice. */
  Engine.extent = () => {
    const m = live(), from = [S('workspace-local', 'selected'), objects()]; if (!m && from.every((v, i) => v === extentOf[i])) return extent; let r = null;
    for (const id of Engine.selection()) for (const p of list(get(current(id, m), 'points'))) { const x = get(p, 'x'), y = get(p, 'y'); r = r ? { x1: Math.min(r.x1, x), y1: Math.min(r.y1, y), x2: Math.max(r.x2, x), y2: Math.max(r.y2, y) } : { x1: x, y1: y, x2: x, y2: y }; }
    extentOf = m ? [] : from; return (extent = r);
  };
}
