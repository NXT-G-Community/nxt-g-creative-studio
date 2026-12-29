// Libraries, components, variants, and the styles for colours and text: `Engine.library`.
//
// A library is a file whose components and styles other files use. The engine keeps the file on screen and every library
// connected to it whole in memory, so all reading here is immediate. What was read is kept until the data it came from
// is another object. Lists are plain values; a component, a colour and a text style each know their `file` and `id`.
{
  const { get, S, kw, event, emit, find, core, map, list, word, vec, setOf, uuid, patch, deref, now, raw, objects, fileOf, paint, unpaint, stroke, unstroke, change, slice, needs, started, say, DW, DATA } = Engine._;
  const ZERO = Engine.ROOT, wait = (ms) => new Promise((r) => setTimeout(r, ms)), order = new Intl.Collator('en', { numeric: true, sensitivity: 'base' }).compare;
  const BELOW = '$app$common$types$shape_tree$top_nested_frame', POINT = '$app$common$geom$point$point', WITHIN = '$app$common$files$helpers$get_children_ids_with_self', HIDE = DATA + 'notifications$hide', FEATURE = '$app$main$features$active_feature_QMARK_', TOKENS = 'tokens$library_edit$set_tokens_source', SOURCE = '$app$common$files$tokens$effective_tokens_source_QMARK_', FONT = '$app$main$fonts$ensure_loaded_BANG_';
  const LINKED = '$app$common$types$container$has_any_copy_parent_QMARK_', WHOLE = '$app$common$types$container$valid_shape_for_component_QMARK_', LOOP = 'libraries$component_swap_nesting_loop_QMARK_', PROPERTY = DW + 'variants$add_new_property' + '$cljs$0core$0IFn$0_invoke$0arity$0variadic';
  needs(...['add_color', 'update_color', 'rename_color', 'delete_color', 'add_typography', 'update_typography', 'rename_typography', 'delete_typography', 'instantiate_component', 'duplicate_component', 'delete_component', 'go_to_local_component', 'link_file_to_library', 'unlink_file_from_library', 'sync_file', 'assets_need_sync', 'add_component', 'component_swap', 'reset_component', 'restore_component', 'update_component_sync', 'detach_component'].map((n) => DW + 'libraries$' + n),
    ...['add_new_variant', 'transform_in_variant', 'combine_as_variants', 'variants_switch', 'remove_property', 'update_property_name', 'update_property_value', 'update_error'].map((n) => DW + 'variants$' + n), PROPERTY, LINKED, WHOLE, DW + LOOP, DW + 'update_component_annotation', DW + 'rename_shape_or_variant',
    ...['variants$rename_comp_or_variant_and_main', 'shapes$delete_shapes', 'texts$apply_typography', 'thumbnails_wasm$render_thumbnail', 'thumbnails$update_thumbnail', 'tokens$propagation$propagate_workspace_tokens', TOKENS].map((n) => DW + n),
    ...['vals', 'count', 'contains_QMARK_', 'atom', 'assoc_in', 'with_meta'].map((n) => '$cljs$core$' + n), BELOW, POINT, WITHIN, HIDE, FEATURE, SOURCE, FONT);

  const own = () => String(S('current-file-id') ?? ''), fileRaw = (id) => S('files', uuid(id)), dataOf = (id) => get(fileRaw(id), 'data'), pageRaw = (file, page) => (page ? get(dataOf(file), 'pages-index', uuid(page), 'objects') : null);
  const connected = (s = now()) => { const id = String(get(s, 'current-file-id') ?? ''); return list(core('vals', get(s, 'files'))).filter((f) => String(get(f, 'library-of') ?? '') === id && String(get(f, 'id')) !== id); };
  const newId = () => find('$app$common$uuid$next', 0)(), may = () => !!own() && Engine.canEdit();
  /** Reads once per state of the data: `from` is what it is read from. */
  const kept = new Map(); function once(key, from, make) { const k = kept.get(key); if (k && k.from.every((v, i) => v === from[i])) return k.out; const out = make(); kept.set(key, { from, out }); return out; }

  // ---- What changes, and updates that wait ----------------------------------------------------------------------------
  // The slice `library` changes with the libraries, their contents, and the components and styles of this file; not with the
  // layers. When a library brought something this file uses, the engine asks in a window of its own whether to update. It has
  // compared everything by then, so its question is believed, taken away, and shown as our quiet sign.
  let files = null, at = null, signs = [], stamp = 0, note = null, asked = null; const joined = new Map(); // asked: the file the engine asked about; joined: how old a library was when it was connected here, which the engine only notes on the next visit
  const quiet = () => { if (document.documentElement.classList.contains('nx-ours')) emit(find(HIDE, 2)(kw('tag'), kw('sync-dialog'))); }; // among Penpot's own panels its question stays
  slice('libraryNote', (s) => { const n = get(s, 'notification'); if (n !== note) { note = n; if (n && word(get(n, 'tag')) === 'sync-dialog') { asked = String(get(s, 'current-file-id')); stamp++; queueMicrotask(quiet); } } return asked; });
  slice('library', (s) => {
    const all = get(s, 'files'), id = get(s, 'current-file-id'); if (all === files && id === at) return stamp; if (id !== at) joined.clear(); files = all; at = id;
    const me = get(all, id), d = get(me, 'data'), next = [id, get(d, 'components'), get(d, 'colors'), get(d, 'typographies'), get(me, 'name'), get(me, 'is-shared'), get(me, 'ignore-sync-until')];
    for (const f of connected(s)) { const lib = String(get(f, 'id')); if (get(f, 'data') && !get(f, 'synced-at') && !joined.has(lib)) joined.set(lib, get(f, 'modified-at')); next.push(lib, get(f, 'data'), get(f, 'name'), get(f, 'modified-at'), get(f, 'synced-at'), get(f, 'is-indirect')); }
    if (next.length !== signs.length || next.some((v, i) => v !== signs[i])) { signs = next; stamp++; } return stamp;
  });
  slice('thumbs', (s) => get(s, 'thumbnails'));
  /** Looks through the whole file, so only for a library that changed after its last update, and once per change. */
  function waits(f) {
    const d = get(fileOf(now()), 'data'), data = get(f, 'data'), lib = String(get(f, 'id')); if (asked !== own() || !d || !data) return false;
    const since = get(f, 'synced-at') ? get(fileOf(now()), 'ignore-sync-until') : joined.get(lib) ?? null;
    return once('waits ' + lib, [data, get(f, 'modified-at'), get(f, 'synced-at'), since], () => { try { return core('seq', event('libraries$assets_need_sync', f, d, since)) != null; } catch (e) { say(e); return false; } });
  }

  // ---- Reading ----------------------------------------------------------------------------------------------------------
  /** 'Buttons/ Primary ' → 'Buttons / Primary': the way the engine writes a name in a group. */
  const clean = (name) => String(name ?? '').split('/').map((p) => p.trim()).filter(Boolean).join(' / '), full = (o) => (o.path ? o.path + ' / ' + o.name : o.name);
  const sorted = (l) => l.sort((a, b) => order(a.path, b.path) || order(a.name, b.name)), values = (m) => list(core('vals', m));
  const has = (file, page, main) => { const all = main && pageRaw(file, page); return !!all && core('contains_QMARK_', all, uuid(main)); };

  /**
   * This file first, then the libraries connected to it by name:
   * {id, name, local, shared (this file: others can add it), ready (it has arrived), via (null, or the name of the library it came along with), components, colors, texts: how many, update (a newer version waits)}
   */
  function libraries() {
    const me = fileOf(now()); if (!me) return []; return once('libraries', [stamp], () => {
      const all = connected(), names = new Map(all.map((f) => [String(get(f, 'id')), get(f, 'name') ?? '']));
      const one = (f, local) => { const d = get(f, 'data'), id = String(get(f, 'id')), via = !local && get(f, 'is-indirect') ? list(get(f, 'connected-to')).map((x) => names.get(String(x))).find((n) => n != null) ?? '' : null; return { id, name: get(f, 'name') ?? '', local, shared: !!get(f, 'is-shared'), ready: !!d, via, components: d ? read(id).tiles.length : 0, colors: core('count', get(d, 'colors')), texts: core('count', get(d, 'typographies')), update: !local && waits(f) }; };
      return [one(me, true), ...all.map((f) => one(f, false)).sort((a, b) => order(a.name, b.name))];
    });
  }
  /** True when a library has a newer version. */
  const waiting = () => libraries().some((l) => l.update);
  const topFirst = (file, set, all) => { const place = new Map(list(get(pageRaw(file, all[0].page), uuid(set), 'shapes')).map((x, i) => [String(x), i])); return [...all].sort((a, b) => (place.get(b.main) ?? -1) - (place.get(a.main) ?? -1)); };
  /** The components of a file in one go: `tiles` as they are listed, `sets` with every variant of a set, `all` by id. */
  function read(file) {
    return once('components ' + file, [get(dataOf(file), 'components')], () => {
      const tiles = [], sets = new Map(), all = new Map();
      for (const c of values(get(dataOf(file), 'components'))) {
        if (get(c, 'deleted')) continue; const id = String(get(c, 'id')), page = get(c, 'main-instance-page') ? String(get(c, 'main-instance-page')) : null, main = get(c, 'main-instance-id') ? String(get(c, 'main-instance-id')) : null, set = get(c, 'variant-id') ? String(get(c, 'variant-id')) : null;
        const o = { file, id, name: get(c, 'name') ?? '', path: clean(get(c, 'path')), page, main, note: get(c, 'annotation') ?? null, set, props: list(get(c, 'variant-properties')).map((p) => ({ name: get(p, 'name') ?? '', value: get(p, 'value') ?? '' })), variants: 0, get exists() { return has(file, page, main); } };
        all.set(id, o); if (!set) tiles.push(o); else sets.has(set) ? sets.get(set).push(o) : sets.set(set, [o]);
      }
      for (const [set, l] of sets) { for (const o of l) o.variants = l.length; tiles.push(topFirst(file, set, l)[0]); } // the topmost variant stands for the set
      return { tiles: sorted(tiles), sets, all };
    });
  }
  /**
   * The components of a file by group and name; a variant set is one entry, its default variant. {file, id, name, path ('Buttons / Large', '' without a group), page, main (id of the main layer on it),
   * exists (that layer is there), note, set (id of the frame of the variants) or null, props: [{name, value}] of this variant, variants: how many the set has, 0 without a set}
   */
  const components = (file = own()) => read(file).tiles;
  /** Every variant of a set, the default first. */
  const variants = (file, set) => { const all = read(file).sets.get(set); return all ? topFirst(file, set, all) : []; };
  /** One component or variant; null when it was deleted, or when its library is not here. */
  const component = (file, id) => (file && id ? read(file).all.get(id) ?? null : null);
  /** How large a component is: {w, h}, or null without its main layer. */
  const size = (c) => { const s = c?.exists ? get(pageRaw(c.file, c.page), uuid(c.main)) : null; return s ? { w: get(s, 'width') ?? get(s, 'selrect', 'width') ?? 100, h: get(s, 'height') ?? get(s, 'selrect', 'height') ?? 100 } : null; };

  const COLOR = { color: 'color', opacity: 'opacity', gradient: 'color-gradient', image: 'image' }, TYPE = { fontId: 'font-id', family: 'font-family', variant: 'font-variant-id', size: 'font-size', weight: 'font-weight', style: 'font-style', lineHeight: 'line-height', letterSpacing: 'letter-spacing', transform: 'text-transform' };
  const PLAIN = { fontId: 'sourcesanspro', family: 'sourcesanspro', variant: 'regular', size: 16, weight: '400', style: 'normal', lineHeight: 1.2, letterSpacing: 0, transform: 'none' }, NUMBERS = ['size', 'lineHeight', 'letterSpacing'];
  /** What a layer carries that uses a colour style, in a fill or a stroke. */
  const worn = (c, file, pre) => ({ ...Object.fromEntries(Object.entries(COLOR).map(([k, n]) => [`${pre}-${n}`, get(c, k) ?? (k === 'opacity' ? 1 : null)])), [pre + '-color-ref-id']: get(c, 'id'), [pre + '-color-ref-file']: uuid(file) });
  /** {file, id, name, path, paint}. The paint is linked to the style: put into the fills of a layer as it is, the layer follows the style. */
  const colors = (file = own()) => { const m = get(dataOf(file), 'colors'); return once('colors ' + file, [m], () => sorted(values(m).map((c) => ({ file, id: String(get(c, 'id')), name: get(c, 'name') ?? '', path: clean(get(c, 'path')), paint: paint(patch(map({}), worn(c, file, 'fill')), 'fill') })))); };
  /** {file, id, name, path, text}: text as in `Engine.shape()`, without what a style does not hold (align, decoration, fills). */
  const texts = (file = own()) => { const m = get(dataOf(file), 'typographies'); return once('texts ' + file, [m], () => sorted(values(m).map((t) => ({ file, id: String(get(t, 'id')), name: get(t, 'name') ?? '', path: clean(get(t, 'path')), text: Object.fromEntries(Object.entries(TYPE).map(([k, n]) => [k, NUMBERS.includes(k) ? parseFloat(get(t, n)) || 0 : get(t, n) ?? PLAIN[k]])) })))); };
  const LISTS = { component: components, color: colors, text: texts }, PLACE = { component: 'components', color: 'colors', text: 'typographies' };
  /** One entry: kind is 'component', 'color' or 'text'. Null when it is gone. */
  const entry = (kind, file, id) => (kind === 'component' ? component(file, id) : LISTS[kind](file).find((o) => o.id === id) ?? null), rawOf = (kind, id) => get(dataOf(own()), PLACE[kind], uuid(id));

  const loaded = new Set(), load = (id) => { if (!id || loaded.has(id)) return; loaded.add(id); try { find(FONT, 1)(id); } catch (e) { say(e); } };
  /** Loads the font of a text style and gives it as CSS: `font: …`. It shows as soon as it has arrived. */
  const face = (t, size = 16) => { load(t.fontId); return `${t.style === 'italic' ? 'italic' : 'normal'} ${parseInt(t.weight) || 400} ${size}px/${Math.round(size * 1.5)}px '${String(t.family).replace(/['"\\;{}]/g, '')}', sans-serif`; };

  // ---- Pictures of components -------------------------------------------------------------------------------------------
  // The server keeps one per component and the engine draws it again after a change of the main layer. A missing one is drawn
  // here: one at a time, the last one asked for first, not while layers are being dragged, and given to the server, so that
  // nobody has to draw it twice.
  const line = new Map(), tried = new Map(), lost = new Set(), before = new Map(); let drawing = false; // before: the last picture, shown until there is a newer one
  const keyOf = (c) => `${c.file}/${c.page}/${c.main}/component`, there = (key) => { const u = get(core('get', S('thumbnails'), key), 'uri'); if (u == null) return null; const url = /^(blob|data):/.test(u) ? u : Server.picture(String(u)); return lost.has(url) ? null : url; };
  /** The address of the picture of a component, or null until it is drawn (slice `thumbs`). Ask only for what can be seen. */
  function thumb(c) {
    if (!c?.main) return null; const key = keyOf(c), url = there(key); if (url) { if (!url.startsWith('blob:')) before.set(key, url); return url; }
    const t = tried.get(key); if (!(t && (t.n > 2 || performance.now() - t.at < 2e4 * t.n)) && c.exists) { line.delete(key); line.set(key, c); if (line.size > 60) line.delete(line.keys().next().value); if (!drawing) { drawing = true; setTimeout(draw, 400); } }
    return before.get(key) ?? null;
  }
  /** Tells that the picture at this address could not be shown, so that it is drawn anew. */
  const thumbLost = (c, url) => { lost.add(url); if (before.get(keyOf(c)) === url) before.delete(keyOf(c)); };
  async function draw() {
    while (line.size) {
      if (document.hidden || S('workspace-local', 'transform')) { await wait(500); continue; } const [key, c] = [...line].pop(); line.delete(key); if (there(key) || !dataOf(c.file)) continue;
      const t = tried.get(key) ?? { n: 0 }; tried.set(key, { n: t.n + 1, at: performance.now() });
      try { sketch(c); for (let i = 0; i < 100 && !there(key); i++) await wait(80); if (there(key)) tried.delete(key); } catch (e) { say(e); } await wait(40);
    }
    drawing = false;
  }
  /** The renderer of the canvas can draw what is on this page, and a small component from elsewhere after it was given its layers. For the rest (many layers, or a library that is a duplicate of this file and has the same ids) there is the slower way, beside the canvas. */
  function sketch(c) {
    const f = uuid(c.file), p = uuid(c.page), m = uuid(c.main), here = c.file === own() && c.page === String(S('current-page-id')), small = () => !raw(c.main) && core('count', find(WITHIN, 2)(pageRaw(c.file, c.page), m)) < 100;
    if (find(FEATURE, 2)(now(), 'render-wasm/v1') && (here || small())) emit(event('thumbnails_wasm$render_thumbnail', f, p, m, kw('persist?'), Engine.canEdit())); else emit(event('thumbnails$update_thumbnail', f, p, m, 'component', 'assets'));
  }

  // ---- Components on the canvas -----------------------------------------------------------------------------------------
  /** The frame below a point that may hold an instance: not inside another instance, not among variants, and not inside a component that this one contains. */
  function frameAt(c, p) {
    const top = String(find(BELOW, 4)(objects(), find(POINT, 2)(p.x, p.y), null, false) ?? ZERO); if (top === ZERO) return ZERO;
    const all = pageRaw(c.file, c.page), holds = new Set(list(find(WITHIN, 2)(all, uuid(c.main))).map((i) => String(get(all, i, 'component-id') ?? ''))); holds.add(c.id); holds.delete('');
    const free = (all) => !all.some((i) => { const s = raw(i); return get(s, 'shape-ref') || (get(s, 'main-instance') && holds.has(String(get(s, 'component-id')))); }), way = [top, ...Engine.parents(top)];
    return way.find((i, n) => Engine.row(i).type === 'frame' && !get(raw(i), 'is-variant-container') && free(way.slice(n))) ?? ZERO;
  }
  /** The frame an instance would land in when it is put down at `p`; null for the page itself. */
  const landing = (file, id, p) => { const c = component(file, id), f = c?.exists ? frameAt(c, p) : ZERO; return f === ZERO ? null : f; };
  /** Puts an instance on the page with its middle at `p`, inside the frame that is there, and chooses it. Gives its id, or null. */
  function insert(file, id, p) {
    const c = component(file, id), b = size(c); if (!b || !may()) return null; const made = core('atom', null);
    return emit(event('libraries$instantiate_component', uuid(file), uuid(id), find(POINT, 2)(Math.round(p.x - b.w / 2), Math.round(p.y - b.h / 2)), map({ 'id-ref': made, 'frame-id': uuid(frameAt(c, p)), origin: 'sidebar' }))) && deref(made) ? String(deref(made)) : null;
  }
  let going = null; // a component to show as soon as its file is open
  /** Shows a main component of this file. The engine fills the canvas with it; a small one is not brought closer than twice its size. */
  function shownIn(id) { const main = component(own(), id)?.main, was = Engine.view()?.zoom, far = (n) => { const z = Engine.view()?.zoom; if (z !== was && Engine.selection().includes(main)) { if (z > 2) Engine.zoomTo(2); } else if (n) setTimeout(far, 80, n - 1); }; setTimeout(far, 30, 40); return emit(event('libraries$go_to_local_component', kw('id'), uuid(id))); }
  /** Where the file of a library is, for `Tabs.show`: {team, project, file, name}. */
  const place = (file) => { const f = fileRaw(file); return { team: String(get(f, 'team-id') ?? S('current-team-id') ?? ''), project: String(get(f, 'project-id') ?? ''), file, name: get(f, 'name') ?? '' }; };
  /** Shows the main layer of a component. When it is in another file it gives the place to open, for `Tabs.show`, and shows the layer once that file is there. */
  function goToMain(file, id) {
    const c = component(file, id); if (!c) return null; if (file === own()) { shownIn(id); return null; }
    going = { file, id, until: Date.now() + 9e4 }; return { ...place(file), page: c.page };
  }
  function arrive() { if (!going) return; if (Date.now() > going.until) going = null; else if (own() === going.file && Engine.ready() && component(going.file, going.id)) { const { id, file } = going; going = null; setTimeout(() => { if (own() === file) shownIn(id); }, 400); } }

  // ---- Making and changing: always in this file, one step of undo each ----------------------------------------------------
  // A change of a style runs through the whole file, because every layer that uses it changes too. While something is dragged, give the last value only.
  const me = () => uuid(own()), spread = (kind, id) => event('libraries$sync_file', me(), me(), kw(PLACE[kind]), uuid(id));
  const nameIt = { component: (id, name) => event('variants$rename_comp_or_variant_and_main', uuid(id), name), color: (id, name) => event('libraries$rename_color', me(), uuid(id), name), text: (id, name) => event('libraries$rename_typography', me(), uuid(id), name) };
  /** Gives a new name. Slashes make groups: 'Buttons / Primary'; a name without one takes it out of its group. The variants of a set are renamed together. */
  function rename(kind, id, name) { name = clean(name); const o = name && may() && entry(kind, own(), id); if (!o || name === full(o)) return false; return Engine.together(() => emit(nameIt[kind](id, name))); }
  /** Puts entries into a group: 'Buttons / Large', or '' for none. */
  const group = (kind, ids, path) => may() && Engine.together(() => { path = clean(path); for (const id of ids) { const o = entry(kind, own(), id); if (o && o.path !== path) emit(nameIt[kind](id, full({ path, name: o.name }))); } return true; });
  /** Renames a whole group with the groups inside it; '' takes it apart. */
  const regroup = (kind, from, to) => may() && Engine.together(() => { to = clean(to); for (const o of [...LISTS[kind](own())]) if (o.path === from || o.path.startsWith(from + ' / ')) emit(nameIt[kind](o.id, clean(`${to} / ${o.path.slice(from.length)} / ${o.name}`))); return true; });
  /** Deletes entries. Layers keep their look; instances stay and no longer follow a main layer, which goes too. */
  const remove = (kind, ids) => may() && Engine.together(() => {
    for (const id of ids) {
      const o = entry(kind, own(), id); if (!o) continue;
      emit(kind === 'color' ? event('libraries$delete_color', map({ id: uuid(id) })) : kind === 'text' ? event('libraries$delete_typography', uuid(id)) : o.set ? event('shapes$delete_shapes', uuid(o.page), setOf([uuid(o.set)])) : event('libraries$delete_component', map({ id: uuid(id) })), spread(kind, id));
    }
    return true;
  });
  /** A second one beside the first, called 'Name copy'. Gives its id. One variant cannot be doubled this way: null. */
  function duplicate(kind, id) {
    const o = may() && entry(kind, own(), id), next = newId(), name = o && full({ path: o.path, name: o.name + ' copy' }); if (!o || o.set) return null;
    Engine.together(() => {
      if (kind === 'color') emit(event('libraries$add_color', patch(rawOf(kind, id), { id: next, 'modified-at': null }), map({ 'rename?': false }))); else if (kind === 'text') emit(event('libraries$add_typography', patch(rawOf(kind, id), { id: next, 'modified-at': null }), false)); else emit(event('libraries$duplicate_component', me(), uuid(id), next));
      emit(nameIt[kind](String(next), name));
    });
    return entry(kind, own(), String(next)) ? String(next) : null;
  }
  const colorOf = (p) => { const pre = 'weight' in p ? 'stroke' : 'fill', f = unpaint(p, pre); return Object.fromEntries(Object.entries(COLOR).map(([k, n]) => [k, get(f, `${pre}-${n}`)])); };
  /** A colour style of a paint. The name may hold groups. Gives its id. */
  function makeColor(name, p) {
    if (!may()) return null; const id = newId(), c = patch(map({ id, name: 'Color' }), colorOf(p));
    Engine.together(() => { emit(event('libraries$add_color', c, map({ 'rename?': false }))); if (clean(name)) emit(nameIt.color(String(id), clean(name))); }); return entry('color', own(), String(id)) ? String(id) : null;
  }
  function changeColor(id, p) { const o = may() && entry('color', own(), id); return !!o && emit(event('libraries$update_color', patch(rawOf('color', id), { ...colorOf(p), name: full(o) }), me())); }
  const said = (t) => Object.fromEntries(Object.entries(t).filter(([k, v]) => TYPE[k] && v != null && v !== Engine.MIXED).map(([k, v]) => [TYPE[k], String(v)]));
  /** A text style of `{fontId, family, variant, size, …}`; what is left out or mixed gets a plain value. Gives its id. */
  function makeText(name, t = {}) {
    if (!may()) return null; const id = newId(), [last, ...up] = clean(name || 'Text style').split(' / ').reverse(), mixed = !t.fontId || [t.fontId, t.family, t.variant].includes(Engine.MIXED);
    emit(event('libraries$add_typography', patch(map({ id, name: last, path: up.reverse().join(' / ') }), { ...said(PLAIN), ...said(mixed ? { ...t, fontId: null, family: null, variant: null, weight: null, style: null } : t) }), false)); return entry('text', own(), String(id)) ? String(id) : null;
  }
  /** Changes what is given: `changeText(id, {size: 24})`. */
  function changeText(id, t) { const o = may() && entry('text', own(), id); if (!o) return false; load(t.fontId); return emit(event('libraries$update_typography', patch(rawOf('text', id), { ...said(t), name: o.name, path: o.path }), me())); }

  // ---- Using styles -----------------------------------------------------------------------------------------------------
  const PAINTED = ['frame', 'rect', 'circle', 'path', 'text', 'bool', 'svg'];
  /** Gives layers a colour style, as their fill or as the colour of their stroke. Says how many could take it: a group has neither. */
  function applyColor(ids, file, id, stroke) {
    const c = get(dataOf(file), 'colors', uuid(id)), to = ids.filter((i) => PAINTED.includes(Engine.row(i)?.type)); if (!c || !to.length || !may()) return 0;
    if (!stroke) return Engine.set(to, { fills: [entry('color', file, id).paint] }) ? to.length : 0;
    return change(to, (s) => { const l = list(get(s, 'strokes')); return patch(s, { strokes: vec([patch(l[0] ?? map({ 'stroke-style': kw('solid'), 'stroke-alignment': kw(word(get(s, 'type')) === 'path' ? 'center' : 'inner'), 'stroke-width': 1 }), worn(c, file, 'stroke')), ...l.slice(1)]) }); }, 'stroke-color') ? to.length : 0;
  }
  /** One paint, a fill or a stroke, in a colour style: for `Engine.set` in the place of `p`. Without `p` a fill. Null when the style is gone. */
  function dress(p, file, id) {
    const c = get(dataOf(file), 'colors', uuid(id)); if (!c) return null;
    return p && 'weight' in p ? stroke(patch(unstroke(p), worn(c, file, 'stroke'))) : paint(patch(p ? unpaint(p, 'fill') : map({}), worn(c, file, 'fill')), 'fill');
  }
  /** Gives texts a text style, or the letters that are chosen in the text that is being edited. Says how many of the layers were texts. */
  function applyText(ids, file, id) { const t = get(dataOf(file), 'typographies', uuid(id)), to = ids.filter((i) => Engine.row(i)?.type === 'text'); if (!t || !to.length || !may()) return 0; load(get(t, 'font-id')); if (Engine.editing()) return Engine.set(to, { text: { ...entry('text', file, id).text, library: id, file } }) ? to.length : 0; return emit(event('texts$apply_typography', setOf(to.map(uuid)), t, uuid(file))) ? to.length : 0; }

  // ---- Instances, main components and variant sets ------------------------------------------------------------------------
  const YES = ['on/off', 'yes/no', 'true/false'], LONG = 60, NOTE = 300;
  /** What a property may be called, or a value: the engine drops what does not fit, so it is dropped before anything is compared. */
  const word60 = (t) => String(t ?? '').replace(/[,=]/g, '').trim().slice(0, LONG).trim();
  const kindOf = (s) => (get(s, 'is-variant-container') ? 'set' : get(s, 'main-instance') ? 'main' : get(s, 'component-id') ? 'instance' : null), same = (l) => (l.every((v) => v === l[0]) ? l[0] : Engine.MIXED), valueOf = (c, name) => c.props.find((p) => p.name === name)?.value;
  /** Whether a layer of these instances is not as in its component. It looks at all of them, so ask once per state of the page; where there are very many it is taken to be so. */
  function differs(all, ids) { const rest = ids.map(uuid); for (let i = 0; i < rest.length; i++) { const s = get(all, rest[i]); if (core('count', get(s, 'touched')) || i > 5000) return true; for (const k of list(get(s, 'shapes'))) rest.push(k); } return false; }
  const known = new Set(YES), switchable = (values) => { if (values.length !== 2) return null; const [a, b] = values, is = (x, y) => known.has(`${x}/${y}`.toLowerCase()); return is(a, b) ? { yes: a, no: b } : is(b, a) ? { yes: b, no: a } : null; };
  /** The properties that all these variants have, with the values that each of their sets knows. `yes` and `no` when it is a switch. */
  function propsOf(all) {
    if (!all.length || !all.every((c) => c?.set)) return []; const sets = [...new Map(all.map((c) => [c.file + c.set, c])).values()].map((c) => variants(c.file, c.set));
    return all[0].props.filter((p) => all.every((c) => valueOf(c, p.name) != null)).map(({ name }) => { const values = [...new Set(sets[0].map((c) => valueOf(c, name) ?? ''))].filter((v) => sets.every((l) => l.some((c) => (valueOf(c, name) ?? '') === v))); return { name, value: same(all.map((c) => valueOf(c, name))), values, ...switchable(values) }; });
  }
  /** Variants with the same values: only one of them can ever be chosen by its properties. */
  function twins(l) { const seen = new Map(), out = new Set(); for (const c of l) { const k = JSON.stringify(c.props.map((p) => p.value)); if (seen.has(k)) out.add(seen.get(k)).add(c.id); else seen.set(k, c.id); } return out; }
  /**
   * What the chosen layers are to components, or null when they are nothing of the kind or a mixture. `kind` is
   * 'instance': {ids, name (or MIXED), component (null when they are of several, or it is gone), lost: null | 'deleted' | 'away' (its library is not here), restore, props, changed, push, detach};
   * 'main': {ids, name, component, components: their ids, set: the frame of its variants, props, twin, wrong (its name in the layer list could not be read as values), note (MIXED too), combine (several that are not variants yet)};
   * 'set': {ids, name, set, file, variants, props, twins: ids of components, note}.
   * props: [{name, value (or MIXED; not for a set), values, yes, no}]. Kept until the page or a library changes.
   */
  function about(ids = Engine.selection()) {
    const all = objects(); if (!all || !ids.length) return null;
    return once('about', [all, stamp, ids.join()], () => {
      const l = ids.map((i) => get(all, uuid(i))), kind = kindOf(l[0]), at = (s) => [String(get(s, 'component-file') ?? own()), String(get(s, 'component-id'))]; if (!kind || !l.every((s) => kindOf(s) === kind)) return null;
      if (kind === 'set') { const each = l.length === 1 ? variants(own(), ids[0]) : []; return each.length ? { kind, ids, name: get(l[0], 'name') ?? '', set: ids[0], file: own(), variants: each, props: propsOf(each).map(({ value, ...p }) => p), twins: twins(each), note: same(each.map((c) => c.note)) } : null; }
      const found = l.map((s) => component(...at(s)));
      if (kind === 'main') {
        if (!found.every(Boolean)) return null; const set = same(found.map((c) => c.set)), one = found.length === 1, plain = found.every((c) => !c.set);
        return { kind, ids, name: same(found.map(full)), component: one ? found[0] : null, components: found.map((c) => c.id), set: set === Engine.MIXED ? null : set, props: set && set !== Engine.MIXED ? propsOf(found) : [], twin: one && !!set && twins(variants(own(), set)).has(found[0].id), note: same(found.map((c) => c.note)), wrong: l.some((s) => get(s, 'variant-error')), combine: !one && plain };
      }
      const gone = l.filter((s, i) => !found[i]), raws = gone.map((s) => { const [f, c] = at(s); return dataOf(f) ? get(dataOf(f), 'components', uuid(c)) : null; }), linked = l.map((s) => !!find(LINKED, 2)(all, s)), changed = differs(all, ids.filter((i, n) => found[n]));
      return { kind, ids, name: same(l.map((s, i) => (found[i] ? full(found[i]) : get(s, 'name') ?? ''))), component: found.every((c) => c && c.file === found[0]?.file && c.id === found[0].id) ? found[0] : null, group: found.every((c) => c && (c === found[0] || (c.set && c.file === found[0]?.file && c.set === found[0].set))) ? found[0] : null,
        lost: !gone.length ? null : gone.some((s) => !dataOf(at(s)[0])) ? 'away' : 'deleted', restore: gone.length > 0 && gone.every((s, i) => at(s)[0] === own() && raws[i]), props: propsOf(found), changed, push: l.length === 1 && changed && !linked[0] && !!found[0]?.exists && found[0].file === own(), detach: !linked.some(Boolean) };
    });
  }
  const copies = (ids) => ids.map((i) => [i, raw(i)]).filter(([, s]) => kindOf(s) === 'instance'), partOf = (s) => component(String(get(s, 'component-file') ?? own()), String(get(s, 'component-id')));
  /** The variant of a set that is most like what an instance shows now; `c` itself when it has no variants. */
  function nearest(c, was) { if (!c.set || !was) return c; const like = (o) => o.props.filter((p) => valueOf(was, p.name) === p.value).length; return variants(c.file, c.set).reduce((a, b) => (like(b) > like(a) ? b : a), was.set === c.set && was.file === c.file ? component(was.file, was.id) ?? c : c); }
  /** Puts another component in the place of instances: their place, their id and what fits of their changes stay. Says how many took it, and how many cannot because it contains them: [done, not]. */
  function swap(ids, file, id) {
    const c = component(file, id), all = copies(ids); if (!c?.exists || !all.length || !may()) return [0, 0]; let done = 0, not = 0;
    Engine.together(() => {
      for (const [i, s] of all) { const to = nearest(c, partOf(s)); if (to.id === String(get(s, 'component-id')) && file === String(get(s, 'component-file'))) done++; else if (find(DW + LOOP, 4)(objects(), s, dataOf(file), uuid(to.id))) not++; else if (emit(event('libraries$component_swap', raw(i), uuid(file), uuid(to.id), true, map({ 'skip-select?': true })))) done++; }
      Engine.select(ids);
    });
    return [done, not];
  }
  /** Shows the variant with this value of a property, otherwise as near as there is to what is shown now. `refused` is called when that would put a component inside itself. */
  function switchTo(ids, name, value, refused) {
    const groups = new Map(); for (const [, s] of copies(ids)) { const n = partOf(s)?.props.findIndex((p) => p.name === name) ?? -1; if (n >= 0) groups.set(n, [...(groups.get(n) ?? []), s]); } if (!groups.size || !may()) return false;
    Engine.begin(); try { for (const [pos, l] of groups) emit(event('variants$variants_switch', core('with_meta', map({ shapes: vec(l), pos, val: value }), map({ 'on-error': () => refused?.() })))); Engine.select(ids); } finally { Engine.end(); } return true;
  }
  /** Makes instances what their components are again. */
  const reset = (ids) => may() && Engine.together(() => copies(ids).map(([i]) => emit(event('libraries$reset_component', uuid(i)))).some(Boolean));
  /** Takes the changes of one instance over into its main component, and so into all its instances. Only for a component of this file. */
  const push = (id) => may() && !!about([id])?.push && emit(event('libraries$update_component_sync', uuid(id), me(), null));
  const detach = (ids) => may() && Engine.together(() => copies(ids).map(([i]) => emit(event('libraries$detach_component', uuid(i)))).some(Boolean));
  /** Brings a deleted main component of this file back. */
  const restore = (ids) => may() && Engine.together(() => [...new Set(copies(ids).filter(([, s]) => !partOf(s)).map(([, s]) => String(get(s, 'component-id'))))].map((c) => emit(event('libraries$restore_component', me(), uuid(c)))).some(Boolean));
  /** Writes the description of components. */
  const describe = (ids, text) => { text = String(text ?? '').trim().slice(0, NOTE); return may() && Engine.together(() => ids.filter((i) => (component(own(), i)?.note ?? '') !== text).map((i) => emit(event('update_component_annotation', uuid(i), text || null))).some(Boolean)); };
  /** Puts an instance next to a main component, where there is room that can be seen. Gives its id. */
  function beside(id) {
    const c = component(own(), id), b = size(c), v = Engine.view(), outer = c?.exists ? get(pageRaw(c.file, c.page), uuid(c.set ?? c.main)) : null; if (!b || !outer || c.page !== String(S('current-page-id'))) return null; const r = Object.fromEntries(['x', 'y', 'width', 'height'].map((k) => [k, get(outer, 'selrect', k) ?? get(outer, k) ?? 0])), GAP = 40, cx = r.x + r.width / 2, cy = r.y + r.height / 2;
    const spots = [{ x: r.x + r.width + GAP + b.w / 2, y: cy }, { x: cx, y: r.y + r.height + GAP + b.h / 2 }, { x: r.x - GAP - b.w / 2, y: cy }, { x: cx, y: r.y - GAP - b.h / 2 }], home = Engine.parents(c.set ?? c.main)[0] ?? ZERO, seen = (p) => v && p.x - b.w / 2 >= v.x && p.y - b.h / 2 >= v.y && p.x + b.w / 2 <= v.x + v.w && p.y + b.h / 2 <= v.y + v.h, free = spots.filter((p) => frameAt(c, p) === home);
    return insert(own(), id, free.find(seen) ?? spots.find(seen) ?? free[0] ?? spots[0]);
  }

  // Properties. The engine quietly changes a double name to 'Size (1)' and ignores an empty one, so both are refused here. A refusal says why, in words for the person; null is success.
  const propNames = (set) => variants(own(), set)[0]?.props.map((p) => p.name) ?? [], at60 = (name, set, but) => { name = word60(name); const low = name.toLowerCase(); return !name ? 'A property needs a name.' : propNames(set).some((n) => n !== but && n.toLowerCase() === low) ? `There is already a property called “${name}”.` : null; };
  /** A name for the next property that is still free. */
  const nextProperty = (set) => { const all = new Set(propNames(set).map((n) => n.toLowerCase())); let n = all.size + 1; while (all.has('property ' + n)) n++; return 'Property ' + n; };
  function addProperty(set, name = nextProperty(set), value = 'Value 1') { const no = at60(name, set); if (no) return no; if (!may()) return 'You can only view this file.'; emit(Engine._.app[PROPERTY + '$$'](uuid(set), core('seq', vec([map({ 'property-name': word60(name), 'property-value': word60(value) })])))); return null; }
  function renameProperty(set, name, to) { const no = at60(to, set, name), pos = propNames(set).indexOf(name); if (no || pos < 0) return no ?? 'This property is gone.'; if (word60(to) !== name && may()) emit(event('variants$update_property_name', uuid(set), pos, word60(to), map({ trigger: 'workspace:design-tab' }))); return null; }
  /** Takes a property off a set. The last one stays: without it there is nothing to tell the variants apart. */
  function removeProperty(set, name) { const all = propNames(set), pos = all.indexOf(name); return pos >= 0 && all.length > 1 && may() && emit(event('variants$remove_property', uuid(set), pos)); }
  /** Gives variants another value of a property. Clears the sign that a name typed in the layer list could not be read. */
  function setValue(ids, name, value) {
    value = word60(value); return may() && Engine.together(() => ids.map((i) => { const c = component(own(), i), pos = c?.props.findIndex((p) => p.name === name) ?? -1; if (pos < 0 || c.props[pos].value === value) return false; const bad = c.main && get(pageRaw(c.file, c.page), uuid(c.main), 'variant-error'); return emit(event('variants$update_property_value', uuid(i), pos, value), bad ? event('variants$update_error', uuid(i), null) : null); }).some(Boolean));
  }
  /** Renames a value in every variant of a set that has it. */
  function renameValue(set, name, from, to) {
    to = word60(to); const all = variants(own(), set); if (to === from) return null; if (!to) return 'A value needs a name.'; if (all.some((c) => valueOf(c, name) === to)) return `“${name}” already has the value “${to}”.`;
    setValue(all.filter((c) => valueOf(c, name) === from).map((c) => c.id), name, to); return null;
  }
  /** One more variant beside a variant or in a set; a main component without variants becomes the first of a new set. It is chosen then. */
  const addVariant = (id) => { const s = raw(id), kind = kindOf(s); if (!may() || (kind !== 'set' && kind !== 'main')) return false; Engine.begin(); try { return emit(kind === 'set' || get(s, 'variant-id') ? event('variants$add_new_variant', uuid(id)) : event('variants$transform_in_variant', uuid(id), null, null, vec([]), false, true, true)); } finally { Engine.end(); } };
  /** Puts main components together as the variants of one set, which is chosen then. */
  function combine(ids) {
    if (!may() || !about(ids)?.combine) return false; const set = newId(); Engine.begin(); try { const ok = emit(event('variants$combine_as_variants', setOf(ids.map(uuid)), map({ trigger: 'workspace:design-tab', 'variant-id': set }))); if (raw(String(set))) Engine.select([String(set)]); return ok; } finally { Engine.end(); }
  }
  /** The layers a component can be made of: not a part of an instance, not one that is a main component already, not one inside another of them. */
  const makeable = (ids) => { const all = objects(), chosen = new Set(ids); return ids.filter((i) => { const s = raw(i); return s && !get(s, 'main-instance') && !get(s, 'is-variant-container') && !Engine.parents(i).some((p) => chosen.has(p)) && find(WHOLE, 2)(all, s); }); };
  /** Makes a component of each layer. Says how many. */
  function makeEach(ids) {
    const all = makeable(ids), made = []; if (!all.length || !may()) return 0; Engine.begin(); try { for (const i of all) { emit(event('libraries$add_component', null, setOf([uuid(i)]))); for (const n of Engine.selection()) if (get(raw(n), 'main-instance') && !made.includes(n)) made.push(n); } if (made.length) Engine.select(made); } finally { Engine.end(); } return made.length;
  }

  // ---- Connecting libraries. These ask the server first and throw what it answers, so a refusal can be told. ----------------
  /** The libraries of the team, without this file: [{id, name, project, drafts, edited}]. The engine has a question of its own for this, but its answer carries the insides of every library. */
  async function team() {
    const { id: mine, team: of } = Engine.file(), from = (await Server.call('get-projects', { 'team-id': of })).filter((p) => p.count && !p.deletedAt), all = [];
    while (from.length) all.push(...(await Promise.all(from.splice(0, 4).map((p) => Server.call('get-project-files', { 'project-id': p.id }).then((l) => l.filter((f) => f.isShared && f.id !== mine).map((f) => ({ id: f.id, name: f.name, project: p.name, drafts: !!p.isDefault, edited: f.modifiedAt })))))).flat());
    return all.sort((a, b) => order(a.name, b.name));
  }
  /** Connects a library and resolves when it has arrived; false when the file was left meanwhile. */
  async function add(lib) {
    const file = own(); await Server.call('link-file-to-library', { 'file-id': file, 'library-id': lib }); if (own() !== file) return false; emit(event('libraries$link_file_to_library', uuid(file), uuid(lib)));
    for (let i = 0; i < 1200; i++) { if (own() !== file) return false; if (dataOf(lib)) return true; await wait(100); } throw new Error('The library did not arrive');
  }
  /** Lets go of a library. Instances stay as they are and get no more updates; layers keep the colours and type of its styles. */
  async function disconnect(lib) {
    const file = own(); await Server.call('unlink-file-from-library', { 'file-id': file, 'library-id': lib }); if (own() !== file) return; const tokens = find(SOURCE, 2)(dataOf(file), uuid(lib));
    emit(event('libraries$unlink_file_from_library', uuid(file), uuid(lib)), event('libraries$sync_file', uuid(file), uuid(lib), null, null)); if (tokens) emit(event(TOKENS, uuid(file)));
  }
  /** Takes over the newest version of a library. The tokens of this file have the last word over what came with it. */
  const update = (lib) => may() && emit(event('libraries$sync_file', me(), uuid(lib), null, null), event('tokens$propagation$propagate_workspace_tokens', null));
  /** Makes this file a library for the team, or takes that back. */
  async function publish(yes) { const file = own(); await Server.call('set-file-shared', { id: file, 'is-shared': !!yes }); if (fileRaw(file)) emit((s) => core('assoc_in', s, vec([kw('files'), uuid(file), kw('is-shared')]), !!yes)); }
  /** The files that use this one as a library: [{id, name}]. */
  const users = async () => ((await Server.call('get-library-file-references', { 'file-id': own() })) ?? []).map((f) => ({ id: f.id, name: f.name }));

  started(() => { Engine.on('file', () => { kept.clear(); line.clear(); tried.clear(); before.clear(); lost.clear(); }); Engine.on('file shapes library', arrive); });
  Engine.library = { libraries, waiting, components, variants, component, size, colors, texts, entry, full, clean, face, thumb, thumbLost, landing, insert, goToMain, place, rename, group, regroup, remove, duplicate, makeColor, changeColor, makeText, changeText, applyColor, dress, applyText, about, nearest, swap, switchTo, reset, push, detach, restore, describe, beside, nextProperty, addProperty, renameProperty, removeProperty, setValue, renameValue, addVariant, combine, makeable, makeEach, team, add, disconnect, update, publish, users };
}
