// The presentation, as the engine plays it: `Engine.show`. The engine keeps the player (the screens, the links in them, the
// animations) and reads from the address what it plays: the page, the screen, whether links are lit, whether comments are on.
// So nearly everything here is another address, and what is on screen is read from the engine's state.
Engine.show = (() => {
  const { get, S, kw, emit, find, core, map, list, word, vec, setOf, uuid, patch, now, raw, change, changed, tell, slice, needs, started, deref, say } = Engine._, { ROOT } = Engine;
  const V = '$app$main$data$viewer$', NAVIGATE = '$app$main$router$navigate', PLACE = '$app$main$router$get_params', BOUNDS = '$app$common$geom$shapes$bounds$get_object_bounds', CLOSE = '$app$main$data$comments$close_thread', VIEW = '$app$main$data$common$go_to_viewer', RIGHTS = '$app$main$refs$permissions', LIVE = '$app$common$render_wasm$wasm$context_initialized_QMARK_', FRAME = '$app$common$render_wasm$wasm$internal_frame_id', ASK = '$app$render_wasm$api$request_render', CLEAR = '$app$render_wasm$api$clear_canvas';
  needs(...['zoom_to_fit', 'zoom_to_fill', 'increase_zoom', 'decrease_zoom'].map((n) => V + n), NAVIGATE, PLACE, BOUNDS, CLOSE, VIEW, LIVE, ASK, CLEAR);
  slice('viewer', (s) => get(s, 'viewer')); slice('stage', (s) => get(s, 'viewer-local')); slice('place', (s) => get(s, 'route')); slice('links', (s) => get(s, 'share-links')); slice('lost', (s) => get(s, 'exception'));
  let gaveUp = null; slice('gaveUp', (s) => { const n = get(s, 'notification'); if (get(s, 'viewer') || word(get(s, 'route', 'data', 'name')) !== 'viewer') gaveUp = null; else if (n && word(get(n, 'level')) === 'error' && !get(n, 'tag')) gaveUp = n; return gaveUp; }); // the engine asked for the file four times and only left a notice: nothing is on its way any more

  const wait = (ms) => new Promise((r) => setTimeout(r, ms)), until = async (fn, tenths = 100) => { for (let i = 0; i < tenths; i++) { if (fn()) return true; await wait(100); } return !!fn(); };
  // ---- Without fetching the file again ---------------------------------------------------------------------------------------
  // The engine asks the server for the whole file when a presentation begins and again for every page of it, although the file is here already. Its question
  // is answered from here as long as the server has nothing newer. And it sorts the frames of every page each time, also of those that nobody looks at.
  const BUNDLE = 'get-view-only-bundle', CMD = '$app$main$repo$cmd_BANG_', FROM = '$beicon$v2$core$from', THEN = '$beicon$v2$core$mapcat', FRAMES = '$app$common$types$shape_tree$get_viewer_frames', PLAIN = '$app$common$types$shape_tree$get_frames', STREAM = '$app$main$store$stream', TYPE = '$potok$v2$core$type';
  let stock = null, whole = null; // stock: {file, what}, the last answer or what was put together in its place; whole: the file whose links the engine has, all of them
  const vals = (m) => (m ? list(core('vals', m)) : []);
  // Every save makes the number of the file one higher. The engine keeps the highest it was told, which is one behind after a save from here, and hides that one was
  // missed while the connection was gone. So the numbers that arrive are kept here: known: {file, upto, more, gone}, all up to `upto` came, and those in `more` after a gap.
  // A save that was answered before the file itself arrived may be missing in it, and is listed again with the next one: `gone`, the highest of those, does not count.
  let known = null; const told = new Map(); // told: file -> the highest number a save from here was given
  function came(file, n) { if (known?.file !== file || !(n > known.upto) || n <= known.gone) return; known.more.add(n); while (known.more.delete(known.upto + 1)) known.upto++; }
  function heard(e) {
    const type = e == null ? '' : String(find(TYPE, 1)(e));
    if (type === ':app.main.data.workspace/bundle-fetched') { const f = get(deref(e), 'file'), id = String(get(f, 'id')); known = { file: id, upto: get(f, 'revn') ?? 0, more: new Set(), gone: told.get(id) ?? 0 }; }
    else if (type === ':app.main.data.websocket/message') { const m = deref(e); if (word(get(m, 'type')) === 'file-change') came(String(get(m, 'file-id')), get(m, 'revn')); }
  }
  /** The open file in the form of the server's answer. Null when a part of it, or a change by somebody else, did not arrive. The links to share are not known here. */
  function gather() {
    const id = S('current-file-id'), f = id && S('files', id), team = S('teams', S('current-team-id')), people = list(get(team, 'members')), project = f && S('projects', get(f, 'project-id')), may = get(f, 'permissions') ?? get(team, 'permissions'), present = (k) => get(team, 'permissions', k) ?? undefined; // the file has the rights of when it was opened, the team those of now
    if (known?.file !== String(id) || known.more.size || !get(f, 'data', 'pages-index') || !people.length || !project || !may || String(get(project, 'team-id')) !== String(get(team, 'id'))) return null; const rights = patch(may, { 'can-edit': present('can-edit'), 'is-admin': present('is-admin'), 'is-owner': present('is-owner'), 'in-team': true });
    return { file: String(id), what: map({ file: patch(f, { revn: known.upto }), project, team: patch(team, { permissions: rights }), permissions: rights, users: vec(people), profiles: vec(people), fonts: vec(vals(S('fonts'))), 'share-links': vec([]), libraries: vec(vals(S('files')).filter((l) => String(get(l, 'library-of') ?? '') === String(id))) }) };
  }
  /** Whether the server still has the file as it is in here. */
  async function same({ file, what }) {
    try { const f = get(what, 'file'), now = (await Server.call('get-project-files', { 'project-id': String(get(what, 'project', 'id')) })).find((x) => x.id === file); return !!now && now.revn === get(f, 'revn') && now.vern === get(f, 'vern'); } catch (e) { say(e); return false; }
  }
  function answers() {
    const cmd = find(CMD, 99), ask = get(deref(cmd.$method_table$), 'default'), then = find(THEN, 2), from = find(FROM, 1); if (!ask) return;
    cmd.$cljs$core$IMultiFn$_add_method$arity$3$(null, kw(BUNDLE), (name, p) => {
      const file = String(get(p, 'file-id')), mine = stock, bring = () => then((what) => { whole = file; if (inside()) stock = { file, what }; return from([what]); }, ask.call(null, name, p)); // from([x]): one answer, x
      if (get(p, 'share-id') || mine?.file !== file) return bring(); return then((yes) => (yes ? from([whole === file ? patch(mine.what, { 'share-links': S('share-links') ?? vec([]) }) : mine.what]) : bring()), from(same(mine)));
    });
    // The answer to a save lists the numbers it was given. It goes on as it came, whatever happens here.
    const save = get(deref(cmd.$method_table$), 'update-file') ?? ask;
    cmd.$cljs$core$IMultiFn$_add_method$arity$3$(null, kw('update-file'), (name, p) => then((r) => {
      try { const me = String(get(p, 'session-id')), file = String(get(p, 'id')); for (const row of list(get(r, 'lagged'))) if (String(get(row, 'session-id')) === me) { const n = get(row, 'revn'); told.set(file, Math.max(told.get(file) ?? 0, n)); came(file, n); } } catch (e) { say(e); } return from([r]);
    }, save.call(null, name, p)));
  }
  /** The frames of a page from the top one down, each before those inside it, as the engine sorts them. Null when the page is not in order: then the engine does it, which takes long. */
  function sorted(objects) {
    const out = [], seen = new Set(), type = (s) => word(get(s, 'type')); let good = true;
    const walk = (s, id) => {
      const kids = list(get(s, 'shapes')).map((k, i) => ({ s: get(objects, k), id: String(k), i })).filter((k) => k.s), auto = type(s) === 'frame' && ['flex', 'grid'].includes(word(get(s, 'layout')));
      if (auto) { for (const k of kids) k.z = get(k.s, 'layout-item-z-index') ?? 0; kids.sort((a, b) => b.z - a.z || a.i - b.i); } else kids.reverse();
      for (const k of kids) { if (!good || seen.has(k.id) || String(get(k.s, 'parent-id')) !== id) { good = false; return; } seen.add(k.id); if (type(k.s) === 'frame') out.push(k.s); walk(k.s, k.id); }
    };
    walk(get(objects, uuid(ROOT)), ROOT); return good && out.length === list(find(PLAIN, 2)(objects, map({ 'ignore-index?': true }))).length ? out : null;
  }
  /** A list that is made when somebody looks into it. To the engine it is one of its own. */
  function later(make) {
    let made = null; const real = () => (made ??= make()), one = vec([]), parts = {};
    for (const k of Object.keys(one)) parts[k] = /protocol_mask/.test(k) ? { value: one[k], enumerable: true } : { get: () => real()[k], set: (v) => { real()[k] = v; }, enumerable: true }; return Object.create(Object.getPrototypeOf(one), parts);
  }
  function frames() {
    const { app } = Engine._, key = [`${FRAMES}$cljs$0core$0IFn$0_invoke$0arity$02$$`, FRAMES + '$$'].find((k) => typeof app[k] === 'function'), slow = app[key], done = new WeakMap(); if (!slow) return;
    app[key] = (objects, how) => {
      if (objects == null) return slow(objects, how); let made = done.get(objects); if (!made) done.set(objects, (made = {})); const every = !!get(how, 'all-frames?');
      return (made[every] ??= later(() => { const all = (made.all ??= sorted(objects) ?? false); return all ? vec(every ? all : all.filter((f) => !get(f, 'hide-in-viewer'))) : slow(objects, how); }));
    };
  }
  started(answers); started(frames); started(() => find(STREAM, 0).subscribe((e) => { try { heard(e); } catch (x) { say(x); } }));

  const isId = (t) => /^[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}$/i.test(t ?? ''), byName = (a, b) => a.name.localeCompare(b.name, undefined, { numeric: true }) || (a.id < b.id ? -1 : 1);
  const section = () => document.getElementById('viewer-section'), local = (o) => emit((s) => patch(s, { 'viewer-local': patch(get(s, 'viewer-local') ?? map({}), o) }));

  // ---- The address ---------------------------------------------------------------------------------------------------------
  // It changes a moment after it was asked for. Until then what was asked counts, so that two steps in a row are two steps.
  let wish = null, wished = 0; const fresh = () => (performance.now() - wished < 150 ? wish : null);
  const at = (k) => { const w = fresh(); return w && k in w ? w[k] : Route.read().get(k); };
  /** Another place in the same presentation; null takes a word out of the address. `again` takes the place of the present entry of the history. */
  function nav(o, again) {
    wish = { ...fresh(), ...o }; wished = performance.now(); const p = patch(find(PLACE, 1)(now()) ?? map({}), wish);
    return emit(again ? find(NAVIGATE, 4)(kw('viewer'), p, kw('app.main.router/replace'), true) : find(NAVIGATE, 2)(kw('viewer'), p));
  }

  // ---- What is played --------------------------------------------------------------------------------------------------------
  let kept = { file: null, pages: [], screens: [] }, plain = false, leaving = null; // kept: what is shown while the engine fetches the file (again); plain: the address named no screen to begin with; leaving: {what, since}, what was played before another page was asked for
  const playing = () => Engine.loaded() && !!S('viewer'), pageOf = (id = at('page-id')) => (playing() && isId(id) ? get(S('viewer'), 'pages', uuid(id)) : null);
  const inside = () => Route.kind() === 'show';
  function file() {
    if (!inside()) return { ...Engine.file(), projectName: '' }; const f = playing() ? get(S('viewer'), 'file') : null, p = f && get(S('viewer'), 'project');
    if (f) kept.file = { id: String(get(f, 'id')), name: get(f, 'name') ?? '', team: String(get(p, 'team-id') ?? S('current-team-id') ?? ''), project: String(get(p, 'id') ?? ''), projectName: get(p, 'name') ?? '' };
    return kept.file ?? { id: at('file-id') ?? '', name: '', team: '', project: '', projectName: '' };
  }
  function pages() {
    if (!inside()) return Engine.pages(); const f = playing() ? get(S('viewer'), 'file') : null, cur = at('page-id');
    if (f) kept.pages = list(get(f, 'data', 'pages')).map((id) => ({ id: String(id), name: get(S('viewer'), 'pages', id, 'name') ?? '' })); return kept.pages.map((p) => ({ ...p, current: p.id === cur }));
  }
  let framesOf = null, places = new Map(); // places: which screen a frame is
  /** The engine counts the frames as they lie over each other. People read them as they lie on the page: row by row, from left to right. A frame is in a row when the middle of either lies beside the other. */
  function rows(all) {
    const left = [...all].sort((a, b) => a.y - b.y || a.x - b.x), out = [];
    while (left.length) { const top = left[0], mid = (f) => f.y + f.h / 2, beside = left.filter((f) => f === top || mid(f) <= top.y + top.h || mid(top) >= f.y), end = Math.min(...beside.map((f) => f.y + f.h)), row = beside.filter((f) => f === top || f.y < end); out.push(...row.sort((a, b) => a.x - b.x || a.y - b.y)); for (const f of row) left.splice(left.indexOf(f), 1); } return out;
  }
  /** The screens of the page, in the order they are played; `nth` is the number the engine has for one. While a page is on its way: those of before. */
  function screens() {
    const all = get(pageOf(), 'frames'); if (!all || all === framesOf) return kept.screens; framesOf = all;
    kept.screens = rows(framesIn(all)); places = new Map(kept.screens.map((f, i) => [f.id, i])); return kept.screens;
  }
  const framesIn = (all) => list(all).map((f, nth) => ({ nth, id: String(get(f, 'id')), name: get(f, 'name') ?? '', x: get(f, 'selrect', 'x') ?? 0, y: get(f, 'selrect', 'y') ?? 0, w: get(f, 'selrect', 'width') ?? 1, h: get(f, 'selrect', 'height') ?? 1 }));
  /** Which screen is shown, from 0. Before the engine has said it, the one the address begins with. */
  function index() { const n = parseInt(at('index') ?? '', 10), all = screens(); if (n >= 0) { const i = all.findIndex((f) => f.nth === n); return i < 0 ? all.length : i; } return places.get(at('frame-id')) ?? Math.max(0, all.findIndex((f) => !f.nth)); }
  const frame = () => { const all = get(pageOf(), 'frames'); return all ? list(all)[screens()[index()]?.nth] ?? null : null; };
  /** What the engine shows in place of the player: 'lost' (there is no such file or page), 'broken', or null. It has no other sign for this. */
  const crashed = () => { const q = (s) => document.querySelector('#app ' + s); if (q('.main_ui_static__main-message')) return q('.main_ui_static__buttons-container') ? 'failed' : q('.main_ui_static__sign-info') ? 'broken' : 'lost'; return !q(':is(.main_ui_static__dialog, .main_ui_static__dialog-login)') ? null : Route.read().get('page-id') ? 'page' : 'lost'; }; // it asks for a sign-in or for access when the page is gone, although the file is there
  /** 'loading', 'ready', 'empty' (a page without frames), 'screen' (that screen is not there), 'page' (that page is not there), 'lost': not there, or not for this person, 'broken': the server failed, 'failed': the player did. */
  function state() {
    if (!Engine.loaded()) return 'loading'; const bad = S('exception'); if (bad) { const t = word(get(bad, 'type')); return ['not-found', 'authentication', 'authorization'].includes(t) ? 'lost' : ['bad-gateway', 'service-unavailable', 'server-error'].includes(t) ? 'broken' : 'failed'; } if (!isId(at('file-id'))) return 'lost'; const no = crashed(); if (no) return no; if (!playing()) { plain = at('index') == null && at('frame-id') == null; return gaveUp ? 'broken' : 'loading'; }
    if (leaving && S('viewer') === leaving.what && performance.now() - leaving.since < 3000) return 'loading'; leaving = null;
    if (at('page-id') == null) return list(get(S('viewer'), 'file', 'data', 'pages')).length ? 'loading' : 'lost'; if (!pageOf()) return 'page'; const n = screens().length; return !n ? 'empty' : index() >= n ? 'screen' : 'ready';
  }

  // ---- From screen to screen ----------------------------------------------------------------------------------------------------
  let begin = null, chosen = null; // begin: the screen this page began with; chosen: the flow that was picked
  function goTo(i) { if (!(i >= 0 && i < screens().length)) return false; emit((s) => patch(s, { 'viewer-overlays': vec([]), 'viewer-animations': null }), find(CLOSE, 0)()); return nav({ index: String(screens()[i].nth), 'frame-id': null }); }
  const step = (n) => state() === 'ready' && goTo(index() + n), next = () => step(1), prev = () => step(-1), first = () => goTo(0), last = () => goTo(screens().length - 1);
  /** Back can lead to the address the presentation came in with, which names no screen: the engine then draws nothing. It gets its screen, without another entry in the history. */
  const named = () => at('index') != null || nav({ index: String(screens()[index()].nth) }, true);
  const goToFrame = (id) => { screens(); return places.has(id) && goTo(places.get(id)); };
  const flowsOf = (page) => { const m = get(page, 'flows'); return m ? list(core('vals', m)).map((f) => ({ id: String(get(f, 'id')), name: get(f, 'name') ?? '', frame: String(get(f, 'starting-frame') ?? '') })).sort(byName) : []; };
  /** The flows of the page whose first frame is a screen. */
  const flows = () => { const all = flowsOf(pageOf()); screens(); return all.filter((f) => places.has(f.frame)); };
  /** The flow that is played, or null: the presentation began at another screen. */
  const flow = () => { const all = flows(); return all.find((f) => f.id === chosen) ?? all.find((f) => f.frame === begin) ?? null; };
  function startFlow(id) { const f = flows().find((x) => x.id === id); if (!f) return false; chosen = id; begin = f.frame; return goToFrame(f.frame); }
  /** Back to where it began. */
  const again = () => goToFrame(flow()?.frame ?? begin) || first();
  /** Another page. For the engine this is a presentation anew. */
  function openPage(id) {
    if (id === at('page-id') || !pages().some((p) => p.id === id)) return false; const page = pageOf(id), some = rows(framesIn(get(page, 'frames'))), start = flowsOf(page).find((f) => some.some((s) => s.id === f.frame))?.frame ?? null; begin = chosen = null; if (playing()) leaving = { what: S('viewer'), since: performance.now() };
    if (!some.length) { local({ 'zoom-type': null }); zoomed = false; } return nav({ 'page-id': id, index: String((some.find((s) => s.id === start) ?? some[0])?.nth ?? 0), 'frame-id': start ?? some[0]?.id ?? null, ...(some.length ? {} : { zoom: null }) }); // without screens the engine fails when it has to fit one
  }

  // ---- Zoom -------------------------------------------------------------------------------------------------------------------------
  const zoom = () => (Engine.loaded() && S('viewer-local', 'zoom')) || 1, zoomType = () => (Engine.loaded() ? word(S('viewer-local', 'zoom-type')) : null), zooming = (n) => state() === 'ready' && emit(find(V + n, 0));
  const zoomIn = () => zooming('increase_zoom'), zoomOut = () => zooming('decrease_zoom'), isFull = () => !!document.fullscreenElement;
  function zoomTo(z) { if (state() !== 'ready') return false; local({ zoom: z, 'zoom-type': null }); return at('zoom') == null || nav({ zoom: null }, true); }
  /** The engine fits a screen into the size it has noted. It gets a little less, so that the screen has air around it. */
  function fitting(how, gap) {
    const n = section(), other = fresh(); if (!n || state() !== 'ready') return false; local({ 'viewport-size': map({ width: Math.max(40, n.offsetWidth - gap), height: Math.max(40, n.offsetHeight - gap) }) });
    return emit(find(V + 'zoom_to_' + how, 0)) && (!other || nav({ zoom: how }, true)); // the engine writes the zoom into the address as it knows it, without what was asked a moment ago
  }
  const fit = () => fitting('fit', isFull() ? 0 : 64), fill = () => fitting('fill', 12); // 12: the scroll bar
  /** After the stage got another size. The engine hears of that by itself, but fits nothing again. */
  const refit = () => { const how = zoomType(); return how === 'fit' ? fit() : how === 'fill' ? fill() : false; };

  // ---- Links and comments ---------------------------------------------------------------------------------------------------------------
  /** Whether the links of the design are lit all the time. Otherwise they light up for a moment after a click beside one. */
  const lit = () => at('interactions-mode') === 'show', light = (yes) => { const m = yes ? 'show' : 'show-on-click'; local({ 'interactions-mode': kw(m), 'show-interactions': !!yes }); return nav({ 'interactions-mode': m }, true); };
  const talking = () => at('section') === 'comments', talk = (yes) => talking() === !!yes || (emit((s) => patch(s, { 'viewer-overlays': vec([]) })) && nav({ section: yes ? 'comments' : 'interactions' }, true));
  let boundsOf = null, bounds = null;
  /** The part of the page that is drawn for a screen: with its shadow and what else stands out. */
  function drawn() { const f = frame(); if (!f) return null; if (f !== boundsOf) { const b = find(BOUNDS, 3)(get(pageOf(), 'objects'), f, map({ 'ignore-margin?': false })); boundsOf = f; bounds = { x: get(b, 'x'), y: get(b, 'y'), w: get(b, 'width'), h: get(b, 'height') }; } return bounds; }
  /** Where the screen lies in the window, in the form of `Engine.view()`; `Engine.toScreen(p, view)` and `Engine.toPage(p, view)` take it. Null while nothing is played. */
  function view() { const n = state() === 'ready' ? document.querySelector('.main_ui_viewer__viewer-wrapper') : null, b = n && drawn(); if (!b) return null; const r = n.getBoundingClientRect(); return { ...b, zoom: zoom(), left: r.left, top: r.top, width: r.width, height: r.height }; }
  /** Where the screen was clicked to write a comment, or null. `Engine.talk.taken()` when it is dealt with. The engine counts from the corner of the frame, but what is drawn begins where its shadow does. */
  function asked() { const p = Engine.talk.asked(), f = frame(), b = p && f && drawn(); if (!b) return null; const all = list(get(f, 'points')), low = (k, or) => (all.length ? Math.min(...all.map((q) => get(q, k))) : or); return { x: p.x - low('x', b.x) + b.x, y: p.y - low('y', b.y) + b.y }; }
  /** Which screen a thread of comments of this page stands on. Null: beside all of them. */
  function screenOf(t) {
    const objects = get(pageOf(), 'objects'), all = screens(); if (!objects) return null;
    for (let id = t.frame, n = 0; id && id !== ROOT && n < 99; id = String(get(objects, uuid(id), 'parent-id') ?? ROOT), n++) { const f = all[places.get(id)]; if (f) return t.x >= f.x && t.y >= f.y && t.x <= f.x + f.w && t.y <= f.y + f.h ? places.get(id) : null; } return null;
  }
  /** Runs `fn` when the screen lies somewhere else in the window. The player follows its state a moment later, so it runs twice. Returns a function that stops it. */
  function hear(fn) {
    let late = 0; const soon = () => { fn(); clearTimeout(late); late = setTimeout(fn, 90); }, scrolled = (e) => { if (e.target?.id === 'viewer-section') fn(); }, off = Engine.on('stage place viewer', soon);
    document.addEventListener('scroll', scrolled, true); addEventListener('resize', soon); return () => { off(); clearTimeout(late); document.removeEventListener('scroll', scrolled, true); removeEventListener('resize', soon); };
  }

  // ---- Pictures of the screens --------------------------------------------------------------------------------------------------------------
  // The engine draws every screen of a page small, for a strip that we do not show, whenever it has nothing else to do.
  let strip = null, watcher = null, items = null;
  /** The drawing of a screen, or null when it is not there yet. It belongs to the engine: take a copy. The slice 'pictures' tells when more of them are there. */
  function picture(i) {
    const n = document.querySelector('.main_ui_viewer_thumbnails__viewer-thumbnails'); if (n !== strip) { watcher?.disconnect(); strip = n; items = null; if (n) { watcher = new MutationObserver(() => { items = null; changed('pictures'); }); watcher.observe(n, { childList: true, subtree: true }); } }
    items ??= n ? [...n.querySelectorAll('.main_ui_viewer_thumbnails__thumbnail-item')] : []; return items[screens()[i]?.nth]?.querySelector('.main_ui_viewer_thumbnails__thumbnail-preview svg') ?? null;
  }

  // ---- Who may do what, and the links to share ----------------------------------------------------------------------------------------------------
  /** {edit, admin, owner, team, signed, link: came through a shared link, comment}. In a file as well as in a presentation. */
  function rights() {
    if (!Engine.loaded()) return { edit: false, admin: false, owner: false, team: false, signed: false, link: false, comment: false }; const p = inside() ? get(S('viewer'), 'permissions') : deref(find(RIGHTS, 0)), is = (k) => get(p, k) === true, link = word(get(p, 'type')) === 'share-link';
    const signed = !!S('profile', 'id') && String(S('profile', 'id')) !== ROOT, edit = inside() ? is('can-edit') : Engine.canEdit(); return { edit, admin: is('is-admin'), owner: is('is-owner'), team: !!p && !link, signed, link, comment: !!p && !link && signed };
  }
  /** Whether `links()` has all of them. Not when the presentation began without asking the server for the file. */
  const allLinks = () => inside() && whole === file().id;
  /** The links that were made for this file. The engine only knows them in a presentation; elsewhere the list is what `setLinks` was given. */
  const links = () => { const own = file().id; return (Engine.loaded() ? list(S('share-links')) : []).filter((l) => !get(l, 'file-id') || String(get(l, 'file-id')) === own).map((l) => ({ id: String(get(l, 'id')), pages: list(get(l, 'pages')).map(String), comment: get(l, 'who-comment') === 'all', inspect: get(l, 'who-inspect') === 'all', owner: get(l, 'owner-id') ? String(get(l, 'owner-id')) : null })); };
  function setLinks(all) {
    const was = new Map(list(S('share-links')).map((l) => [String(get(l, 'id')), l])), own = file().id, who = (yes) => (yes ? 'all' : 'team');
    return emit((s) => patch(s, { 'share-links': vec(all.map((l) => was.get(l.id) ?? map({ id: uuid(l.id), 'file-id': isId(own) ? uuid(own) : null, pages: setOf((l.pages ?? []).map(uuid)), 'who-comment': who(l.comment), 'who-inspect': who(l.inspect), 'owner-id': l.owner ? uuid(l.owner) : null }))) }));
  }

  // ---- Coming and going -----------------------------------------------------------------------------------------------------------------------------
  /** Fills the screen with this window, or gives it back. */
  async function full(yes) {
    try { if (!yes) { if (isFull()) await document.exitFullscreen(); } else if (!isFull()) await document.documentElement.requestFullscreen(); } catch (e) { say(e); return false; }
    return !Engine.loaded() || !S('viewer-local') || local({ 'fullscreen?': isFull() }); // the engine ends a full screen that it does not know about
  }
  // The engine has one renderer, for the canvas of the editor and for the player, and the player does not give it back when it goes: the canvas of the file would stay
  // empty. The editor takes it in the very moment the address changes, so it has to be free before that.
  let given = true, going = false; // given: the renderer is free again
  /** Frees the renderer. False while the player is still drawing: to stop it then would leave it stuck. Only an idle renderer takes an order to draw, which is how one can tell. */
  function give() { if (find(LIVE, 0)) { find(ASK, 1)('studio'); if (find(FRAME, 0) == null || !find(CLEAR, 1)(map({ 'lose-browser-context?': false }))) return false; } return (given = true); }
  /** Leaves the presentation: go() changes the address. */
  async function leave(go) { if (going) return; going = true; try { if (isFull()) { await full(false); await wait(150); } for (let n = 0; n < 60 && !give(); n++) await wait(25); } finally { going = false; } go(); }
  /** The address is that of something else now. Whoever left in another way than through leave() gets the page anew when the editor has the renderer already. */
  async function left() { stock = null; for (let n = 0; !given && n < 60 && !document.getElementById('render') && Route.kind() !== 'show'; n++) if (!give()) await wait(25); if (!given && Route.kind() !== 'show') location.reload(); }
  addEventListener('popstate', () => { if (!given && Route.kind() !== 'show') give(); }, true); // the arrow back of the window: before the engine hears of it
  /** Puts right what the engine leaves as it is when a page arrives. Called once for each of them, when it can be played; false when the player is not there yet. */
  function settle() {
    if (state() !== 'ready' || !section()) return false; given = false; const start = flows()[0]?.frame ?? null, from = at('frame-id'); screens();
    begin = from && places.has(from) ? from : start ?? screens()[0].id; if (plain || (from && !places.has(from))) goToFrame(begin); plain = false;
    if (at('section') === 'inspect') nav({ section: 'interactions' }, true); if (lit()) light(true); // the word in the address alone lights nothing
    if (zoomType() === 'fill' || at('zoom') === 'fill') fill(); else if (zoomType() === 'fit' || at('zoom') != null || !zoomed) fit(); zoomed = true; return true;
  }
  let zoomed = false, opening = false; // zoomed: this presentation has a zoom already, and it goes along from page to page
  /** The frame a presentation begins with: the chosen one, else where the first flow starts. */
  function startFrame() { const id = Engine.selection()[0], top = id && (Engine.parents(id).at(-1) ?? id), s = top && raw(top); return s && word(get(s, 'type')) === 'frame' && !get(s, 'hide-in-viewer') ? top : Engine.flow.flows().find((f) => f.title != null && !get(raw(f.frame), 'hide-in-viewer'))?.frame ?? null; }
  /**
   * Plays the file that is open, in this window. Everything is saved first. When that does not work, 'unsaved' is told with a function that goes on without it; 'saving' when it takes a while.
   * `frame`: the screen to begin with, `page` when it is on another one.
   */
  async function open({ page, frame, anyway } = {}) {
    if (opening || Route.kind() !== 'editor' || !Engine.ready()) return false; opening = true;
    try {
      const f = Engine.file(), from = page ?? String(S('current-page-id')), start = frame ?? (from === String(S('current-page-id')) ? startFrame() : null), gone = () => Engine.file().id !== f.id || Route.kind() !== 'editor';
      stock = whole = null; const earlier = !!Engine.versions.looking(); if (earlier) { Engine.versions.done(); if (!(await until(() => !Engine.versions.looking()))) return false; }
      if (frame && Engine.canEdit() && get(raw(start), 'hide-in-viewer')) change([start], (s) => patch(s, { 'hide-in-viewer': null })); // it lay in another frame once
      if (!anyway) {
        if (Engine.editing()) { Engine.useTool('move'); await wait(120); } emit(kw('app.main.data.persistence/force-persist')); // a text is stored when its editor closes
        let saved = false; for (let i = 0; i < (Engine.saveState() === 'error' ? 20 : 100) && !saved; i++) { await wait(i ? 100 : 40); saved = Engine.clean(); if (i === 8 && !saved) tell('saving'); }
        if (gone()) return false; if (!saved) { tell('unsaved', () => open({ page: from, frame: start, anyway: true })); return false; }
      }
      kept = { file: { ...f, projectName: '' }, pages: Engine.pages().map((p) => ({ id: p.id, name: p.name })), screens: [] }; framesOf = null; places = new Map(); begin = chosen = leaving = null; zoomed = false;
      if (!anyway && !earlier) stock = gather(); // without what was not saved, and while the file comes back from an earlier version, the server has it
      if (S('viewer-local')) local({ zoom: 1, 'zoom-type': null, 'interactions-mode': kw('show-on-click'), 'show-interactions': false, 'fullscreen?': false }); // it remembers the last presentation
      return emit(find(VIEW, 99)(...[[kw('page-id'), uuid(from)], start ? [kw('frame-id'), uuid(start)] : [], [kw('app.main.router/new-window'), false]].flat()));
    } finally { opening = false; }
  }
  /** Back to the file, on the page that was shown. Whoever came through a link has no file to go back to. */
  const back = () => leave(() => { const f = file(); if (!f.id || !f.team || rights().link) return Route.go('recents'); Route.file({ team: f.team, file: f.id, page: pages().find((p) => p.current)?.id }); });

  return { state, file, pages, screens, index, goTo, named, goToFrame, next, prev, first, last, flows, flow, startFlow, again, openPage, zoom, zoomType, zoomIn, zoomOut, zoomTo, fit, fill, refit, lit, light, talking, talk, view, asked, screenOf, hear, picture, rights, links, allLinks, setLinks, full, isFull, settle, open, back, leave, left };
})();
