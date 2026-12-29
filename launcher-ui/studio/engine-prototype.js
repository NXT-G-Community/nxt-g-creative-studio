// Connections between frames, flows, and what Inspect reads: `Engine.flow` and `Engine.code`.
{
  const { get, S, kw, event, emit, find, core, map, list, word, vec, uuid, patch, now, raw, objects, pageOf, change, slice, needs, say, DW } = Engine._, { MIXED, ROOT } = Engine;
  const FLOW = 'interactions$', KIND = '$app$common$types$shape$interactions$', POINT = '$app$common$geom$point$point', CODE = '$app$util$code_gen$', BYTES = '$app$main$data$exports$wasm$export_bytes', LETTERS = '$app$common$types$text$content__GT_text', FEATURE = '$app$main$features$active_feature_QMARK_';
  needs(...['add_flow', 'remove_flow', 'update_flow', 'new_flow_event'].map((n) => DW + FLOW + n), KIND + 'default_interaction', KIND + 'normalize_url', POINT, CODE + 'generate_style_code', CODE + 'generate_formatted_markup_code', BYTES, LETTERS, FEATURE);
  slice('flows', (s) => get(pageOf(s), 'flows'));
  const isFrame = (s) => word(get(s, 'type')) === 'frame', frameOf = (s) => String(get(s, 'frame-id') ?? ROOT), turned = (o) => Object.fromEntries(Object.entries(o).map(([a, b]) => [b, a]));

  // ---- One connection in plain words ---------------------------------------------------------------------------------
  // {trigger, delay (ms), action, to: a frame | null, url, keepScroll, position: 'center' | 'top-left' | … | 'manual', x, y (for 'manual'),
  //  relative: null (the screen) | 'self' | a layer, closeOutside, background, animation: null | {type, direction, easing, duration (ms)}}
  const TRIGGER = { click: 'click', press: 'mouse-press', hover: 'mouse-over', enter: 'mouse-enter', leave: 'mouse-leave', delay: 'after-delay' }, TRIGGERED = turned(TRIGGER);
  const ACTION = { navigate: 'navigate', overlay: 'open-overlay', toggle: 'toggle-overlay', close: 'close-overlay', back: 'prev-screen', link: 'open-url' }, ACTED = turned(ACTION);
  // The engine knows one 'slide', which goes in or out, and may take the other screen along a little. Those are four animations.
  const SLIDE = { 'move-in': ['in', false], 'move-out': ['out', false], 'slide-in': ['in', true], 'slide-out': ['out', true] };
  const OVER = ['overlay', 'toggle'], GOES = ['navigate', ...OVER, 'close']; // the actions that show something above the screen, and those that have a destination
  function read(i, id) {
    const a = get(i, 'animation'), type = word(get(a, 'animation-type')), by = get(i, 'position-relative-to'), to = get(i, 'destination'), at = get(i, 'overlay-position'), out = word(get(a, 'way')) === 'out', along = !!get(a, 'offset-effect');
    return { trigger: TRIGGERED[word(get(i, 'event-type'))] ?? 'click', delay: get(i, 'delay') ?? 600, action: ACTED[word(get(i, 'action-type'))] ?? 'navigate', to: to ? String(to) : null, url: get(i, 'url') ?? '', keepScroll: !!get(i, 'preserve-scroll'),
      position: word(get(i, 'overlay-pos-type')) ?? 'center', x: get(at, 'x') ?? 0, y: get(at, 'y') ?? 0, relative: !by ? null : String(by) === id ? 'self' : String(by), closeOutside: !!get(i, 'close-click-outside'), background: !!get(i, 'background-overlay'),
      animation: type ? { type: type === 'slide' ? Object.keys(SLIDE).find((k) => (SLIDE[k][0] === 'out') === out && SLIDE[k][1] === along) : type, direction: word(get(a, 'direction')), easing: word(get(a, 'easing')) ?? 'linear', duration: get(a, 'duration') ?? 300 } : null };
  }
  /** What two connections must have in common to be the same one. The engine keeps what an earlier action needed; that does not count. */
  const same = (r) => JSON.stringify([r.trigger, r.trigger === 'delay' && r.delay, r.action, GOES.includes(r.action) && [r.to, r.animation], r.action === 'navigate' && r.keepScroll, r.action === 'link' && r.url, OVER.includes(r.action) && [r.position, r.position === 'manual' ? [r.x, r.y] : r.relative, r.closeOutside, r.background]]);
  const whole = (n) => Math.max(0, Math.round(n) || 0), reachable = (id, to) => to !== id && to !== frameOf(raw(id)) && isFrame(raw(to));
  /** Where an overlay is put by hand at first: in the middle of the frame. */
  function middle(id, to) { const s = raw(id), size = (o, k) => get(o, 'selrect', k) ?? 0, frame = isFrame(s) ? s : raw(frameOf(s)), over = to ? raw(to) : null; return over ? { x: Math.round((size(frame, 'width') - size(over, 'width')) / 2), y: Math.round((size(frame, 'height') - size(over, 'height')) / 2) } : { x: 0, y: 0 }; }
  /** The connection `i` of layer `id` with new values. What does not go together is put right here, so that the panel need not know. */
  function put(i, v, id) {
    const was = read(i, id), n = { ...was, ...v }, o = {}, over = OVER.includes(n.action), first = over && !OVER.includes(was.action);
    if (n.action !== was.action && !over) n.trigger = { hover: 'enter', press: 'click' }[n.trigger] ?? n.trigger; // only an overlay goes away again
    if (n.trigger === 'delay' && !isFrame(raw(id))) n.trigger = was.trigger === 'delay' ? 'click' : was.trigger;
    if (n.to !== was.to && n.to && !reachable(id, n.to)) n.to = was.to;
    o['event-type'] = kw(TRIGGER[n.trigger]); o['action-type'] = kw(ACTION[n.action]); if (n.trigger === 'delay') o.delay = whole(n.delay);
    if (n.to !== was.to) o.destination = n.to ? uuid(n.to) : null; if (n.action === 'navigate') o['preserve-scroll'] = !!n.keepScroll; if (n.action === 'link') o.url = n.url;
    if (over) {
      const hand = n.position === 'manual', placed = v.x != null || v.y != null || (was.position === 'manual' && !first && n.to === was.to), at = !hand ? { x: 0, y: 0 } : placed ? n : middle(id, n.to); if (first && v.relative === undefined) n.relative = null;
      Object.assign(o, { 'overlay-pos-type': kw(n.position), 'overlay-position': find(POINT, 2)(at.x, at.y), 'position-relative-to': !n.relative ? null : uuid(n.relative === 'self' ? id : n.relative), 'close-click-outside': !!n.closeOutside, 'background-overlay': !!n.background });
    }
    if (v.animation) { const a = n.animation = { easing: 'ease-out', duration: 300, ...was.animation, ...v.animation }; a.direction ??= /out$/.test(a.type) ? 'right' : 'left'; } if (n.animation?.type === 'push' && n.action !== 'navigate') n.animation = null;
    if (n.animation !== was.animation) { const a = n.animation, slide = SLIDE[a?.type]; o.animation = a && map({ 'animation-type': kw(slide ? 'slide' : a.type), duration: whole(a.duration), easing: kw(a.easing), ...(a.type === 'dissolve' ? {} : { direction: kw(a.direction) }), ...(slide ? { way: kw(slide[0]), 'offset-effect': slide[1] } : {}) }); }
    return patch(i, o);
  }

  // ---- The connections of layers -----------------------------------------------------------------------------------------
  /** Only what is a frame or sits in one can start something. */
  const can = (id) => { const s = raw(id); return !!s && (isFrame(s) || frameOf(s) !== ROOT); };
  const own = (id) => list(get(raw(id), 'interactions'));
  /** The connections all of these layers have: `{all: [{…, at: [its place in every layer]}], more: some layers have others too}`. */
  function of(ids) {
    const each = ids.map((id) => own(id).map((i) => read(i, id))); if (each.length === 1) return { all: each[0].map((r, i) => ({ ...r, at: [i] })), more: false };
    const left = each.slice(1).map((l) => l.map(same)), all = [];
    (each[0] ?? []).forEach((r, i) => { const k = same(r), at = left.map((l) => l.indexOf(k)); if (at.includes(-1)) return; at.forEach((n, j) => { left[j][n] = null; }); all.push({ ...r, at: [i, ...at] }); });
    return { all, more: each.some((l) => l.length > all.length) };
  }
  /**
   * One act, one step of undo. A frame that is reached can be seen in the presentation from then on, and the first
   * connection of a screen starts a flow, just as when it is dragged on the canvas.
   */
  function write(ids, fn) {
    ids = ids.filter(can); if (!ids.length || !Engine.canEdit()) return false; const before = now(), page = get(before, 'current-page-id'), next = new Map(), screens = new Map(), reached = new Set();
    try {
      for (const id of ids) {
        const l = own(id), n = fn(l, id), goes = (all) => all.map((i) => read(i, id)).filter((r) => r.action === 'navigate' && r.to).map((r) => r.to), had = goes(l); next.set(id, vec(n));
        for (const to of goes(n)) if (!had.includes(to)) { reached.add(to); screens.set(Engine.parents(id).at(-1) ?? id, id); }
      }
      return Engine.together(() => {
        const flows = [...screens.values()].slice(0, 20).map((id) => event(FLOW + 'new_flow_event', before, page, uuid(id))), hidden = [...reached].filter((id) => get(raw(id), 'hide-in-viewer')); // it asks whether the screen is connected already, so it looks at how things were
        const ok = change(ids, (s) => patch(s, { interactions: next.get(String(get(s, 'id'))) })); if (hidden.length) change(hidden, (s) => patch(s, { 'hide-in-viewer': null })); emit(...flows); return ok;
      });
    } catch (e) { say(e); Engine._.tell('error', e); return false; }
  }
  /** Adds a connection to each layer: "On click, Navigate to" and nowhere yet, unless `v` says more. */
  const add = (ids, v = {}) => write(ids, (l, id) => [...l, put(find(KIND + 'default_interaction', 0), v, id)]);
  /** Changes one connection of `of(ids).all`; `at` is its `at`. */
  function set(ids, at, v) { const place = new Map(ids.map((id, i) => [id, at[i]])); return write(ids, (l, id) => l.map((i, n) => (n === place.get(id) ? put(i, v, id) : i))); }
  function remove(ids, at) { const place = new Map(ids.map((id, i) => [id, at[i]])); return write(ids, (l, id) => l.filter((_, n) => n !== place.get(id))); }
  let from = null, found = [];
  /** Every frame of the page: `{id, name, inside: the name of the frame around it | null}`, those of the page itself first. It walks, so it is asked only when a menu opens, and once for each state of the page. */
  function frames() {
    const o = objects(); if (o === from) return found; const top = [], deep = [];
    (function walk(s, inside) { for (const k of list(get(s, 'shapes')).reverse()) { const c = core('get', o, k); if (!c) continue; const frame = isFrame(c), name = get(c, 'name') ?? ''; if (frame) (inside == null ? top : deep).push({ id: String(k), name, inside }); if (get(c, 'shapes')) walk(c, frame ? name : inside); } })(raw(ROOT), null);
    from = o; return (found = [...top, ...deep]);
  }
  /** Where all of these layers can lead to. A layer never leads to itself or to the frame it sits in. */
  const targets = (ids) => { const not = new Set(ids.flatMap((id) => [id, frameOf(raw(id))])); return frames().filter((f) => !not.has(f.id)); };
  /** What is typed as an address, ready to be opened. Null when it is none. */
  const address = (text) => find(KIND + 'normalize_url', 1)(text) ?? null;
  /** Whether layers stay in their place while their frame scrolls. Null when they do not sit directly in a frame. */
  function fixed(ids) { const l = ids.map((id) => { const s = raw(id), f = frameOf(s); return !s || f === ROOT || String(get(s, 'parent-id')) !== f ? null : !!get(s, 'fixed-scroll'); }); return !l.length || l.includes(null) ? null : l.every((v) => v === l[0]) ? l[0] : MIXED; }
  const setFixed = (ids, yes) => Engine.canEdit() && change(ids, (s) => patch(s, { 'fixed-scroll': !!yes }));

  // ---- Flows: where a presentation starts ------------------------------------------------------------------------------------
  /** `[{id, name, frame, title: the name of that frame | null when it is gone}]`, by name. */
  function flows() {
    const m = get(pageOf(now()), 'flows');
    return (m ? list(core('keys', m)) : []).map((k) => { const f = core('get', m, k), frame = String(get(f, 'starting-frame') ?? ROOT), s = frame === ROOT ? null : raw(frame); return { id: String(k), name: get(f, 'name') ?? '', frame, title: s ? get(s, 'name') ?? '' : null }; }).sort((a, b) => a.name.localeCompare(b.name, undefined, { numeric: true }) || (a.id < b.id ? -1 : 1));
  }
  /** Lets a flow start at a frame. Without a name the engine finds one: "Flow 2". */
  const start = (frame, name = null) => Engine.canEdit() && isFrame(raw(frame)) && !flows().some((f) => f.frame === frame) && Engine.together(() => { if (get(raw(frame), 'hide-in-viewer')) change([frame], (s) => patch(s, { 'hide-in-viewer': null })); return emit(event(FLOW + 'add_flow', null, null, name, uuid(frame))); });
  const rename = (id, name) => Engine.canEdit() && !!name.trim() && emit(event(FLOW + 'update_flow', S('current-page-id'), uuid(id), (f) => core('assoc', f, kw('name'), name.trim())));
  const stop = (id) => Engine.canEdit() && emit(event(FLOW + 'remove_flow', null, uuid(id)));
  /** Opens the presentation at a frame. */
  const play = (frame) => Engine.show.open({ frame });
  Engine.flow = { flows, start, rename, stop, play, can, of, add, set, remove, targets, address, fixed, setFixed };

  // ---- What Inspect reads, besides Engine.shape() -------------------------------------------------------------------------------
  const asset = (kind, file, id) => { const a = file && id ? get(now(), 'files', file, 'data', kind, id) : null; return a ? [get(a, 'path'), get(a, 'name')].filter(Boolean).join(' / ') : null; };
  /** The name of the style a paint or a stroke of Engine.shape() follows, "Brand / Green", or null. */
  const colorStyle = (p) => (p?.library ? asset('colors', get(p._, 'fill-color-ref-file') ?? get(p._, 'stroke-color-ref-file'), uuid(p.library)) : null);
  /** The name of the text style of a whole text, or null. */
  function textStyle(id) { const s = raw(id), v = s && event('texts$current_text_values', map({ shape: s, attrs: vec([kw('typography-ref-id'), kw('typography-ref-file')]) })), one = (k) => { const x = get(v, k); return x && word(x) !== 'multiple' ? x : null; }; return asset('typographies', one('typography-ref-file'), one('typography-ref-id')); }
  /** The words of a text, one line for each paragraph. */
  const text = (id) => { const c = get(raw(id), 'content'); return c ? String(find(LETTERS, 1)(c) ?? '') : ''; };
  /** The rest of auto layout: `{margin: [top, right, bottom, left] | null, limits: {'min-width': 20}, columns: ['1fr', '80px'], rows}`. */
  function layout(id) {
    const s = raw(id), track = (t) => { const v = get(t, 'value') ?? 1; return { flex: v + 'fr', percent: v + '%', fixed: v + 'px' }[word(get(t, 'type'))] ?? 'auto'; }, inside = get(raw(String(get(s, 'parent-id') ?? ROOT)), 'layout'), limits = {};
    const margin = ['m1', 'm2', 'm3', 'm4'].map((k) => get(s, 'layout-item-margin', k) ?? 0); if (inside || get(s, 'layout')) for (const way of ['min', 'max']) for (const [k, n] of [['w', 'width'], ['h', 'height']]) { const v = get(s, `layout-item-${way}-${k}`); if (v != null) limits[`${way}-${n}`] = v; }
    return { margin: inside && margin.some((n) => n) ? margin : null, limits, columns: list(get(s, 'layout-grid-columns')).map(track), rows: list(get(s, 'layout-grid-rows')).map(track) };
  }
  /** How many layers there are in all of these, themselves too. It stops as soon as there are more than `most`. */
  function count(ids, most) { const o = objects(); let n = 0; (function walk(all) { for (const s of all) { if (n > most) return; if (s) { n++; const kids = get(s, 'shapes'); if (kids) walk(list(kids).map((k) => core('get', o, k))); } } })(outer(ids).map(raw)); return n; }
  /** Without the layers that sit in another one of these: they come with it. */
  const outer = (ids) => { const all = new Set(ids); return ids.filter((id) => raw(id) && !Engine.parents(id).some((p) => all.has(p))); };
  /**
   * The code of layers with everything in them: 'css', 'html' (its classes are those of the CSS) or 'svg'. `colors` is hex, rgb or hsl.
   * It walks through all of it and holds up the window meanwhile: ask count() first.
   */
  function make(kind, ids, colors = 'hex') {
    const o = objects(), top = outer(ids), markup = () => String(find(CODE + 'generate_formatted_markup_code', 3)(o, kind, vec(top.map(raw))));
    if (kind === 'css') return String(find(CODE + 'generate_style_code', 5)(o, 'css', vec([]), vec(top.flatMap((id) => [id, ...Engine.under(id)]).map(raw).filter(Boolean)), map({ 'with-prelude?': true, format: kw({ rgb: 'rgba', hsl: 'hsla' }[colors] ?? 'hex') }))).trim(); // no layer is called a root here: the engine gives those a width of 100% instead of their own
    if (kind === 'svg' && find(FEATURE, 2)(now(), 'render-wasm/v1')) return top.map((id) => new TextDecoder().decode(find(BYTES, 1)(map({ type: kw('svg'), 'object-id': uuid(id), scale: 1 }))).trim().replace(/></g, '>\n<')).join('\n\n'); // the one the canvas is drawn with; the other knows fewer effects
    return markup().trim();
  }
  Engine.code = { colorStyle, textStyle, text, layout, count, make };
}
