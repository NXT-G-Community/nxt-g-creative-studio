// Comments and the versions of a file: `Engine.talk` and `Engine.versions`. The engine keeps the threads and the messages
// in its state, and that is where they are read. Its own events for writing them end in messages of its own when the
// server says no, so the server is asked here, through the engine's connection, and the answer goes into the same state.
{
  const { get, S, kw, event, emit, find, core, map, list, word, vec, setOf, uuid, deref, now, raw, objects, fileOf, point, changed, slice, needs, started, say, DW, DATA } = Engine._, { ROOT } = Engine;
  const CMD = '$app$main$repo$cmd_BANG_', POINT = '$app$common$geom$point$', AT = '$app$common$types$shape_tree$get_frames_by_position', FEATURES = '$app$main$features$get_enabled_features', LIVE = '$app$main$refs$workspace_wasm_modifiers', MOVE = 'comments$update_comment_thread_position', FOLLOW = 'comments$frame_pin_transform';
  needs(CMD, POINT + 'point', POINT + 'transform', AT, FEATURES, LIVE, DATA + 'comments$close_thread', DATA + 'team$fetch_members', '$cljs$core$ex_data', ...[MOVE, FOLLOW, 'viewport$update_viewport_position', 'pages$initialize_page', 'versions$exit_preview', 'versions$initialize_version', 'undo$reinitialize_undo'].map((n) => DW + n));
  slice('talk', (s) => get(s, 'comment-threads')); slice('answers', (s) => get(s, 'comments')); slice('spot', (s) => get(s, 'comments-local', 'draft')); slice('preview', (s) => get(s, 'workspace-global', 'preview-id')); slice('members', (s) => get(get(s, 'teams'), get(s, 'current-team-id'), 'members'));

  const wait = (ms) => new Promise((r) => setTimeout(r, ms)), until = async (fn, tenths = 600) => { for (let i = 0; i < tenths; i++) { if (fn()) return true; await wait(100); } return !!fn(); }, here = () => S('current-file-id'), fileId = () => String(here() ?? ''), ms = (d) => (d == null ? 0 : Number(d.valueOf())), P = (p) => find(POINT + 'point', 2)(p.x, p.y);
  /** The engine's data `m` with the value at `path` given to fn. Keys are words, or ids of the engine. */
  function at(m, [k, ...rest], fn) { const key = typeof k === 'string' ? kw(k) : k, was = get(m, key); return core('assoc', m ?? map({}), key, rest.length ? at(was, rest, fn) : fn(was)); }
  const without = (m, key) => (m == null ? m : core('dissoc', m, key));
  /** Asks the server. Resolves with the engine's own data. Refuses with an Error whose `code` is a word of the server, or 'offline'. */
  const ask = (name, params) => new Promise((done, no) => {
    const bad = (e) => { const d = core('ex_data', e), type = word(get(d, 'type')); no(Object.assign(new Error(`${name}: ${type ?? e?.message ?? e}`), { code: ['offline', 'bad-gateway', 'service-unavailable', 'gateway-error'].includes(type) ? 'offline' : word(get(d, 'code')) ?? type ?? '' })); };
    try { find(CMD, 2).$cljs$core$IFn$_invoke$arity$2$(kw(name), map(params)).subscribe({ next: done, error: bad, complete: () => done(null) }); } catch (e) { no(e); }
  });

  // ---- People ----------------------------------------------------------------------------------------------------------
  const photo = (id) => (id ? new URL('assets/by-id/' + id, document.baseURI).href : null), person = (id, o, pre = '') => ({ id: String(id), name: get(o, pre + 'fullname') ?? get(o, 'name') ?? '', photo: photo(get(o, pre + 'photo-id')) });
  const me = () => { const p = S('profile'); return p ? person(get(p, 'id'), p) : null; }, mates = () => get(S('teams'), S('current-team-id'), 'members');
  /** Someone by the engine's id. Who left the team has no name any more. */
  function known(id) { if (!id) return null; const o = get(S('profiles'), id) ?? list(mates()).find((m) => String(get(m, 'id')) === String(id)) ?? (String(get(S('profile'), 'id')) === String(id) ? S('profile') : null); return person(id, o); }
  const author = (o) => (get(o, 'owner-fullname') ? person(get(o, 'owner-id'), o, 'owner-') : known(get(o, 'owner-id')) ?? { id: '', name: '', photo: null });
  const plainName = (n) => n.replace(/[\[\]()]/g, '').trim(); // these signs mark a mention
  /** Who can be mentioned: everybody in the team but this person. */
  const people = () => { const own = me()?.id; return list(mates()).map((m) => { const p = person(get(m, 'id'), m); return { ...p, name: plainName(p.name), email: get(m, 'email') ?? '' }; }).filter((p) => p.id !== own && p.name).sort((a, b) => a.name.localeCompare(b.name)); };

  // ---- Words -----------------------------------------------------------------------------------------------------------
  // A mention is kept as @[Full name](id). People see and type @Full name.
  const MOST = 750, MENTION = /@\[([^\]]*)\]\(([^)]*)\)/g;
  /** The text in pieces: [{text, who: id | null}]. */
  function parts(content) { const out = []; let from = 0; for (const m of content.matchAll(MENTION)) { if (m.index > from) out.push({ text: content.slice(from, m.index), who: null }); out.push({ text: '@' + m[1], who: m[2] }); from = m.index + m[0].length; } if (from < content.length) out.push({ text: content.slice(from), who: null }); return out; }
  const plain = (content) => parts(content).map((p) => p.text).join('');
  /** Text as it was typed, the way it is kept. `picked` is {name: id} of those chosen while typing; a full name of the team counts too. */
  function encode(text, picked = {}) {
    const names = new Map(people().map((p) => [p.name, p.id])); for (const [n, id] of Object.entries(picked)) names.set(plainName(n), id);
    const all = [...names.keys()].filter(Boolean).sort((a, b) => b.length - a.length).map((n) => n.replace(/[.*+?^${}|\\/]/g, '\\$&')), found = new Set();
    const content = all.length ? text.trim().replace(new RegExp(`@(${all.join('|')})(?![\\p{L}\\p{N}])`, 'gu'), (_, n) => { found.add(names.get(n)); return `@[${n}](${names.get(n)})`; }) : text.trim(); return { content, mentions: setOf([...found].map(uuid)) };
  }
  /** How many letters still fit. Below zero the server would refuse it. */
  const room = (text, picked) => MOST - encode(text, picked).content.length;
  const written = (text, picked) => { const o = encode(text, picked); if (!o.content) throw new Error('nothing was written'); if (o.content.length > MOST) throw Object.assign(new Error('too long'), { code: 'too-long' }); return o; };

  // ---- Threads ---------------------------------------------------------------------------------------------------------
  function read(t) {
    const own = String(S('profile', 'id') ?? ''), content = get(t, 'content') ?? '', who = author(t), in_ = (k) => list(get(t, k)).some((id) => String(id) === own);
    return { id: String(get(t, 'id')), number: get(t, 'seqn') ?? 0, page: String(get(t, 'page-id')), frame: String(get(t, 'frame-id') ?? ROOT), ...point(get(t, 'position')), resolved: !!get(t, 'is-resolved'), unread: get(t, 'count-unread-comments') ?? 0, answers: Math.max(0, (get(t, 'count-comments') ?? 1) - 1),
      who, text: plain(content), at: ms(get(t, 'created-at')), last: ms(get(t, 'modified-at')), mine: who.id === own, yours: who.id === own || in_('participants') || in_('mentions') || content.includes(`(${own})`) };
  }
  let seen = null, seenIn = '', all = [], state = 'loading';
  /** Every thread of the file. The engine empties its own list each time it asks again; until the answer is there the last one counts. */
  function threads() { const m = S('comment-threads'), file = fileId(); if (file !== seenIn) { seenIn = file; seen = null; all = []; state = 'loading'; } if (m && m !== seen) { seen = m; all = list(core('vals', m)).filter((t) => String(get(t, 'file-id')) === file && get(t, 'position')).map(read); state = 'ready'; } return all; }
  const thread = (id) => threads().find((t) => t.id === id) ?? null, inner = (id) => get(S('comment-threads'), uuid(id));
  /** The messages of a thread, the first one first. Null until `open(id)` has brought them. */
  function messages(id) {
    const m = get(S('comments'), uuid(id)); if (!m) return null; const own = String(S('profile', 'id') ?? '');
    return list(core('vals', m)).map((c) => { const who = author(c), content = get(c, 'content') ?? '', made = ms(get(c, 'created-at')); return { id: String(get(c, 'id')), who, text: plain(content), parts: parts(content), at: made, edited: ms(get(c, 'modified-at')) - made > 1000, mine: who.id === own }; }).sort((a, b) => a.at - b.at).map((c, i) => ({ ...c, first: !i }));
  }
  /** The page has to know where its pins are: a frame that is moved takes them along. A page the file no longer has gets nothing. */
  function pinned(s, t) {
    const file = get(t, 'file-id'), page = get(t, 'page-id'), way = ['files', file, 'data', 'pages-index', page], p = get(s, ...way), is = get(p, 'comment-thread-positions', get(t, 'id')), to = get(t, 'position'); if (!p || !to) return s;
    return is && get(is, 'position', 'x') === get(to, 'x') && get(is, 'position', 'y') === get(to, 'y') && String(get(is, 'frame-id')) === String(get(t, 'frame-id')) ? s : at(s, [...way, 'comment-thread-positions', get(t, 'id')], () => map({ position: to, 'frame-id': get(t, 'frame-id') }));
  }
  const there = (s, id) => !!get(s, 'comment-threads', uuid(id));
  /** Puts what the server says about a thread into the list. While the engine has emptied that list, the whole of it is asked for: one thread alone would look like all there is. */
  const keep = (t) => { if (!t) return; writes++; if (!S('comment-threads')) return void load(); emit((s) => pinned(at(s, ['comment-threads', get(t, 'id')], () => t), t)); };
  const again = async (id) => keep(await ask('get-comment-thread', { 'file-id': here(), id: uuid(id) }));
  let loading = null, writes = 0; // writes: how often something was changed here; an answer from before that would bring the old state back
  /** Asks for all threads again. The server does not tell when somebody writes, so this is done when people look. */
  const load = () => (loading ??= (async () => {
    const file = here(); if (!file) return; threads(); if (state === 'failed') { state = 'loading'; changed('talk'); } if (!list(mates()).length) emit(find(DATA + 'team$fetch_members', 1)(S('current-team-id')));
    try { const all = async () => list(await ask('get-comment-threads', { 'file-id': file })), read = async () => { for (let k = 0; ; k++) { const before = writes, got = await all(); if (writes === before || k > 3) return got; } }, got = await read(); if (fileId() === String(file)) emit((s) => got.reduce(pinned, at(s, ['comment-threads'], () => got.reduce((m, t) => core('assoc', m, get(t, 'id'), t), map({}))))); } catch (e) { say(e); if (state === 'loading') { state = 'failed'; changed('talk'); } }
  })().finally(() => { loading = null; }));
  /** Brings the messages of a thread. */
  async function open(id) { const got = list(await ask('get-comments', { 'thread-id': uuid(id) })); emit((s) => at(s, ['comments', uuid(id)], () => got.reduce((m, c) => core('assoc', m, get(c, 'id'), c), map({})))); }
  /** These threads were read. The server keeps that for every person; the way back it does not have. */
  async function seenBy(ids) {
    ids = ids.filter((id) => thread(id)?.unread); if (!ids.length) return; writes++; emit((s) => ids.reduce((s, id) => (there(s, id) ? at(s, ['comment-threads', uuid(id), 'count-unread-comments'], () => 0) : s), s));
    try { if (ids.length === 1) await ask('update-comment-thread-status', { id: uuid(ids[0]) }); else for (let i = 0; i < ids.length; i += 500) await ask('mark-all-threads-as-read', { threads: vec(ids.slice(i, i + 500).map(uuid)) }); } catch (e) { say(e); }
  }
  /** A new thread at a point of this page. Gives its id. The presentation has no page of the editor: it says in `on` which {page, frame} it is. */
  async function start(p, text, picked, on = {}) {
    const file = here(), page = on.page ? uuid(on.page) : S('current-page-id'), position = P(p), frame = on.frame ? uuid(on.frame) : get(core('first', find(AT, 3)(objects(), position, null)), 'id') ?? uuid(ROOT), made = await ask('create-comment-thread', { 'file-id': file, 'page-id': page, 'frame-id': frame, position, ...written(text, picked) }), id = get(made, 'id');
    try { keep(await ask('get-comment-thread', { 'file-id': file, id })); } catch (e) { say(e); load(); } seenBy([String(id)]); return String(id); // the server counts one's own comment as unread; it is there; only the answer about it was lost
  }
  const quietly = (p) => p.catch(say);
  async function answer(id, text, picked) { const c = await ask('create-comment', { 'thread-id': uuid(id), ...written(text, picked) }); if (c && messages(id)) emit((s) => at(s, ['comments', uuid(id), get(c, 'id')], () => c)); else await quietly(open(id)); await quietly(again(id)); }
  async function edit(id, message, text, picked) { await ask('update-comment', { id: uuid(message), ...written(text, picked) }); await quietly(Promise.all([open(id), again(id)])); }
  /** Takes away one message, or with the first one (or without a message) the whole thread. */
  async function remove(id, message) {
    const u = uuid(id); if (message && messages(id)?.[0]?.id !== message) { await ask('delete-comment', { id: uuid(message) }); emit((s) => at(s, ['comments', u], (m) => without(m, uuid(message)))); return quietly(again(id)); }
    const t = inner(id), way = ['files', get(t, 'file-id'), 'data', 'pages-index', get(t, 'page-id')]; await ask('delete-comment-thread', { id: u }); writes++;
    emit((s) => { s = at(at(s, ['comments'], (m) => without(m, u)), ['comment-threads'], (m) => without(m, u)); return get(s, ...way, 'comment-thread-positions', u) ? at(s, [...way, 'comment-thread-positions'], (m) => without(m, u)) : s; });
  }
  async function resolve(id, yes = true) { const put = (v) => ++writes && emit((s) => (there(s, id) ? at(s, ['comment-threads', uuid(id), 'is-resolved'], () => v) : s)); put(yes); try { await ask('update-comment-thread', { id: uuid(id), 'is-resolved': yes }); } catch (e) { put(!yes); throw e; } }
  /** Puts a pin of this page somewhere else: the engine finds the frame, tells the server, and it is a step of undo for who may edit. */
  const move = (id, p) => { const t = inner(id); return !!t && !!++writes && emit(event(MOVE, t, vec([p.x, p.y]))); };
  /** Where a pin is while the frame it sits in is being dragged; otherwise null. */
  function carried(t) { const m = deref(find(LIVE, 0)), moved = m && t.frame !== ROOT ? get(m, uuid(t.frame)) : null, turn = moved && find(DW + FOLLOW, 3)(raw(t.frame), null, moved); return turn ? point(find(POINT + 'transform', 2)(P(t), turn)) : null; }

  // The engine puts a draft where the canvas was clicked while its comment tool is on. It knows what is no click: moving
  // around with Space, the end of a drag, another button. So that draft is where a new comment of ours goes, and nothing else.
  /** Where the canvas was clicked to write something, or null. `taken()` when it is dealt with. */
  const asked = () => { const d = S('comments-local', 'draft'); return d ? point(get(d, 'position')) : null; }, taken = () => emit(find(DATA + 'comments$close_thread', 0)());
  /** Moves the page so that a point can be seen with its window beside it. `zoom` when it must be closer. Nothing moves when it can be seen already. */
  function show(p, zoom) {
    let v = Engine.view(); if (!v) return false; if (zoom && zoom !== v.zoom) { emit(event('zoom$set_zoom', P(p), zoom / v.zoom)); v = Engine.view(); }
    const s = Engine.toScreen(p, v), x = s.x - v.left, y = s.y - v.top; if (!zoom && x > 16 && y > 48 && x < v.width - 340 && y < v.height - 120) return true;
    return emit(event('viewport$update_viewport_position', map({ x: () => p.x - (v.w * 0.5 - Math.min(150, v.width / 5) / v.zoom), y: () => p.y - v.h * 0.35 })));
  }
  /** Goes to a thread, also on another page. False when that did not work out. */
  async function go(id) {
    const t = thread(id); if (!t) return false; const shown = () => String(S('current-page-id') ?? '') === t.page && !!Engine.view() && Engine.ready();
    if (!shown()) { Engine.page.open(t.page); if (!(await until(shown, 60))) return false; await wait(80); } return show(t); // the engine first shows the page the way it was left
  }
  /** The wheel above something of ours that lies on the canvas still belongs to the canvas. */
  const wheel = (e) => document.getElementById('viewport-controls')?.dispatchEvent(new WheelEvent('wheel', e));
  /** So does a press of the middle button there. The engine measures from the last move it saw, so it gets one first. */
  const press = (e) => { const c = document.getElementById('viewport-controls'); if (c) for (const t of ['pointermove', 'pointerdown']) c.dispatchEvent(new PointerEvent(t, e)); };

  Engine.talk = { MOST, threads, thread, messages, me, people, room, load, open, read: seenBy, start, answer, edit, remove, resolve, move, carried, asked, taken, show, go, wheel, press, state: () => (threads(), state) };

  // ---- Versions --------------------------------------------------------------------------------------------------------
  // To look at a version the engine puts its data in the place of the file, keeps the file itself as `backup`, and writes
  // nothing as long as `preview-id` is set. We do the same, without its dialog, and with three things it leaves out: what was
  // not saved yet is saved first (it would be dropped, because the version has another number), going from one version to
  // the next keeps the first backup, and what others changed in the meantime is asked for again at the end.
  let versions = null, versionsOf = '', job = 0, phase = null, came = 0, vern = null, left = null; // phase: 'opening', 'shown', 'restoring' or 'leaving'; came: how much others had changed when it began; vern: the number of what is on the canvas; left: the page that the version does not have
  const number = () => get(fileOf(now()), 'vern'), looking = () => { const id = S('workspace-global', 'preview-id'); return id ? { id: String(id), state: phase ?? 'shown' } : null; }, allowed = () => get(deref(find('$app$main$refs$permissions', 0)), 'can-edit') !== false, step = (p) => { phase = p; changed('preview'); };
  function version(v) {
    const own = word(get(v, 'created-by')) === 'user', label = get(v, 'label') ?? '', until = ms(get(v, 'deleted-at')), lock = get(v, 'locked-by');
    return { id: String(get(v, 'id')), name: own ? label : label.startsWith('internal/repair/') ? 'Before a repair' : null, at: ms(get(v, 'created-at')), who: known(get(v, 'profile-id')), auto: !own, until: until || null, locked: !!lock && String(lock) !== String(S('profile', 'id')) };
  }
  /** The versions of this file, the newest first. Null until `fetch()` has brought them. */
  const versionList = () => (versionsOf === fileId() ? versions : null);
  async function bring() { const file = here(); if (!file) return; const got = list(await ask('get-file-snapshots', { 'file-id': file })); if (fileId() !== String(file)) return; versionsOf = String(file); versions = got.map(version).sort((a, b) => b.at - a.at); changed('versions'); }
  /** Sends what waits, and says whether everything reached the server. */
  async function saved() {
    if (Engine.editing()) { Engine.useTool('move'); await wait(120); } // a text is stored when its editor closes
    const waits = () => list(S('persistence', 'queue')).length + list(S('persistence', 'buffer')).length > 0 || Engine.saveState() !== 'saved';
    for (let i = 0; i < 200; i++) { if (!waits() && (Engine.clean() || i > 40)) return true; if (Engine.saveState() === 'error' && i > 20) return false; if (i % 10 === 0) emit(kw('app.main.data.persistence/force-persist')); await wait(100); } return false;
  }
  const unsaved = () => Object.assign(new Error('the last changes are not saved'), { code: 'unsaved' }), others = () => S('persistence', 'remote-seq') ?? 0;
  /** From here on nothing can be changed, and the file as it is now is kept. */
  function hold(id) { if (!S('workspace-versions', 'backup')) { came = others(); vern = number(); left = null; emit((s) => at(s, ['workspace-versions', 'backup'], () => fileOf(s))); } emit((s) => at(at(s, ['workspace-global', 'read-only?'], () => true), ['workspace-global', 'preview-id'], () => uuid(id))); }
  /** The engine starts the page anew and would show all of it. This way it finds the place and the zoom of now. */
  const stay = () => emit((s) => at(s, ['workspace-cache', vec([get(s, 'current-file-id'), get(s, 'current-page-id')])], () => ['edition', 'edit-path', 'selected', 'selected-pages', 'selected-pages-anchor'].reduce((m, k) => without(m, kw(k)), get(s, 'workspace-local'))));
  const redraw = () => emit(event('pages$initialize_page', here(), S('current-page-id')));
  /** Shows a version on the canvas, read-only. False when something else was asked for meanwhile. */
  async function look(id) {
    const file = here(), mine = ++job, off = () => mine !== job || fileId() !== String(file); if (!file || phase === 'restoring') return false; if (looking()?.id === id && phase === 'shown') return true;
    if (phase === 'leaving') await until(() => !looking()); if (off()) return false; if (!looking()) { if (!(await saved())) throw unsaved(); if (off()) return false; } hold(id); step('opening');
    let got; try { got = await ask('get-file-snapshot', { 'file-id': file, id: uuid(id), features: find(FEATURES, 2)(now(), S('current-team-id')) }); } catch (e) { if (!off()) done(); throw e; } if (off() || looking()?.id !== id) return false; // the engine may have ended it by itself, and then this is no preview any more
    stay(); emit((s) => at(s, ['files', file], () => got)); vern = number(); const page = S('current-page-id'); if (!get(got, 'data', 'pages-index', page)) left ??= String(page); redraw(); step('shown'); return true; // without this page the engine goes to the first one
  }
  /** Back to the file as it is. When something of others came in between, or the engine loaded the file again, what was kept is no longer the file: then it is asked for. */
  function done() {
    if (phase === 'restoring' || (phase === 'leaving' && looking())) return; job++; const back = left; left = null; if (!looking()) return; const page = S('current-page-id'); if (!page || !S('workspace-versions', 'backup')) return emit((s) => at(s, ['workspace-global'], (m) => without(without(m, kw('read-only?')), kw('preview-id'))));
    const kept = others() === came && number() === vern, mine = job; stay(); step(kept ? null : 'leaving'); emit(event(kept ? 'versions$exit_preview' : 'versions$initialize_version')); if (!kept) until(() => !looking()).then((gone) => { if (mine === job) { came = -1; step(gone ? null : 'shown'); } }); // when the file does not arrive, it can be tried again
    if (back && back !== String(page) && Engine.pages().some((p) => p.id === back)) Engine.page.open(back); load();
  }
  /** Makes the file what it was in a version. The server first keeps what is there now, as a version among its own. */
  async function restore(id) {
    const file = here(), mine = ++job, off = () => fileId() !== String(file); if (!file || !allowed() || phase === 'restoring') return false; if (phase === 'leaving') await until(() => !looking()); if (!looking()) { if (!(await saved())) throw unsaved(); if (off() || mine !== job) return false; } hold(id); step('restoring'); const out = () => { phase = null; done(); };
    try { await ask('restore-file-snapshot', { 'file-id': file, id: uuid(id) }); } catch (e) { if (e.code === 'offline') came = -1; if (!off()) out(); throw e; } if (off()) return true; // without an answer nobody knows whether it was done
    left = null; stay(); emit(event('versions$initialize_version')); await until(() => off() || !looking()); // the file is fetched anew
    if (off()) return true; if (looking()) { came = -1; step('shown'); throw Object.assign(new Error('the restored file did not arrive'), { code: 'late' }); } phase = null; emit(event('undo$reinitialize_undo')); load(); quietly(bring()); return true; // the steps of before do not fit this file
  }
  /** Saves the file as it is now as a version that stays. Gives its id. */
  async function save(name) { const file = here(); if (looking() || !(await saved())) throw unsaved(); const made = await ask('create-file-snapshot', { 'file-id': file, label: name.trim() }); await quietly(bring()); return made ? String(get(made, 'id')) : null; }
  /** A name for a version. One that the server made by itself becomes one that stays. */
  async function rename(id, name) { if (!name.trim()) return; await ask('update-file-snapshot', { 'file-id': here(), id: uuid(id), label: name.trim() }); await quietly(bring()); }
  async function removeVersion(id) { await ask('delete-file-snapshot', { 'file-id': here(), id: uuid(id) }); await quietly(bring()); }

  Engine.versions = { list: versionList, fetch: bring, save, rename, remove: removeVersion, look, looking, done, restore, can: allowed };
  started(() => Engine.on('file', () => { job++; phase = null; left = null; if (versionsOf !== fileId()) versions = null; }));
}
