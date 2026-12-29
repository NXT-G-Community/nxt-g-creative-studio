// The bar at the top: our mark, home, one tab per open file and a plus. The list is kept on this computer, so the same
// files are there after a restart. A file is only left when the engine has nothing left to send.
const Tabs = (() => {
  const KEY = 'nx-tabs', MOST = 12, GAP = 4, wait = (ms) => new Promise((r) => setTimeout(r, ms));
  let tabs = [], going = null, gone = null, news = null; // going: the file (or 'home', 'new') being opened; gone: closed, but still on screen; news: said when the bar is back
  const read = () => { try { const l = JSON.parse(localStorage.getItem(KEY)); return Array.isArray(l) ? l.filter((t) => t?.file).map((t) => ({ ...t, name: t.name ?? '' })) : []; } catch { return [...tabs]; } };
  const save = (next) => { tabs = next; try { localStorage.setItem(KEY, JSON.stringify(next)); } catch { /* private window: this list lives as long as the window */ } panel.redraw(); };
  const drop = (id) => save(read().filter((t) => t.file !== id)), show = (id) => { going = id; panel.redraw(); };
  const say = (text, o) => (Shell.mode !== 'off' ? Kit.toast(text, o) : (news = { text, o, at: Date.now() }));

  /** The file on screen, '' at Home. The engine remembers the last one for a while after it was left. */
  const here = () => { if (Route.kind() !== 'editor') return ''; const id = Engine.file().id, want = Route.read().file; return !want || want === id ? id : ''; };
  /** The same, and also the file whose place an error page has taken (see notices.js). */
  const at = () => here() || (Route.kind() === 'editor' && Engine.failed() ? Route.read().file : '') || '';
  /** The file on screen always has a tab, with its name and page as they are now. */
  let noted = null; function keep() {
    const f = Engine.file(); if (!f.id || f.id !== here() || f.id === gone || Engine.failed()) return; gone = null; if (noted !== f.id) { noted = f.id; Home.opened(f.id); }
    const list = read(), at = list.findIndex((t) => t.file === f.id), was = list[at] ?? {}, page = Engine.pages().find((p) => p.current)?.id;
    const t = { team: f.team || was.team, project: f.project || was.project, file: f.id, page: page ?? was.page, name: f.name || was.name || '' };
    if (at >= 0) list[at] = t; else { while (list.length >= MOST) list.shift(); list.push(t); }
    if (JSON.stringify(list) !== JSON.stringify(tabs)) save(list);
  }
  async function calm() {
    const leave = () => Kit.ask({ title: 'Leave without saving?', body: 'The last changes to this file did not reach the server yet and may be lost.', yes: 'Leave anyway', danger: true }); // the server can refuse for good, and then nothing else would let go of this file
    if (!here()) return !at() || Engine.clean() || leave();
    if (Engine.editing()) { Engine.useTool('move'); await wait(120); } // a text is stored when its editor closes
    for (let i = 0; i < (Engine.saveState() === 'error' ? 20 : 100); i++) { await wait(i ? 100 : 40); if (Engine.clean()) return true; }
    return leave();
  }

  /** Goes to the file of a tab. `closing` is the file that loses its tab on the way out; `lost`: an error page is on screen, so there is nothing to wait for. */
  async function open(t, closing, lost) {
    const from = tabs.find((x) => x.file === here()); if (going || !t || t.file === at()) return; show(t.file);
    if (!lost && !(await calm())) return show(null);
    const list = read().filter((x) => x.file !== closing); gone = closing ?? null; if (!list.some((x) => x.file === t.file)) { if (list.length >= MOST) list.splice(list.findIndex((x) => x.file !== from?.file), 1); list.push(t); } save(list);
    let there = false; const longest = Engine.loaded() ? 25000 : 90000; try { from ? Engine.goTo(Object.fromEntries([['team-id', t.team], ['file-id', t.file], ['page-id', t.page]].filter(([, v]) => v))) : Route.file(t); } catch (e) { console.warn('[Studio]', e); }
    for (let ms = 0; ms < (there ? 60000 : longest); ms += 100) { await wait(100); if (ms > 600 && Route.kind() !== 'editor') return show(null); there = here() === t.file; if (there && Engine.ready()) return show(null); if (ms > 1000 && Engine.failed()) break; }
    if (!Engine.routed() && (await Server.call('get-profile').then(() => true, () => false))) return location.assign(Route.fileUrl(t)); // the engine started while the server was away, and does not ask again
    const name = t.name ? `“${t.name}”` : 'That file', back = from && from.file !== closing ? from : null;
    // Only a file that is gone loses its tab. Everything else can pass, and notices.js says over the canvas what it is.
    if ((Engine.failed() && Engine.notice.page() !== 'missing') || (await Notices.why(t.file)) !== 'gone') { show(null); if (from && here() === from.file) { keep(); say(`${name} could not be opened. Try again in a moment.`, { bad: true }); } return; }
    show(null); drop(t.file); gone = null;
    if (from && here() === from.file) { keep(); return say(`${name} is gone. Its tab is closed.`, { bad: true }); }
    if (here() && !Engine.failed()) return say(`${name} is gone. Its tab is closed.`, { bad: true, action: back && { label: `Back to ${back.name}`, run: () => open(back) } });
    say(`${name} is gone. Its tab is closed.`, { bad: true }); back ? open(back, null, true) : Home.back(true);
  }
  /** Home as it was left, or the page `view` of it (see Route.go); the home button at Home itself goes to Recents. */
  async function home(closing, view) { if (going) return; if (Route.kind() !== 'editor') return Route.go(view ?? 'recents'); show('home'); if (await calm()) { if (closing) { gone = closing; drop(closing); } view ? Route.go(view) : Home.back(); } show(null); }
  /** A new file in the project {project, team}; without one, next to the file on screen or where Home puts new files. */
  async function create(at) {
    if (going) return; const f = here() ? Engine.file() : null, p = Home.target(), to = at?.project ? at : f?.project ? { project: f.project, team: f.team } : p && { project: p.id, team: p.teamId }; if (!to) return; show('new'); let made = null;
    try { if (await calm()) made = await Server.call('create-file', { name: 'Untitled', 'project-id': to.project }); } catch (e) { console.warn('[Studio]', e); say('The new file could not be made. Try again in a moment.', { bad: true }); }
    show(null); if (made?.id) open({ team: to.team, project: to.project, file: made.id, name: 'Untitled' });
  }
  function close(id) {
    if (going) return; const i = tabs.findIndex((t) => t.file === id); if (id !== at()) return drop(id);
    const next = tabs[i + 1] ?? tabs[i - 1]; next ? open(next, id) : home(id);
  }

  // The row of tabs draws itself, because the row and not the tab is what a drag holds on to.
  function row(node) {
    let held = null, seen = null;
    node.sync = () => {
      const front = going && tabs.some((t) => t.file === going) ? going : at();
      Kit.draw(node, tabs.map((t) => { const on = t.file === front, busy = t.file === going; return h('div', { key: t.file, class: Kit.cls('tab', on && 'on', busy && 'busy'), role: 'tab', 'aria-selected': String(on), 'aria-busy': busy ? 'true' : null, 'data-file': t.file, 'data-tip': t.name.length > 20 || tabs.length > 6 ? t.name : null }, busy ? h('i', { class: 'turn' }) : Kit.icon('file'), h('span', { class: 'cut' }, t.name || 'Untitled'), h('button', { type: 'button', class: 'x', 'aria-label': 'Close tab', onclick: () => close(t.file) }, Kit.icon('close', 14))); }));
      const mark = front + tabs.length; if (node.isConnected && seen !== mark) { seen = mark; node.querySelector('.on')?.scrollIntoView({ block: 'nearest', inline: 'nearest' }); }
    };
    Kit.drag(node, {
      free: true,
      start: (e) => { const n = e.target.closest('.tab'); held = null; if (!n || going || e.target.closest('button')) return null; const all = [...node.children], from = all.indexOf(n); return (held = { n, all, from, to: from, id: n.dataset.file, step: n.offsetWidth + GAP }); },
      move: (s, dx) => { const far = Math.max(-s.from * s.step, Math.min((s.all.length - 1 - s.from) * s.step, dx)); s.to = s.from + Math.round(far / s.step); s.all.forEach((n, i) => { n.classList.toggle('held', n === s.n); n.style.transform = `translateX(${n === s.n ? far : i > s.from && i <= s.to ? -s.step : i < s.from && i >= s.to ? s.step : 0}px)`; }); },
      end: (s) => { for (const n of s.all) { n.classList.remove('held'); n.style.transform = ''; } const list = read(), at = list.findIndex((t) => t.file === s.id); if (s.to !== s.from && at >= 0) { const [t] = list.splice(at, 1); list.splice(s.to, 0, t); save(list); node.sync(); } },
      click: () => { if (held) open(tabs.find((t) => t.file === held.id)); },
    });
    node.addEventListener('auxclick', (e) => { const n = e.target.closest('.tab'); if (n && e.button === 1) close(n.dataset.file); });
    node.addEventListener('wheel', (e) => { node.scrollLeft += e.deltaY || e.deltaX; }, { passive: true });
  }

  // Seven bars, the mark of the product. The seventh is its accent and takes the colour of the text.
  const MARK = `<svg viewBox="0 0 28 28" width="20" height="20" aria-hidden="true">${[[8, 2, 13, '#BD8E45'], [4, 7, 7, '#B07389'], [4, 12, 7, '#A8574A'], [4, 17, 7, '#73659E'], [17, 17, 7, '#4C7C95'], [8, 22, 14, '#5E8770'], [14, 12, 10, 'currentColor']].map(([x, y, w, c]) => `<rect x="${x}" y="${y}" width="${w}" height="3" rx="1.5" fill="${c}" stroke="none"/>`).join('')}</svg>`;
  const plus = (at) => (here() ? Kit.menu(at, [Engine.canEdit() && { label: 'New file', icon: 'plus', run: () => create() }, { label: 'Open a file', icon: 'folder', run: () => home() }]) : create());
  const panel = Kit.panel({ name: 'bar', on: 'file name page pages team save rights', view: () => [
    h('span', { class: 'mark', html: MARK }), Kit.iconButton('home', 'Home', () => home(), { off: !!going, on: !here() && !going }),
    h('div', { key: 'tabs', class: 'tabs', role: 'tablist', 'aria-label': 'Open files', use: row, data: null }),
    Kit.iconButton('plus', here() ? 'New tab' : 'New file', plus, { off: !!going }), h('span', { class: 'grow' }),
    Engine.saveState() === 'error' && h('span', { class: 'trouble', role: 'status' }, Kit.icon('warning', 14), 'Not saved yet'),
    Shell.closed() && Kit.iconButton('sidebar', 'Show panels', () => Shell.toggle(), { key: 'mod+\\' }),
  ] });

  let stop = null;
  const start = () => { gone = null; noted = null; tabs = read(); stop ??= Engine.on('file name page pages team', keep); keep(); panel.start(); panel.redraw(); if (news && Date.now() - news.at < 60000) setTimeout(({ text, o }) => Kit.toast(text, o), 300, news); news = null; };
  addEventListener('storage', (e) => { if (e.key === KEY) { tabs = read(); panel.redraw(); } }); // another window opened or closed one
  return { ...panel, start, stop() { stop?.(); stop = null; panel.stop(); }, MARK, open: (id) => open(tabs.find((t) => t.file === id)), close: () => { const id = at(); if (id) close(id); }, create,
    /** Opens a file {team, project, file, name}, in its tab when it has one. */
    show: (t) => open(tabs.find((x) => x.file === t.file) ?? t), renamed(id, name) { save(read().map((t) => (t.file === id ? { ...t, name } : t))); }, forget(ids) { save(read().filter((t) => !ids.includes(t.file))); },
    /** This team is not ours any more: its files lose their tabs, except the one on screen. */
    leave(team) { save(read().filter((t) => t.team !== team || t.file === here())); },
    here, home: () => home(), visit: (view) => home(null, view), get list() { return tabs; } };
})();
