// Comments: the pins over the canvas with the window of a thread (`Pins`), and the list that stands in the place of the
// right panel while the comment tool is on (`Comments`). What is open and what is being written is kept once, for both.
// The pins also stand over a presentation: `Pins.over({…})` tells them where they are, see CANVAS for what that is.
const { Comments, Pins } = (() => {
  const { icon, iconButton, cls } = Kit, talk = Engine.talk, NEW = 'new', TOOL = 'comment', SHOW = 'display-comments';
  const NEAR = 28, WIDE = 288, ROWS = 200; // pins closer than this are one; the width of the window; so many threads are listed at first
  const kept = (() => { try { return JSON.parse(localStorage.getItem('nx-comments')) ?? {}; } catch { return {}; } })(), opt = { mine: !!kept.mine, unread: !!kept.unread, resolved: !!kept.resolved };
  const choose = (v) => { Object.assign(opt, v); try { localStorage.setItem('nx-comments', JSON.stringify(opt)); } catch { /* private window */ } redraw(); };
  let open = null, draft = null, editing = null, held = null, mention = null, busy = false, lost = false, eager = null, turn = 0; // open: a thread; draft: the point of a new one; editing: a message; held: {id, x, y}, a pin that is being dragged; lost: the answers did not arrive; eager: the thread that was opened with the keyboard, which goes on in its field
  /**
   * What the pins stand on. visible(): they can be seen; writes(): a click starts a new one, off() ends that; page() and view(): where it is, view like Engine.view(); shows(t, page): a thread is on what is shown now, among(t): and which count for previous and next;
   * asked(), start(p, text, picked): a new one; go(id) brings its place on screen; beside(event): a click that closes what is open; moves: this is the canvas, where pins can be dragged and the page moves; moved(names): another place is shown; hear(fn): fn runs when it lies elsewhere.
   */
  const CANVAS = {
    moves: true, visible: () => Engine.ready() && !Engine.versions.looking() && (Engine.tool() === TOOL || Engine.option(SHOW)), writes: () => Engine.tool() === TOOL, off: () => Engine.useTool('move'), page: () => Engine.pages().find((p) => p.current)?.id, view: () => Engine.view(), shows: (t, page) => t?.page === page, among: () => true,
    asked: () => talk.asked(), start: (p, words, who) => talk.start(p, words, who), go: (id) => talk.go(id), wheel: (e) => talk.wheel(e), beside: (e) => Engine.tool() !== TOOL && e.composedPath().some((n) => n.id === 'viewport-controls'), moved: (names) => names.has('page'), hear: (fn) => Engine.on('view zoom', fn), tool: 'tool', place: 'file page panels',
  };
  let ground = CANVAS;
  const typed = new Map(), picked = {}; // what is written and not sent yet, by thread or message; who was mentioned in it, by name

  // ---- Words and faces -----------------------------------------------------------------------------------------------
  const day = (t) => new Date(t).setHours(0, 0, 0, 0), date = (t) => Kit.date(t, { day: 'numeric', month: 'short' }), full = (t) => `${Kit.date(t, { day: 'numeric', month: 'long', year: 'numeric' })}, ${Kit.time(t)}`;
  function ago(t) { const s = (Date.now() - t) / 1000, days = Math.round((day(Date.now()) - day(t)) / 864e5); return s < 60 ? 'Just now' : s < 3600 ? `${Math.floor(s / 60)} min ago` : s < 43200 || !days ? `${Math.floor(s / 3600)} h ago` : days === 1 ? 'Yesterday' : date(t); }
  const named = (p) => p?.name || 'Someone', many = (n, one, more) => `${n} ${n === 1 ? one : more}`, face = (p) => Kit.face(p);

  // ---- Asking the server -----------------------------------------------------------------------------------------------
  const WHY = { offline: 'The server did not answer. Try again.', 'max-quote-reached': 'This file has as many comments as the server allows.', 'too-long': `A comment can have ${talk.MOST} letters. This one is too long.`, 'object-not-found': 'This comment is no longer there.' };
  /** Does one thing at a time. False, and a message, when it did not work. */
  async function does(fn, no) { if (busy) return false; busy = true; redraw(); try { await fn(); return true; } catch (e) { console.warn('[Studio]', e?.message ?? e); Kit.toast(WHY[e?.code] ?? no, { bad: true }); if (e?.code === 'object-not-found') talk.load(); return false; } finally { busy = false; redraw(); } }
  let asked = 0, fileOf = '';
  /** What was written in one file, and who was mentioned there, does not go along to the next. */
  const another = () => { const f = Engine.file().id; if (!f || f === fileOf) return; fileOf = f; typed.clear(); for (const k of Object.keys(picked)) delete picked[k]; asked = 0; };
  /** The server does not tell when others write, so we ask now and then, but only while comments can be seen. */
  const fresh = (calm = 10000) => { if (document.hidden || !visible() || Date.now() - asked < calm) return; asked = Date.now(); talk.load(); if (open) bring(open); };

  // ---- Which threads, and in which order ---------------------------------------------------------------------------------
  const here = () => ground.page(), wanted = (t) => t.id === open || ((!opt.mine || t.yours) && (opt.resolved || !t.resolved)), later = (a, b) => (opt.unread && !!b.unread - !!a.unread) || b.last - a.last || b.number - a.number;
  const visible = () => ground.visible();

  // ---- Opening and closing -------------------------------------------------------------------------------------------------
  const field = () => box.querySelector('.write textarea'), focus = () => setTimeout(() => field()?.focus()), text = (id) => typed.get(id) ?? '';
  /** Closes what is open. A new comment with something in it is only given up when that is meant; an answer waits until the thread is opened again. */
  async function leave() {
    if (draft && text(NEW).trim() && !(await Kit.ask({ title: 'Discard this comment?', body: 'What you wrote will be lost.', yes: 'Discard', danger: true }))) { focus(); return false; }
    if (draft) typed.delete(NEW); draft = open = editing = mention = null; redraw(); return true;
  }
  async function bring(id) { try { await talk.open(id); if (open !== id) return; lost = false; talk.read([id]); } catch (e) { console.warn('[Studio]', e?.message ?? e); if (open === id) { lost = true; redraw(); } } }
  async function show(id, keyed) { if (open === id) return; if (!(await leave()) || !talk.thread(id)) return; open = id; eager = keyed ? id : null; lost = false; redraw(); bring(id); }
  /** Goes to a thread, on whatever page it is, and opens it. */
  async function visit(id, keyed) {
    const mine = ++turn; if (!talk.thread(id) || (open !== id && !(await leave()))) return; let there = false; try { there = await ground.go(id); } catch (e) { console.warn('[Studio]', e); }
    if (mine !== turn) return; if (!there) return Kit.toast('This comment could not be shown.', { bad: true }); show(id, keyed);
  }

  // ---- Writing ---------------------------------------------------------------------------------------------------------------
  const fill = (id, t) => { const n = box.querySelector(`[data-write="${id}"] textarea`); if (n) { n.value = t; n.dispatchEvent(new Event('input')); } };
  async function send(id) {
    const words = text(id), to = draft; if (busy || !words.trim()) return; if (talk.room(words, picked) < 0) return Kit.toast(WHY['too-long'], { bad: true });
    if (id === NEW) { if (await does(() => ground.start(to, words, picked), Engine.canEdit() ? 'The comment was not sent. Try again.' : 'The comment was not sent. You may not be allowed to write here.')) { typed.delete(NEW); if (draft === to) draft = null; redraw(); } return; }
    if (editing === id) { const thread = open; if (await does(() => talk.edit(thread, id, words, picked), 'The change was not saved. Try again.')) { typed.delete(id); if (editing === id) editing = null; redraw(); } return; }
    fill(id, ''); typed.delete(id); if (!(await does(() => talk.answer(id, words, picked), 'The answer was not sent. Try again.')) && !text(id)) { typed.set(id, words); fill(id, words); } // nothing that was written is lost
  }
  /** Looks for a name behind an @ before the caret: @an, also @ann ex. */
  function seek(id, input) {
    const before = input.value.slice(0, input.selectionStart), m = /(^|\s)@([^@\n]{0,40})$/.exec(before), q = m?.[2].toLowerCase(); mention = null; if (!m) return; const all = talk.people(); if (/\s$/.test(q) && all.some((p) => p.name.toLowerCase() === q.trimEnd())) return;
    const found = all.filter((p) => p.name.toLowerCase().split(/\s+/).some((w, i, a) => a.slice(i).join(' ').startsWith(q)) || (q && p.email.toLowerCase().startsWith(q))).slice(0, 5); if (found.length) mention = { id, input, from: before.length - q.length - 1, to: before.length, found, on: 0 };
  }
  function insert(m, p) { const v = m.input.value, a = `${v.slice(0, m.from)}@${p.name} `; picked[p.name] = p.id; m.input.value = a + v.slice(m.to).replace(/^ /, ''); m.input.setSelectionRange(a.length, a.length); m.input.dispatchEvent(new Event('input')); mention = null; const n = m.input; setTimeout(() => n.focus()); }
  function keys(e, id) {
    if (e.isComposing) return; const m = mention?.id === id ? mention : null, take = () => { e.preventDefault(); redraw(); };
    if (m && (e.key === 'ArrowDown' || e.key === 'ArrowUp')) { m.on = (m.on + (e.key === 'ArrowDown' ? 1 : -1) + m.found.length) % m.found.length; return take(); }
    if (m && ((e.key === 'Enter' && !e.shiftKey) || e.key === 'Tab')) { insert(m, m.found[m.on]); return take(); } if (m && e.key === 'Escape') { mention = null; return take(); }
    if (e.key === 'Enter' && !e.shiftKey) { e.preventDefault(); send(id); } else if (e.key === 'Escape') { e.preventDefault(); escape(); }
  }
  /** A field to write in, with who can be mentioned above it. */
  function write(id, hint, { focus: now, label = 'Send' } = {}) {
    const t = text(id), m = mention?.id === id ? mention : null, room = t.length > 300 || t.includes('@') ? talk.room(t, picked) : talk.MOST, tight = room < 60;
    return h('div', { key: 'write ' + id, class: 'write', 'data-write': id }, m && h('div', { key: 'mates', class: 'mates', role: 'listbox', 'aria-label': 'Mention someone' }, m.found.map((p, i) => h('div', { key: p.id, role: 'option', 'aria-selected': String(i === m.on), class: cls('mate', i === m.on && 'on'), onpointerdown: () => insert(m, p) }, face(p), h('span', { class: 'cut' }, p.name), h('span', { class: 'soft cut grow' }, p.email)))), // when it is pressed: at the click the field has let go, and this is gone
      h('div', { key: 'line', class: 'line' }, id !== editing && face(talk.me()), h('div', { key: 'field', class: 'grow' }, Kit.area({ id: 'area', title: hint, placeholder: hint, value: t, focus: now, ontype: (v) => { typed.set(id, v); const n = box.querySelector(`[data-write="${id}"] textarea`); if (n) seek(id, n); redraw(); }, onkey: (e) => keys(e, id), onleave: () => { mention = null; redraw(); } }), tight && h('span', { class: cls('room', room < 0 && 'bad') }, room < 0 ? `${-room} too many` : `${room} left`)),
        iconButton(id === editing ? 'check' : 'arrow-up', label, () => send(id), { off: busy || !t.trim() || room < 0, key: 'enter', tone: 'send' })));
  }

  // ---- What can be done with a thread ------------------------------------------------------------------------------------------
  async function resolve(t) {
    const yes = !t.resolved; if (!(await does(() => talk.resolve(t.id, yes), yes ? 'The comment was not resolved. Try again.' : 'The comment was not reopened. Try again.')) || !yes) return;
    if (open === t.id) { open = editing = null; redraw(); } Kit.toast('Comment resolved', { action: { label: 'Undo', run: () => does(() => talk.resolve(t.id, false), 'The comment was not reopened. Try again.') } });
  }
  async function remove(t, m) {
    const whole = !m || m.first; if (!(await Kit.ask({ title: 'Delete this comment?', body: whole && t.answers ? `${t.answers === 1 ? 'The answer to it is' : `The ${t.answers} answers to it are`} deleted too. This cannot be undone.` : 'This cannot be undone.', yes: 'Delete', danger: true }))) return;
    if (await does(() => talk.remove(t.id, whole ? null : m.id), 'The comment was not deleted. Try again.') && whole && open === t.id) { open = editing = null; redraw(); }
  }
  async function copy(words) { try { await navigator.clipboard.writeText(words); Kit.toast('Copied'); } catch (e) { console.warn('[Studio] copy', e); Kit.toast('It could not be copied. Try again.', { bad: true }); } }
  const edit = (m) => { editing = m.id; if (!text(m.id)) typed.set(m.id, m.text); for (const p of m.parts) if (p.who) picked[p.text.slice(1)] = p.who; redraw(); }; // who was mentioned stays so, also after leaving the team
  const menuOf = (t, m) => [m.mine && { label: 'Edit', run: () => edit(m) }, { label: 'Copy text', run: () => copy(m.text) }, '-', m.mine && { label: 'Delete', danger: true, run: () => remove(t, m) }];

  // ---- The window of a thread ----------------------------------------------------------------------------------------------------
  const message = (t, m) => h('article', { key: m.id }, face(m.who), h('div', { key: 'said', class: 'grow' }, h('p', { class: 'by' }, h('b', { class: 'cut' }, named(m.who)), h('span', { class: 'soft', 'data-tip': full(m.at) }, ago(m.at)), m.edited && h('span', { class: 'faint' }, 'Edited')),
    editing === m.id ? write(m.id, 'Edit the comment', { focus: true, label: 'Save' }) : h('p', { key: 'words', class: 'prose' }, m.parts.map((p) => (p.who ? h('span', { class: 'at' }, p.text) : p.text)))), !m.first && editing !== m.id && iconButton('more', 'More', (n) => Kit.menu(n, menuOf(t, m), { right: true, width: 160 }), { tone: 'late' }));
  function card() {
    if (draft) return h('div', { key: NEW, class: 'inside', role: 'dialog', 'aria-label': 'New comment' }, write(NEW, 'Add a comment', { focus: true }));
    const t = open && talk.thread(open); if (!t) return null; const all = talk.messages(t.id), said = all?.length ? all : [{ id: 'first', first: true, who: t.who, text: t.text, parts: [{ text: t.text, who: null }], at: t.at, mine: false }], line = talk.threads().filter((x) => x.page === t.page && wanted(x) && ground.among(x)).sort(later), i = line.findIndex((x) => x.id === t.id), to = (n) => visit(line[(i + n + line.length) % line.length].id);
    return h('div', { key: t.id, class: 'inside', role: 'dialog', 'aria-label': `Comment of ${named(t.who)}` },
      h('header', { key: 'head' }, h('b', { class: 'grow cut' }, named(t.who)), line.length > 1 && [iconButton('chevron-up', 'Previous comment', () => to(-1)), iconButton('chevron-down', 'Next comment', () => to(1))], iconButton('check', t.resolved ? 'Reopen' : 'Resolve', () => resolve(t), { on: t.resolved, off: busy }), all?.length > 0 && iconButton('more', 'More', (n) => Kit.menu(n, menuOf(t, all[0]), { right: true, width: 160 })), iconButton('close', 'Close', leave)),
      h('div', { key: 'said', class: 'said scroll' }, said.map((m) => message(t, m)), !all && t.answers > 0 && !lost && h('p', { key: 'wait', class: 'soft wait' }, many(t.answers, 'answer', 'answers') + '…'), !all && lost && h('p', { key: 'lost', class: 'wait' }, 'The answers did not arrive. ', h('button', { type: 'button', class: 'again', onclick: () => { lost = false; redraw(); bring(t.id); } }, 'Try again'))),
      editing !== said[0].id && write(t.id, 'Reply', { focus: eager === t.id }));
  }

  // ---- The pins ----------------------------------------------------------------------------------------------------------------------
  // They sit in one node, `sea`, which moves with the page. So while the page is dragged only that node and the window
  // move; where the pins are inside it is worked out again when the zoom, the threads or what is shown changes.
  const node = document.createElement('section'), sea = document.createElement('div'), box = document.createElement('div'); node.className = 'pins'; sea.className = 'sea'; box.className = 'talk'; node.append(sea, box);
  let offs = [], due = 0, clock = 0, was = null, placed = false, base = null, count = ''; // was: whether the tool was on; placed: the list was put in the place of the right panel; base: what the page looked like when the pins were laid out
  const where = (t) => (held?.id === t.id ? held : (ground.moves && talk.carried(t)) || t);
  /** Pins that would lie on each other are one, with a number. The one that is open or held always stands alone. */
  function groups(v) {
    const page = here(), out = [], cells = new Map(), cell = (x, y) => `${x},${y}`;
    for (const t of talk.threads().filter((t) => ground.shows(t, page) && wanted(t)).sort((a, b) => a.number - b.number)) {
      const p = where(t), x = (p.x - base.x) * v.zoom, y = (p.y - base.y) * v.zoom, cx = Math.floor(x / NEAR), cy = Math.floor(y / NEAR), alone = t.id === open || t.id === held?.id; let g = null;
      if (!alone) for (let i = -1; i < 2 && !g; i++) for (let j = -1; j < 2 && !g; j++) g = cells.get(cell(cx + i, cy + j))?.find((o) => Math.hypot(o.x - x, o.y - y) < NEAR) ?? null;
      if (g) { g.all.push(t); continue; } g = { x, y, all: [t] }; out.push(g); if (!alone) { const k = cell(cx, cy); if (cells.has(k)) cells.get(k).push(g); else cells.set(k, [g]); }
    }
    return out;
  }
  /** Comes closer until the pins of a group stand apart. Those that lie on one spot are listed. */
  function apart(g, n) {
    const at = g.all.map(where), xs = at.map((p) => p.x), ys = at.map((p) => p.y), low = { x: Math.min(...xs), y: Math.min(...ys) }, size = Math.max(Math.max(...xs) - low.x, Math.max(...ys) - low.y), most = Math.max(8, Engine.zoom());
    if (ground.moves && 40 / size <= most) talk.show({ x: low.x + (Math.max(...xs) - low.x) / 2, y: low.y + (Math.max(...ys) - low.y) / 2 }, Math.min(160 / size, most)); else Kit.menu(n, g.all.map((t) => ({ label: `${named(t.who)}: ${t.text}`, note: ago(t.at), run: () => show(t.id) })), { width: 280 });
  }
  /** Shows what a pin says to the side where there is room for it. */
  const room = (e) => { const n = e.currentTarget, b = n.getBoundingClientRect(), a = node.getBoundingClientRect(); n.classList.toggle('flip', b.left + 248 > a.right); n.classList.toggle('down', b.bottom - 96 < a.top); };
  function spot(g) {
    const t = g.all[0], n = g.all.length, style = `left:${Math.round(g.x)}px;top:${Math.round(g.y)}px`, unread = g.all.some((x) => x.unread);
    if (n > 1) return h('button', { key: t.id, type: 'button', class: cls('spot many', unread && 'unread'), style, 'aria-label': `${n} comments${unread ? ', some are new' : ''}`, 'data-tip': `${n} comments`, onclick: (e) => apart(g, e.currentTarget) }, String(n));
    return h('button', { key: t.id, type: 'button', 'data-id': t.id, class: cls('spot', unread && 'unread', t.id === open && 'on', t.resolved && 'done', held?.id === t.id && 'held'), style, 'aria-label': `${named(t.who)}: ${t.text}${unread ? ', new' : ''}`, onpointerenter: room, onclick: (e) => (t.id === open ? leave() : show(t.id, !e.detail)) },
      face(t.who), t.id !== open && held?.id !== t.id && h('span', { key: 'peek', class: 'peek' }, h('span', { class: 'by' }, h('b', { class: 'cut' }, named(t.who)), h('span', { class: 'soft' }, ago(t.at))), h('span', { class: 'prose' }, t.text), t.answers > 0 && h('span', { class: 'soft' }, many(t.answers, 'reply', 'replies'))));
  }
  const clear = () => { Kit.draw(sea, null); Kit.draw(box, null); base = null; count = ''; };
  function draw() {
    if (!offs.length) return; const v = visible() ? ground.view() : null; if (!v) return clear(); if (open && !talk.thread(open)) open = editing = null; // somebody deleted it
    base = { x: v.x, y: v.y, zoom: v.zoom }; const mine = draft && { x: (draft.x - v.x) * v.zoom, y: (draft.y - v.y) * v.zoom }; Kit.draw(sea, [groups(v).map(spot), mine && h('span', { key: NEW, class: 'spot on', style: `left:${Math.round(mine.x)}px;top:${Math.round(mine.y)}px` }, face(talk.me()))]); Kit.draw(box, card());
    const said = box.querySelector('.said'), now = said ? `${open} ${said.childElementCount}` : ''; if (now !== count) { count = now; if (said) said.scrollTop = said.scrollHeight; } place();
  }
  /** Puts everything where the page is now. The window stays beside its pin, inside the canvas as long as the pin is. */
  function place() {
    if (!base) return; const v = ground.view(); if (!v || v.zoom !== base.zoom) return draw(); const a = node.getBoundingClientRect(), dx = v.left - a.left, dy = v.top - a.top; sea.style.transform = `translate(${Math.round(dx + (base.x - v.x) * v.zoom)}px,${Math.round(dy + (base.y - v.y) * v.zoom)}px)`;
    const t = draft ?? (open && talk.thread(open)); if (!t) return; const p = draft ?? where(t), x = dx + (p.x - v.x) * v.zoom, y = dy + (p.y - v.y) * v.zoom, tall = box.offsetHeight, side = x + 44 + WIDE + 8 > a.width && x > WIDE + 20 ? x - WIDE - 12 : x + 44, top = Math.max(8, Math.min(y - 32, a.height - tall - 76)); // 76: the toolbar
    box.style.transform = `translate(${Math.round(side)}px,${Math.round(Math.max(y - tall, Math.min(top, y)))}px)`;
  }
  const redraw = () => { list.redraw(); if (offs.length && !due) due = requestAnimationFrame(() => { due = 0; try { draw(); } catch (e) { console.warn('[Studio]', e); } }); };

  /** A pin is moved by dragging it. The listeners are on the window: a node that is drawn elsewhere in the row would lose the pointer. */
  sea.addEventListener('pointerdown', (e) => {
    const id = e.button || !ground.moves ? null : e.target.closest('.spot')?.dataset.id, t = id && talk.thread(id); if (!t) return; const from = Engine.toScreen(where(t)); if (!from) return; const ox = e.clientX - from.x, oy = e.clientY - from.y, stop = (x) => { x.preventDefault(); x.stopPropagation(); }; let on = false;
    const move = (m) => { if (!on && Math.hypot(m.clientX - e.clientX, m.clientY - e.clientY) < 3) return; on = true; const p = Engine.toPage({ x: m.clientX - ox, y: m.clientY - oy }); if (p) { held = { id, ...p }; redraw(); } };
    const up = (u) => { removeEventListener('pointermove', move, true); removeEventListener('pointerup', up, true); removeEventListener('pointercancel', up, true); if (!on) return; addEventListener('click', stop, true); setTimeout(() => removeEventListener('click', stop, true)); const to = held; held = null; if (to && u.type === 'pointerup') talk.move(id, { x: Math.round(to.x), y: Math.round(to.y) }); redraw(); };
    addEventListener('pointermove', move, true); addEventListener('pointerup', up, true); addEventListener('pointercancel', up, true);
  });
  node.addEventListener('wheel', (e) => { const said = e.target.closest('.said, textarea'); if (!e.ctrlKey && !e.metaKey && said) return; e.preventDefault(); if (e.ctrlKey || e.metaKey || !e.target.closest('.talk')) ground.wheel(e); }, { passive: false });
  new ResizeObserver(() => place()).observe(box); // it grows with what is typed and when the answers arrive
  /** Enter and Space on a button of ours press it. The canvas would go into a layer, or start to move. */
  const own = (e) => { if ((e.key === 'Enter' || e.key === ' ') && !Kit.isField(e.target)) e.stopPropagation(); };

  /** The canvas was clicked with the tool on: something is open, then that closes; otherwise a new comment starts there. */
  function clicked() { const p = ground.asked(); if (!p) return; talk.taken(); if (!visible()) return; if (open || draft) leave(); else { draft = p; redraw(); } }
  /** With another tool the engine asks for no comment, but a click beside the window closes it all the same. */
  const beside = (e) => { if ((open || draft) && ground.beside(e)) leave(); };
  /** The list comes and goes with the tool. A comment that is not finished is there again with the next one. */
  function follow() {
    const on = ground.writes(); if (on !== was) { was = on; if (on) { placed = ground.moves; if (placed) Right.aside(Comments); fresh(2000); } else { draft = mention = null; if (placed) { placed = false; Right.aside(null); } if (!visible() || (!editing && !typed.get(open)?.trim())) open = editing = null; if (visible()) fresh(); } } redraw();
  }
  function moved(names) {
    if (names.has('file')) { another(); draft = open = editing = mention = held = null; fresh(); } else if (ground.moved(names)) { draft = mention = null; if (open && !ground.shows(talk.thread(open), here())) open = editing = null; }
    if (names.has('panels')) fresh(); redraw();
  }
  function escape() {
    if (editing) { typed.delete(editing); editing = mention = null; redraw(); } else if (open || draft) leave(); else if (ground.writes()) ground.off(); else return false; return true;
  }
  const look = () => fresh();
  function start() {
    if (offs.length) return; another(); offs = [ground.hear(place), Engine.on(ground.tool, follow), Engine.on('spot', clicked), Engine.on(ground.place, moved), Engine.on('talk answers members preview people', redraw), Engine.on('live', () => { if (base && talk.threads().some((t) => t.frame !== Engine.ROOT && t.page === here())) redraw(); })];
    document.addEventListener('click', beside, true); addEventListener('focus', look); clock = setInterval(look, 60000); was = null; follow(); fresh();
  }
  function stop() { for (const off of offs) off(); offs = []; clearInterval(clock); document.removeEventListener('click', beside, true); removeEventListener('focus', look); if (due) cancelAnimationFrame(due); due = 0; draft = open = editing = mention = held = null; clear(); }
  /** Lets the pins stand on something else than the canvas, or on the canvas again. */
  function over(other) { const next = other ? { ...CANVAS, moves: false, ...other } : CANVAS, on = offs.length > 0; if (next === ground) return; if (on) stop(); ground = next; if (on) start(); }

  // ---- The list -----------------------------------------------------------------------------------------------------------------------
  let find = '', whole = false;
  const shownAs = (n) => Kit.menu(n, [{ label: 'All comments', checked: !opt.mine, run: () => choose({ mine: false }) }, { label: 'Mine and mentions', checked: opt.mine, run: () => choose({ mine: true }) }, '-', { label: 'Newest first', checked: !opt.unread, run: () => choose({ unread: false }) }, { label: 'Unread first', checked: opt.unread, run: () => choose({ unread: true }) }, '-', { label: 'Show resolved', checked: opt.resolved, run: () => choose({ resolved: !opt.resolved }) }, '-', { label: 'Mark all as read', off: !talk.threads().some((t) => t.unread), run: () => talk.read(talk.threads().map((t) => t.id)) }], { right: true, width: 208 });
  const row = (t) => h('button', { key: t.id, type: 'button', class: cls('thread', t.id === open && 'on', t.resolved && 'done'), 'aria-current': t.id === open ? 'true' : null, onclick: (e) => visit(t.id, !e.detail) }, face(t.who), h('span', { key: 'text', class: 'grow' }, h('span', { class: 'by' }, h('b', { class: 'cut' }, named(t.who)), h('span', { class: 'soft grow' }, ago(t.last)), t.resolved && h('span', { class: 'soft', 'data-tip': 'Resolved' }, icon('check', 12)), t.unread > 0 && h('i', { class: 'new', role: 'img', 'aria-label': 'New' })), h('span', { class: 'prose' }, t.text), t.answers > 0 && h('span', { class: 'soft' }, many(t.answers, 'reply', 'replies'))));
  const nothing = (title, body, button) => h('div', { key: 'nothing', class: 'blank' }, icon('comment', 24), h('b', null, title), body && h('p', { class: 'soft' }, body), button);
  function threads() {
    const all = Engine.pages(), every = talk.threads().filter((t) => all.some((p) => p.id === t.page)), state = talk.state(); // a page may have been deleted
    if (state === 'loading' && !every.length) return h('p', { key: 'wait', class: 'soft wait' }, 'Loading comments…'); if (state === 'failed' && !every.length) return nothing('The comments did not arrive', null, Kit.button('Try again', () => talk.load()));
    if (!every.length) return nothing('No comments yet', 'Click anywhere on the canvas to write the first one.'); const q = find.trim().toLowerCase(), some = every.filter((t) => wanted(t) && (!q || `${t.who.name} ${t.text}`.toLowerCase().includes(q))).sort(later);
    if (!some.length) return q ? nothing('Nothing found', 'Try another word.') : nothing('Nothing to show', opt.mine ? 'No comments of yours, and none that mention you.' : 'Every comment is resolved.', Kit.button('Show all', () => choose({ mine: false, resolved: true })));
    const pages = all.sort((a, b) => b.current - a.current), out = []; let left = whole ? Infinity : ROWS; const away = some.some((t) => t.page !== pages[0]?.id);
    for (const p of pages) { const its = some.filter((t) => t.page === p.id); if (its.length && left > 0) out.push(away && h('h3', { key: 'page ' + p.id, class: 'cut' }, p.current ? 'This page' : p.name), its.slice(0, left).map(row)); left -= its.length; }
    return [out, left < 0 && h('div', { key: 'rest', class: 'across' }, Kit.button(`Show all ${some.length}`, () => { whole = true; redraw(); }, { wide: true }))];
  }
  const list = Kit.panel({ name: 'comments', on: 'file page pages talk members people', view: () => [
    h('header', { key: 'head', class: 'aside' }, h('b', { class: 'grow' }, 'Comments'), iconButton('sliders', 'Show and sort', shownAs, { on: opt.mine || opt.unread || opt.resolved }), iconButton('close', 'Close', () => Engine.useTool('move'))),
    h('div', { key: 'find', class: 'searching' }, Kit.text({ id: 'find', title: 'Search comments', placeholder: 'Search comments', value: find, lead: icon('search', 14), ontype: (t) => { find = t; whole = false; list.redraw(); } })), h('div', { key: 'list', class: 'scroll grow' }, threads())] });
  /** Something else took the place of the list while the tool is on, for example the Design tab. Then the tool goes too. */
  const gone = () => { if (['ours', 'closed'].includes(Shell.mode) && !listed && placed) { placed = false; if (Engine.tool() === TOOL) Engine.useTool('move'); } };
  let listed = false; for (const n of [node, list.node]) n.addEventListener('keydown', own);

  return { Comments: { ...list, start() { listed = true; find = ''; whole = false; list.start(); }, stop() { listed = false; list.stop(); queueMicrotask(gone); } }, Pins: { node, start, stop, redraw, escape, visit, over, get open() { return !!(open || draft); } } };
})();
