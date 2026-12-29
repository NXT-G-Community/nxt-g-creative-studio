// Home: every file of every team, without Penpot's own pages. What was here last time is kept on this computer and shown
// at once; the server is asked at the same time.
const Home = (() => {
  const KEPT = 'nx-home', LOOK = 'nx-view', OPENED = 'nx-opened', HUES = ['#5E8770', '#A8574A', '#BD8E45', '#4C7C95', '#73659E', '#B07389'], cls = Kit.cls, icon = Kit.icon;
  const store = { get: (k) => { try { return JSON.parse(localStorage.getItem(k)) ?? {}; } catch { return {}; } }, set: (k, v) => { try { v ? localStorage.setItem(k, JSON.stringify(v)) : localStorage.removeItem(k); } catch { /* private window */ } } };
  // Everything the server said, by team, project or word. `at` says when; a list without an entry there comes from last time.
  const D = { me: null, teams: [], projects: {}, recent: {}, files: {}, shared: {}, trash: {}, hits: {}, more: {} }, at = new Map(), bad = new Map(), asked = new Map(), late = new Set(), PAGES = {}; // late: changed while the answer was on its way, so it is asked for once more. more: what the pages of `page()` keep
  const look = { sort: 'edited', view: 'grid', team: null, ...store.get(LOOK) }, opened = store.get(OPENED);
  { const k = store.get(KEPT); if (k.v === 1) for (const n of ['me', 'teams', 'projects', 'recent']) D[n] = k[n] ?? D[n]; }
  let chosen = null, naming = null, last = { view: 'recents' }, before = null, keepDue = 0;
  const keep = () => { clearTimeout(keepDue); keepDue = setTimeout(() => D.me && store.set(KEPT, { v: 1, me: D.me, teams: D.teams, projects: D.projects, recent: D.recent }), 400); }, looks = (o) => { Object.assign(look, o); store.set(LOOK, look); redraw(); };

  // ---- What there is -----------------------------------------------------------------------------------------------
  const team = () => D.teams.find((t) => t.id === look.team) ?? D.teams.find((t) => t.isDefault) ?? D.teams[0] ?? null, teamName = (t) => (!t ? '' : t.isDefault ? 'Personal' : t.name);
  const may = (id = team()?.id) => D.teams.find((t) => t.id === id)?.permissions?.canEdit !== false;
  const projects = (id = team()?.id) => (D.projects[id] ?? []).filter((p) => !p.deletedAt), drafts = (id) => projects(id).find((p) => p.isDefault) ?? null;
  const project = (id) => { for (const t of D.teams) { const p = projects(t.id).find((x) => x.id === id); if (p) return p; } return null; }, projectName = (id) => { const p = project(id); return !p ? '' : p.isDefault ? 'Drafts' : p.name; };
  const hue = (id) => HUES[[...String(id)].reduce((n, c) => (n * 31 + c.charCodeAt(0)) >>> 0, 7) % HUES.length];
  const place = () => { const r = Route.read(); return Route.kind() === 'home' ? { view: r.view, team: r.team, project: r.project, find: r.find } : { view: '' }; };
  /** Where a new file goes: the project on screen, otherwise the drafts of the chosen team, or your own when you may only look there. */
  const target = () => { const p = place(), it = p.view === 'project' && project(p.project); return it && may(it.teamId) ? it : may() ? drafts() : drafts(D.teams.find((t) => t.isDefault)?.id); };

  // ---- Asking the server ---------------------------------------------------------------------------------------------
  function ask(key, run) {
    if (!asked.has(key)) asked.set(key, run().then(() => { at.set(key, Date.now()); bad.delete(key); keep(); }, (e) => { bad.set(key, e); if (e.code !== 'offline') console.warn('[Studio]', e.message); }).finally(() => { asked.delete(key); if (late.delete(key)) ask(key, run); redraw(); }));
    return asked.get(key);
  }
  const forget = () => { clearTimeout(keepDue); for (const k in opened) delete opened[k]; for (const k of [KEPT, LOOK, OPENED, 'nx-tabs']) store.set(k, null); Tabs.forget([]); try { for (const k of Object.keys(localStorage)) if (k.startsWith('penpot-user:')) localStorage.removeItem(k); } catch { /* private window */ } }; // penpot-user: what the engine keeps of the person
  /** Nothing of one person may stay for the next one, neither here nor on the disk. */
  const none = () => { Object.assign(D, { me: null, teams: [], projects: {}, recent: {}, files: {}, shared: {}, trash: {}, hits: {}, more: {} }); at.clear(); bad.clear(); };
  const out = () => { none(); forget(); if (Route.kind() !== 'login') Route.go('login', {}, true); };
  const load = {
    me: () => ask('me', async () => { const p = await Server.me(); if (!p) return out(); if (D.me && D.me.id !== p.id) { forget(); none(); } Account.know(p); D.me = { id: p.id, name: p.fullname ?? '', photo: p.photoId ?? null }; Shell.guess(p.theme || 'system'); }),
    teams: () => ask('teams', async () => { const from = Date.now(), all = await Server.call('get-teams'), was = D.teams; D.teams = all.filter((t) => !(gone.get(t.id) >= from)).map((t) => ({ id: t.id, name: t.name, isDefault: t.isDefault, photo: t.photoId ?? null, permissions: { canEdit: t.permissions?.canEdit, isAdmin: t.permissions?.isAdmin, isOwner: t.permissions?.isOwner } })); lost(was); }),
    projects: (id) => ask('projects ' + id, async () => { D.projects[id] = (await Server.call('get-projects', { 'team-id': id })).map((p) => ({ id: p.id, teamId: id, name: p.name, isDefault: p.isDefault, isPinned: !!p.isPinned, count: p.count ?? 0, deletedAt: p.deletedAt ?? null })); }),
    recent: (id) => ask('recent ' + id, async () => { D.recent[id] = files(await Server.call('get-team-recent-files', { 'team-id': id }), id); }),
    files: (id, of) => ask('files ' + id, async () => { D.files[id] = files(await Server.call('get-project-files', { 'project-id': id }), of); }),
    // Penpot has a question for this too, but its answer carries the insides of every library: with big ones that takes minutes and most of the memory of a small server.
    shared: (id) => ask('shared ' + id, async () => { await load.projects(id); const from = projects(id).filter((p) => p.count), all = []; while (from.length) all.push(...(await Promise.all(from.splice(0, 4).map((p) => Server.call('get-project-files', { 'project-id': p.id })))).flat()); D.shared[id] = files(all.filter((f) => f.isShared), id); }),
    // The files of a deleted project are in this answer without a time of their own, and still after they were deleted for good.
    trash: (id) => ask('trash ' + id, async () => {
      const [all] = await Promise.all([Server.call('get-team-deleted-files', { 'team-id': id }), load.projects(id)]), ends = Object.fromEntries((D.projects[id] ?? []).map((p) => [p.id, p.deletedAt]));
      D.trash[id] = files(all, id).filter((f) => !erased.has(f.id) && !(f.until && new Date(f.until) < Date.now())).map((f) => ({ ...f, until: f.until ?? ends[f.project] ?? 'later' }));
    }),
    hits: (word) => ask('hits ' + word, async () => { 
      const has = (f) => f.name.toLowerCase().includes(word.toLowerCase()), all = await Promise.all(D.teams.map(async (t) => (may(t.id) ? files(await Server.call('search-files', { 'team-id': t.id, 'search-term': word }), t.id) : (await load.recent(t.id), D.recent[t.id] ?? []).filter(has)))); // the server does not search where you may only look
      if (place().find === word) D.hits = { [word]: all.flat() };
    }),
  };
  const files = (all, of) => (all ?? []).map((f) => ({ id: f.id, name: f.name, team: f.teamId ?? of, project: f.projectId, revn: f.revn ?? 0, thumb: f.thumbnailId ?? null, shared: !!f.isShared, edited: f.modifiedAt, made: f.createdAt, until: f.willBeDeletedAt ?? null }));
  // The server does not tell when somebody takes us out of a team or deletes it: the team is only missing from the next answer.
  const gone = new Map(); // teams that were left here: id → when; an answer to an older question still has them
  /** Nothing of this team stays: not in the lists, not on the disk, and its files lose their tabs. */
  function drop(id) { gone.set(id, Date.now()); for (const p of D.projects[id] ?? []) delete D.files[p.id]; for (const l of [D.projects, D.recent, D.shared, D.trash]) delete l[id]; for (const k in D.hits) D.hits[k] = D.hits[k].filter((f) => f.team !== id); D.teams = D.teams.filter((t) => t.id !== id); Tabs.leave(id); if (look.team === id) looks({ team: null }); keep(); redraw(); }
  function lost(was) {
    const own = (l) => l.find((t) => t.isDefault)?.id; if (!own(was) || own(was) !== own(D.teams)) return; // the teams of somebody else, who used this computer before
    const p = place(), of = p.team ?? project(p.project)?.teamId, off = was.filter((t) => !D.teams.some((x) => x.id === t.id)), seen = p.view && off.find((t) => t.id === of || t.id === look.team); for (const t of off) drop(t.id);
    if (seen) { if (seen.id === of) Route.go('recents', {}, true); Kit.toast(`“${seen.name}” is gone. Somebody took you out of it, or deleted it.`, { bad: true }); }
  }
  /** A page of a team that is not ours, and one that the personal team does not have, give way to Recents. */
  function stray() { const p = place(); if (!ofTeam(p.view) || bad.has('teams') || !D.teams.length) return; const t = p.team ? D.teams.find((x) => x.id === p.team) : team(); if (t && !(t.isDefault && PAGES[p.view]?.team === 'shared')) return; Route.go('recents', {}, true); if (!t) Kit.toast('You are not in that team.', { bad: true }); }
  /** Asks again for what is on screen. With the teams of last time there is no need to wait for who it is. */
  async function refresh() {
    const p = place(); if (Route.kind() !== 'home') return; const whose = () => (D.me && D.teams.length ? D.me.id + D.teams.map((t) => t.id) : ''), first = !at.has('teams'), before = whose();
    const who = Promise.all([load.me(), load.teams()]).then(() => D.me && !D.teams.length && load.teams()); who.then(stray); if (!before) await who; else if (first) who.then(() => { if (whose() !== before) refresh(); });
    if (!D.me || Route.kind() !== 'home') return;
    if (p.team && p.team !== look.team && D.teams.some((t) => t.id === p.team)) looks({ team: p.team });
    const own = team()?.id; if (!own) return; const all = p.view === 'recents' || p.view === 'search' ? D.teams.map((t) => t.id) : [own]; for (const id of all) load.projects(id);
    if (p.view === 'recents') for (const id of all) load.recent(id); else if (p.view === 'project' && p.project) load.files(p.project, p.team ?? own); else if (p.view === 'libraries') load.shared(own); else if (p.view === 'trash') load.trash(own); else if (p.view === 'search' && p.find) load.hits(p.find); else PAGES[p.view]?.load?.(own);
  }

  // ---- What can be done to a file ------------------------------------------------------------------------------------
  /** Changes a file in every list it is in; null takes it out. */
  function change(id, o) { for (const lists of [D.recent, D.files, D.shared, D.hits]) for (const k in lists) lists[k] = o ? lists[k].map((f) => (f.id === id ? { ...f, ...o } : f)) : lists[k].filter((f) => f.id !== id); keep(); redraw(); }
  const again = (...keys) => { for (const k of asked.keys()) if (keys.some((x) => k.startsWith(x))) late.add(k); refresh(); };
  /** Does it, says it when it does not work, and asks for the lists again. */
  async function run(name, params, no, done) { try { const r = await Server.call(name, params); done?.(r); again('recent', 'files', 'shared', 'projects', 'trash', 'hits'); return r ?? true; } catch (e) { Kit.toast(e.code === 'offline' ? 'The server did not answer. Nothing was changed.' : no, { bad: true }); console.warn('[Studio]', e.message); again('recent', 'files', 'shared', 'projects', 'trash', 'hits'); return null; } }
  /**
   * The server deletes in a queue. When Undo is faster than that queue, the file lands in the trash after all, so it is
   * looked for there a few times. Bringing back a file twice does no harm.
   */
  const undone = new Set(), erased = new Set();
  async function stays(of, ids) {
    for (const id of ids) undone.add(id);
    for (const s of [1.5, 3, 6, 12]) {
      await new Promise((r) => setTimeout(r, s * 1000)); const mine = ids.filter((id) => undone.has(id)); if (!mine.length) return;
      try { const gone = (await Server.call('get-team-deleted-files', { 'team-id': of })).map((f) => f.id).filter((id) => mine.includes(id) && undone.has(id)); if (gone.length) { await Server.call('restore-deleted-team-files', { 'team-id': of, ids: gone }); again('recent', 'files', 'shared', 'projects', 'trash', 'hits'); } } catch (e) { console.warn('[Studio]', e.message); }
    }
    for (const id of ids) undone.delete(id);
  }
  const go = {
    open: (f) => Tabs.show({ team: f.team, project: f.project, file: f.id, name: f.name }), window: (f) => { window.open(Route.fileUrl({ team: f.team, file: f.id }), '_blank', 'noopener'); },
    rename: (f) => { naming = f.id; chosen = f.id; redraw(); }, renamed: (f, name) => { naming = null; name = name.trim().slice(0, 250); if (!name || name === f.name) return redraw(); change(f.id, { name }); Tabs.renamed(f.id, name); run('rename-file', { id: f.id, name }, 'The file could not be renamed.'); },
    copy: (f) => run('duplicate-file', { 'file-id': f.id, name: `${f.name} copy`.slice(0, 250) }, 'The file could not be duplicated.', (r) => { if (r?.id) chosen = r.id; }),
    move: (f, p) => { change(f.id, { project: p.id }); if (place().view === 'project') D.files[f.project] = (D.files[f.project] ?? []).filter((x) => x.id !== f.id); run('move-files', { ids: [f.id], 'project-id': p.id }, 'The file could not be moved.', () => Kit.toast(`Moved to ${p.isDefault ? 'Drafts' : p.name}`)); },
    share: async (f) => { if (f.shared && !(await Kit.ask({ title: 'Remove from shared libraries?', body: 'Files that use it keep what they have, but get no more updates.', yes: 'Remove' }))) return; change(f.id, { shared: !f.shared }); run('set-file-shared', { id: f.id, 'is-shared': !f.shared }, 'That did not work.', () => Kit.toast(f.shared ? 'Removed from shared libraries' : 'Added to shared libraries')); },
    async bin(f) {
      if (f.shared && !(await Kit.ask({ title: `Move “${f.name}” to trash?`, body: 'It is a shared library. Files that use it keep what they have, but get no more updates.', yes: 'Move to trash', danger: true }))) return;
      undone.delete(f.id); const next = near(f.id); change(f.id, null); chosen = next; Tabs.forget([f.id]); run('delete-file', { id: f.id }, 'The file could not be moved to trash.', () => Kit.toast('Moved to trash', { action: { label: 'Undo', run: () => go.back([f]) } }));
    },
    back: (all) => { const of = all[0].team; D.trash[of] = (D.trash[of] ?? []).filter((x) => !all.some((f) => f.id === x.id)); redraw(); return run('restore-deleted-team-files', { 'team-id': of, ids: all.map((f) => f.id) }, 'That could not be restored.', () => Kit.toast(all.length > 1 ? `${all.length} files are back` : `“${all[0].name}” is back in ${projectName(all[0].project) || 'its project'}`)).then((ok) => { if (ok) stays(of, all.map((f) => f.id)); return ok; }); },
    async erase(all) {
      const one = all.length === 1; if (!all.length || !(await Kit.ask({ title: one ? `Delete “${all[0].name}” forever?` : `Delete ${all.length} files forever?`, body: 'This cannot be undone.', yes: 'Delete forever', danger: true }))) return;
      const of = all[0].team; let there; try { there = new Set((await Server.call('get-team-deleted-files', { 'team-id': of })).map((f) => f.id)); } catch { return Kit.toast('The server did not answer. Nothing was deleted.', { bad: true }); }
      const ids = all.map((f) => f.id).filter((id) => there.has(id)); if (!ids.length) return again('trash'); // someone else may have brought a file back since the list was asked for, and the server would delete that too
      for (const id of ids) undone.delete(id); D.trash[of] = (D.trash[of] ?? []).filter((x) => !ids.includes(x.id)); redraw(); run('permanently-delete-team-files', { 'team-id': of, ids }, 'That could not be deleted.', () => { for (const id of ids) erased.add(id); Kit.toast(one ? 'Deleted forever' : 'The trash is empty'); });
    },
  };
  function fileMenu(f, from) {
    chosen = f.id; redraw(); const edit = may(f.team), to = projects(f.team).filter((p) => p.id !== f.project);
    Kit.menu(from, [{ label: 'Open', key: 'enter', run: () => go.open(f) }, { label: 'Open in a new window', run: () => go.window(f) }, '-',
      edit && { label: 'Rename', key: 'F2', run: () => go.rename(f) }, edit && { label: 'Duplicate', key: 'mod+d', run: () => go.copy(f) }, edit && { label: 'Move to project', off: !to.length, items: to.map((p) => ({ label: p.isDefault ? 'Drafts' : p.name, run: () => go.move(f, p) })) }, '-',
      edit && { label: f.shared ? 'Remove from shared libraries' : 'Add to shared libraries', run: () => go.share(f) }, { label: 'Download a copy...', run: () => Export.file(f) }, '-', edit && { label: 'Move to trash', key: 'del', danger: true, run: () => go.bin(f) }], { right: true });
  }
  async function newProject() { const of = team(), name = of && (await Kit.line({ title: 'New project', label: 'Name', yes: 'Make project' })); if (!name) return; const p = await run('create-project', { 'team-id': of.id, name: name.slice(0, 250) }, 'The project could not be made.'); if (p?.id) { D.projects[of.id] = [...(D.projects[of.id] ?? []), { id: p.id, teamId: of.id, name, isDefault: false, isPinned: false, count: 0 }]; Route.go('project', { team: of.id, project: p.id }); } }
  function projectMenu(p, from) {
    const edit = may(p.teamId); Kit.menu(from, [{ label: p.isPinned ? 'Unpin' : 'Pin to the top', run: () => { p.isPinned = !p.isPinned; redraw(); run('update-project-pin', { id: p.id, 'team-id': p.teamId, 'is-pinned': p.isPinned }, 'That did not work.'); } }, '-',
      edit && { label: 'Rename', run: async () => { const name = await Kit.line({ title: 'Rename project', label: 'Name', value: p.name, yes: 'Rename' }); if (name && name !== p.name) { p.name = name; redraw(); run('rename-project', { id: p.id, name: name.slice(0, 250) }, 'The project could not be renamed.'); } } },
      edit && { label: 'Duplicate', run: () => run('duplicate-project', { 'project-id': p.id, name: `${p.name} copy`.slice(0, 250) }, 'The project could not be duplicated.', (r) => r?.id && Route.go('project', { team: p.teamId, project: r.id })) }, '-',
      edit && { label: 'Delete project', danger: true, run: async () => { if (!(await Kit.ask({ title: `Delete “${p.name}”?`, body: p.count ? `Its ${count(p.count)} move to Trash. Restoring one of them brings the project back.` : 'It has no files.', yes: 'Delete project', danger: true }))) return; D.projects[p.teamId] = projects(p.teamId).filter((x) => x.id !== p.id); for (const f of D.files[p.id] ?? []) undone.delete(f.id); delete D.files[p.id]; for (const l of [D.recent, D.shared, D.hits]) for (const k in l) l[k] = l[k].filter((f) => f.project !== p.id); if (place().project === p.id) Route.go('recents', {}, true); redraw(); run('delete-project', { id: p.id }, 'The project could not be deleted.'); } }]);
  }

  // ---- Words ---------------------------------------------------------------------------------------------------------
  const count = (n) => `${n} ${n === 1 ? 'file' : 'files'}`, big = (s) => s.charAt(0).toUpperCase() + s.slice(1), day = (t) => Kit.date(t, { day: 'numeric', month: 'long', year: 'numeric' });
  function ago(t) {
    const d = new Date(t), s = (Date.now() - d) / 1000, some = (n, w) => `${n} ${w}${n === 1 ? '' : 's'} ago`; if (!Number.isFinite(s)) return ''; if (s < 60) return 'just now'; if (s < 3600) return some(Math.floor(s / 60), 'minute');
    const days = Math.round((new Date().setHours(0, 0, 0, 0) - new Date(d).setHours(0, 0, 0, 0)) / 864e5); return days < 1 ? some(Math.floor(s / 3600) || 1, 'hour') : days === 1 ? 'yesterday' : days < 7 ? some(days, 'day') : days < 14 ? 'last week' : days < 31 ? some(Math.floor(days / 7), 'week') : days < 60 ? 'last month' : day(t);
  }
  const left = (t) => { const h = (new Date(t) - Date.now()) / 36e5; return !Number.isFinite(h) ? 'A few days left' : h > 48 ? `${Math.ceil(h / 24)} days left` : h > 24 ? '1 day left' : h > 1 ? `${Math.ceil(h)} hours left` : 'Less than an hour left'; };
  const SORTS = { edited: ['Last edited', (a, b) => new Date(b.edited) - new Date(a.edited)], opened: ['Last opened', (a, b) => (opened[b.id] ?? 0) - (opened[a.id] ?? 0) || new Date(b.edited) - new Date(a.edited)], name: ['Name', (a, b) => a.name.localeCompare(b.name, undefined, { numeric: true, sensitivity: 'base' })] };
  const sorted = (l) => [...l].sort((SORTS[look.sort] ?? SORTS.edited)[1]);

  // ---- The parts of the page -----------------------------------------------------------------------------------------
  const top = (title, actions, color) => h('header', { class: 'crown', key: 'top' }, color && h('i', { class: 'mark', style: `background:${color}` }), h('h1', { class: 'cut' }, title), h('span', { class: 'grow' }), actions);
  const makers = () => [Kit.button('Import', () => Import.open(target()), { icon: 'download', off: !target() }), Kit.button('New file', () => create(), { kind: 'primary', icon: 'plus', off: !target() })];
  const create = () => { const p = target(); if (p) Tabs.create({ project: p.id, team: p.teamId }); };
  const bar = (title, sort) => h('div', { class: 'files-bar', key: 'bar' }, h('span', { class: 'grow cut' }, title), sort && [h('button', { type: 'button', class: 'sort', 'aria-haspopup': 'menu', onclick: (e) => Kit.menu(e.currentTarget, Object.entries(SORTS).map(([k, [label]]) => ({ label, checked: look.sort === k, run: () => looks({ sort: k }) })), { right: true }) }, (SORTS[look.sort] ?? SORTS.edited)[0], icon('chevron-down', 12)),
    Kit.iconButton('grid', 'Pictures', () => looks({ view: 'grid' }), { on: look.view !== 'list' }), Kit.iconButton('list', 'List', () => looks({ view: 'list' }), { on: look.view === 'list' })]);
  const start = (name, tint, title, meta, run) => h('button', { type: 'button', class: 'start', onclick: run }, h('i', { class: 'tile', style: `color:${tint}` }, icon(name, 20)), h('span', null, h('b', null, title), h('small', null, meta)));
  const starts = () => may() && h('div', { class: 'starts', key: 'starts' }, start('plus', 'var(--accenttext)', 'New design file', 'An empty page in your drafts', () => { const p = drafts(); if (p) Tabs.create({ project: p.id, team: p.teamId }); }), start('download', 'var(--warn)', 'Import from Figma', 'Bring your .fig files', () => Import.open(drafts())), start('sparkle', 'var(--comp)', 'Draw with Claude', 'Let Claude work in your files', withClaude));
  const words = (name, title, body, actions) => h('div', { class: 'nothing', key: 'nothing' }, h('i', { class: 'round' }, icon(name, 24)), h('h2', null, title), h('p', null, body), h('div', { class: 'pair' }, actions));
  const picture = (f) => h('div', { class: 'pic', key: 'pic', use: Thumbs.use, data: { id: f.id, revn: f.revn, thumb: f.thumb, edit: may(f.team) && !f.until } });
  const named = (f) => (naming === f.id ? Kit.text({ id: 'name ' + f.id, class: 'naming', title: 'Name', value: f.name, focus: true, onset: (t) => go.renamed(f, t), onleave: () => setTimeout(() => { if (naming === f.id) { naming = null; redraw(); } }) }) : h('b', { class: 'cut', key: 'name' }, f.name || 'Untitled'));
  const doors = (f) => ({ 'data-file': f.id, 'aria-selected': String(chosen === f.id), role: 'option', onclick: (e) => { if (e.target.closest('button, label')) return; if (chosen !== f.id) { chosen = f.id; redraw(); } }, ondblclick: (e) => { if (!e.target.closest('button, label') && !f.until) go.open(f); }, oncontextmenu: (e) => { if (naming === f.id) return; if (f.until) { chosen = f.id; redraw(); } else fileMenu(f, { x: e.clientX, y: e.clientY }); } });
  const more = (f) => Kit.iconButton('more', 'More', (n) => fileMenu(f, n), { tone: 'dots' });
  const card = (where) => (f) => h('div', { key: f.id, class: cls('file', chosen === f.id && 'on'), ...doors(f) }, picture(f), h('div', { class: 'words' }, h('div', { class: 'names' }, named(f), h('small', { class: 'cut' }, [where && projectName(f.project), look.sort === 'opened' && opened[f.id] ? `opened ${ago(opened[f.id])}` : ago(f.edited)].filter(Boolean).join(', ').replace(/^./, (c) => c.toUpperCase()))), f.shared && h('span', { class: 'badge' }, 'Library'), more(f)));
  const row = (where) => (f) => h('div', { key: f.id, class: cls('entry', chosen === f.id && 'on'), ...doors(f) }, picture(f), h('div', { class: 'names' }, named(f)), where && h('span', { class: 'cell cut' }, projectName(f.project)), h('span', { class: 'cell' }, big(ago(f.edited))), !where && h('span', { class: 'cell' }, day(f.made)), h('span', { class: 'tag' }, f.shared && h('span', { class: 'badge' }, 'Library')), more(f));
  const ghosts = () => h('div', { class: 'cards', key: 'ghosts', 'aria-busy': 'true' }, Array.from({ length: 8 }, (_, i) => h('div', { class: 'file ghost', key: i }, h('div', { class: 'pic' }), h('div', { class: 'words' }, h('i')))));
  const shelf = (all, where) => { const l = sorted(all); return look.view === 'list' ? h('div', { class: 'lines', key: 'lines', role: 'listbox', 'aria-label': 'Files' }, h('div', { class: 'heads', key: 'heads' }, h('span', { class: 'names' }, 'Name'), where && h('span', { class: 'cell' }, 'Project'), h('span', { class: 'cell' }, 'Edited'), !where && h('span', { class: 'cell' }, 'Made'), h('span', { class: 'tag' })), l.map(row(where))) : h('div', { class: 'cards', key: 'cards', role: 'listbox', 'aria-label': 'Files' }, l.map(card(where))); };
  /** The answer that is there, the reason why there is none, or grey cards for as long as it takes. */
  const answer = (keys, all, then) => (all ? then(all) : keys.some((k) => bad.has(k)) ? words('warning', 'The server did not answer', 'Check your connection. Your files are safe.', Kit.button('Try again', () => { bad.clear(); redraw(); refresh(); }, { kind: 'primary' })) : ghosts());

  const VIEWS = {
    recents() {
      const ids = D.teams.map((t) => t.id), there = ids.length && ids.some((id) => D.recent[id]) ? ids.flatMap((id) => D.recent[id] ?? []) : null, whole = ids.every((id) => D.recent[id]);
      return [top('Recents', makers()), starts(), answer(['me', 'teams', ...ids.map((id) => 'recent ' + id)], there?.length || whole ? there : null, (all) => (all.length ? [bar('Files', true), shelf(all, true)] : words('file', 'No files yet', 'Start with an empty file or bring one in.', makers())))];
    },
    project(p) {
      const it = project(p.project), all = D.files[p.project], known = it || !at.has('projects ' + (p.team ?? team()?.id)), title = it ? (it.isDefault ? 'Drafts' : it.name) : ''; if (!known) return [top('Project'), words('folder', 'This project is not here any more', 'It was deleted, or you no longer have access to it.', Kit.button('Go to Recents', () => Route.go('recents')))];
      return [top(title, [it && !it.isDefault && Kit.iconButton('more', 'Project menu', (n) => projectMenu(it, n)), may(it?.teamId) && makers()], it && !it.isDefault && hue(it.id)), answer(['files ' + p.project, 'teams'], all, (l) => (l.length ? [bar(count(l.length), true), shelf(l, false)] : words('file', it?.isDefault ? 'No drafts yet' : 'No files in this project yet', 'Start with an empty file or bring one in.', may(it?.teamId) && makers())))];
    },
    libraries() {
      const own = team()?.id, all = D.shared[own]?.filter((f) => f.shared);
      return [top('Libraries'), answer(['shared ' + own, 'projects ' + own, 'teams'], all, (l) => (l.length ? [bar(count(l.length), true), shelf(l, true)] : words('library', 'No shared libraries yet', 'Other files can use the components, colors and styles of a library. To make one, open the menu of a file and choose “Add to shared libraries”.')))];
    },
    search(p) { const all = D.hits[p.find]; return [top(p.find ? `Results for “${p.find}”` : 'Search'), p.find ? answer(['hits ' + p.find], all, (l) => (l.length ? [bar(`${count(l.length)}${D.teams.length > 1 ? ', in all your teams' : ''}`, true), shelf(l, true)] : words('search', 'Nothing found', 'Try a part of the name of the file.'))) : words('search', 'Find a file', 'Type a part of its name.')]; },
    trash() {
      const own = team()?.id, all = D.trash[own], edit = may(); return [top('Trash', all?.length && edit ? [Kit.button('Restore all', () => go.back(all)), Kit.button('Empty trash', () => go.erase(all))] : null), answer(['trash ' + own, 'teams'], all, (l) => (l.length ? [bar('Files here are removed for good when their time is up.'), h('div', { class: 'lines bin', key: 'bin' }, h('div', { class: 'heads', key: 'heads' }, h('span', { class: 'names' }, 'Name'), h('span', { class: 'cell' }, 'Project'), h('span', { class: 'cell' }, 'Time left'), h('span', { class: 'doing' })),
        [...l].sort((a, b) => new Date(a.until) - new Date(b.until)).map((f) => h('div', { key: f.id, class: cls('entry', chosen === f.id && 'on'), ...doors(f) }, picture(f), h('div', { class: 'names' }, h('b', { class: 'cut' }, f.name || 'Untitled')), h('span', { class: 'cell cut' }, projectName(f.project) || 'Deleted project'), h('span', { class: 'cell' }, h('span', { class: cls('badge', new Date(f.until) - Date.now() < 1728e5 ? 'soon' : 'plain') }, left(f.until))), h('span', { class: 'doing' }, edit && [Kit.button('Restore', () => go.back([f])), Kit.iconButton('trash', 'Delete forever', () => go.erase([f]))]))))] : words('trash', 'The trash is empty', 'Files you delete wait here for a few days.')))];
    },
  };
  const ofTeam = (v) => ['trash', 'libraries'].includes(v) || !!PAGES[v]?.team;
  const board = Kit.panel({ name: 'board', on: 'claude', view: () => { const p = place(), v = p.view && !VIEWS[p.view] && !PAGES[p.view] ? 'recents' : p.view; return v ? h('div', { class: 'desk', key: [v, p.project, ofTeam(v) && look.team].join() }, VIEWS[v] ? VIEWS[v](p) : PAGES[v].view(p)) : null; } });
  board.node.classList.add('scroll'); board.node.addEventListener('click', (e) => { if (chosen && !e.target.closest('[data-file], button')) { chosen = null; redraw(); } });

  // ---- The side ------------------------------------------------------------------------------------------------------
  const face = (name, photo, color) => (photo ? h('img', { class: 'who', src: Server.picture(photo), alt: '' }) : h('i', { class: 'who', style: `background:${color}` }, (name.trim()[0] ?? '?').toUpperCase()));
  const nav = (name, label, on, run, n) => h('button', { type: 'button', key: label, class: cls('nav', on && 'on'), 'aria-current': on ? 'page' : null, onclick: run }, icon(name), h('span', { class: 'grow cut' }, label), n ? h('small', null, String(n)) : null);
  let typed = 0; const find = (t) => { clearTimeout(typed); typed = setTimeout(() => { const word = t.trim(), p = place(); if (word === (p.view === 'search' ? p.find : '')) return; if (p.view !== 'search') before = p.view ? p : null; word ? Route.go('search', { find: word }, p.view === 'search') : before ? Route.go(before.view, before, true) : Route.go('recents', {}, true); }, 260); };
  const switchTeam = (t) => { looks({ team: t.id }); const p = place(); if (p.view === 'recents' || p.view === 'search') refresh(); else ofTeam(p.view) && !(t.isDefault && PAGES[p.view]?.team === 'shared') ? Route.go(p.view, { team: t.id }) : Route.go('recents'); };
  const teamMenu = (n) => { const t = team(); Kit.menu(n, [...D.teams.map((x) => ({ label: teamName(x), checked: x.id === t?.id, run: () => switchTeam(x) })), '-', !CONFIG.offline && { label: 'New team', run: () => People.create() },
    t && !t.isDefault && { label: 'Members', run: () => Route.go('members', { team: t.id }) }, t && !t.isDefault && { label: 'Team settings', run: () => Route.go('team', { team: t.id }) }], { width: 224 }); };
  const accountMenu = (n) => Kit.menu(n, [{ label: Shell.light() ? 'Dark theme' : 'Light theme', icon: 'eye', run: () => Account.theme(Shell.light() ? 'dark' : 'light') }, { label: 'Settings', icon: 'gear', run: () => Route.go('profile') }, '-', !CONFIG.offline && { label: 'Log out', run: () => logOut() }], { width: 224 });
  /** Leaves this account behind: nothing of it stays on this computer. `to`: where to go then. */
  const leave = (to = location.pathname) => { forget(); none(); location.replace(to); };
  /** The server wants to hear who leaves, and does nothing when that is somebody else, so it is asked first who is signed in. Single sign-on may want to end its own session too. */
  async function logOut(to) { let r = null; try { const p = await Server.me(); if (p) r = await Server.call('logout', { 'profile-id': p.id }); } catch (e) { console.warn('[Studio]', e.message); return Kit.toast('The server did not answer. You are still signed in.', { bad: true }); } leave(/^https?:/.test(r?.redirectUri ?? '') ? r.redirectUri : to); }
  const side = Kit.panel({ name: 'side', on: 'claude', view: () => {
    const p = place(), t = team(), d = drafts(), own = projects().filter((x) => !x.isDefault).sort((a, b) => b.isPinned - a.isPinned || a.name.localeCompare(b.name, undefined, { numeric: true, sensitivity: 'base' }));
    return [h('button', { type: 'button', class: 'team', key: 'team', 'aria-haspopup': 'menu', 'aria-label': 'Team', onclick: (e) => teamMenu(e.currentTarget) }, t && face(teamName(t), t.photo, hue(t.id)), h('b', { class: 'grow cut' }, teamName(t)), icon('chevron-down')),
      Kit.text({ id: 'search', class: 'seek', title: 'Search', placeholder: 'Search', value: p.view === 'search' ? p.find : '', lead: icon('search'), ontype: find }), h('kbd', { class: 'hint', key: 'hint', hidden: p.view === 'search' }, Kit.keyName('mod+k')),
      nav('clock', 'Recents', p.view === 'recents', () => Route.go('recents')), nav('file', 'Drafts', p.view === 'project' && p.project === d?.id, () => d && Route.go('project', { team: d.teamId, project: d.id }), d?.count), nav('library', 'Libraries', p.view === 'libraries', () => t && Route.go('libraries', { team: t.id })), nav('font', 'Fonts', p.view === 'fonts', () => t && Route.go('fonts', { team: t.id })),
      h('div', { class: 'caption', key: 'caption' }, h('span', { class: 'grow' }, 'Projects'), may() && t && Kit.iconButton('plus', 'New project', newProject)),
      h('div', { class: 'projects scroll', key: 'projects' }, own.map((x) => h('button', { type: 'button', key: x.id, class: cls('nav', p.project === x.id && p.view === 'project' && 'on'), onclick: () => Route.go('project', { team: x.teamId, project: x.id }), oncontextmenu: (e) => projectMenu(x, { x: e.clientX, y: e.clientY }) }, h('i', { class: 'mark', style: `background:${hue(x.id)}` }), h('span', { class: 'grow cut' }, x.name), x.isPinned && icon('star', 12), h('small', null, String(x.count)))), t && !own.length && globalThis.Object.hasOwn(D.projects, t.id) && h('p', { class: 'soft' }, 'No projects yet')),
      nav('trash', 'Trash', p.view === 'trash', () => t && Route.go('trash', { team: t.id })), nav('gear', 'Settings', !!PAGES[p.view]?.mine, () => Route.go('profile')), h('hr', { key: 'hr' }),
      D.me && h('button', { type: 'button', class: 'team', key: 'me', 'aria-haspopup': 'menu', 'aria-label': 'Account', onclick: (e) => accountMenu(e.currentTarget) }, face(D.me.name, D.me.photo, Kit.tone(D.me.id)), h('span', { class: 'grow cut' }, D.me.name), icon('more'))];
  } });
  const redraw = () => { board.redraw(); side.redraw(); if (Route.kind() === 'home' && (D.teams.length || bad.size)) Shell.shown(); };

  function withClaude() {
    const step = (n, title, body) => h('li', null, h('i', { class: 'round' }, String(n)), h('div', null, h('b', null, title), h('p', null, body)));
    const box = Kit.dialog({ title: 'Draw with Claude', width: 440, view: () => [h('p', { class: 'soft' }, 'Claude draws straight into the file you have open. You see every step, and undo works as always.'), h('ol', { class: 'steps' }, step(1, 'Connect Claude once', 'In the start window of this app, press “Copy Claude config” and paste it into Claude.'), step(2, 'Open a file here', 'Claude works in the file that is on screen.'), step(3, 'Say what you need', 'For example: “Draw a sign-in screen for a travel app in my open file.”'))], foot: () => [Kit.button('Close', () => box.close()), Kit.button('New design file', () => { box.close(); const p = drafts(); if (p) Tabs.create({ project: p.id, team: p.teamId }); }, { kind: 'primary', off: !drafts() })] });
  }

  // ---- Keys ----------------------------------------------------------------------------------------------------------
  const cardsNow = () => [...board.node.querySelectorAll('[data-file]')], here = (id = chosen) => (place().view === 'trash' ? [D.trash] : [D.recent, D.files, D.shared, D.hits]).flatMap((l) => Object.values(l)).flat().find((f) => f.id === id);
  const near = (id) => { const all = cardsNow().map((n) => n.dataset.file), i = all.indexOf(id); return all[i + 1] ?? all[i - 1] ?? null; };
  function step(dx, dy) {
    const all = cardsNow(); if (!all.length) return; const now = all.find((n) => n.dataset.file === chosen); let to = all[0];
    if (now) { const b = now.getBoundingClientRect(), x = b.left + b.width / 2; if (dx) to = all[all.indexOf(now) + dx] ?? now; else { const rows = all.map((n) => ({ n, b: n.getBoundingClientRect() })).filter((o) => (dy > 0 ? o.b.top > b.top + 4 : o.b.top < b.top - 4)); const line = rows.length ? (dy > 0 ? Math.min : Math.max)(...rows.map((o) => o.b.top)) : null; to = rows.filter((o) => Math.abs(o.b.top - line) < 4).sort((p, q) => Math.abs(p.b.left + p.b.width / 2 - x) - Math.abs(q.b.left + q.b.width / 2 - x))[0]?.n ?? now; } }
    chosen = to.dataset.file; board.now(); to.scrollIntoView({ block: 'nearest' });
  }
  /** True when the key was for Home. */
  function key(e) {
    const mod = e.ctrlKey || e.metaKey, k = e.key.toLowerCase(), f = chosen && here(), edit = f && !f.until && may(f.team);
    if (mod && !e.altKey && !e.shiftKey && (k === 'k' || k === 'f')) { side.node.querySelector('.seek input')?.focus(); return true; } if (mod && k === 'n') { create(); return true; } if (e.altKey && k === 'm') { Account.theme(Shell.light() ? 'dark' : 'light'); return true; } if (Route.kind() !== 'home') return false;
    if (mod && k === 'd') { if (edit && !e.repeat) go.copy(f); return true; } if (mod || e.altKey) return false; if (k === '/') { side.node.querySelector('.seek input')?.focus(); return true; }
    if (k.startsWith('arrow')) { step(...{ arrowleft: [-1, 0], arrowright: [1, 0], arrowup: [0, -1], arrowdown: [0, 1] }[k]); return true; }
    if (!f) return false; if (e.repeat && ['enter', 'f2', 'delete', 'backspace'].includes(k)) return true; if (k === 'enter') { if (!f.until) go.open(f); } else if (k === 'f2') { if (edit) go.rename(f); } else if (k === 'delete' || k === 'backspace') { if (f.until) { if (may(f.team)) go.erase([f]); } else if (edit) go.bin(f); } else if (k === 'escape') { chosen = null; redraw(); } else return false; return true;
  }

  // ---- Coming and going ------------------------------------------------------------------------------------------------
  let was = null, fresh = 0;
  /** After every change of place: another page starts at its top and asks the server. */
  function arrive() { const p = place(), now = JSON.stringify(p), same = was === now; if (!same) clearTimeout(typed); was = now; if (p.view) last = p; if (!same) { if (was && !p.view.startsWith?.('search')) naming = null; chosen = null; board.node.scrollTop = 0; } redraw(); if (!same || Date.now() - fresh > 5000) { fresh = Date.now(); refresh(); } document.title = p.view === 'recents' ? 'Home' : p.view === 'trash' ? 'Trash' : p.view === 'libraries' ? 'Libraries' : p.view === 'search' ? 'Search' : PAGES[p.view]?.title ?? (p.view ? projectName(p.project) || 'Home' : document.title); }
  addEventListener('focus', () => { if (board.node.isConnected && Route.kind() === 'home' && Date.now() - fresh > 5000) { fresh = Date.now(); refresh(); } });
  Server.onout(() => { if (Route.kind() === 'home') out(); });
  /** The parts of a page with settings: the row of tabs [[view, label]], one line {lead: in front of it, tall}, and the column they stand in. */
  const tabs = (list, now, right) => h('nav', { class: 'pills', key: 'pills', role: 'tablist' }, list.filter(Boolean).map(([view, label]) => h('button', { type: 'button', role: 'tab', key: view, class: view === now ? 'on' : '', 'aria-selected': String(view === now), onclick: () => Route.go(view, { team: PAGES[view]?.team ? look.team ?? team()?.id : null }) }, label)), h('span', { class: 'grow' }), right);
  const setting = (title, note, controls, { lead, tall } = {}) => h('div', { class: cls('setting', tall && 'tall'), key: title }, lead, h('div', { class: 'names' }, h('b', null, title), note && h('small', null, note)), h('div', { class: 'does' }, controls)), pane = (...kids) => h('div', { class: 'pane', key: 'pane' }, kids);
  /**
   * A page of its own in the sheet: {title (of the window), view: (place) => tree, load: (team id) => asks the server, team: true when it is about the
   * chosen team, 'shared' when your own team does not have it, mine: true for your account}. What it learns goes into `D.more`, so that nothing stays for the next person.
   */
  const page = (name, o) => { PAGES[name] = o; };
  return {
    page, tabs, setting, pane, D, at, bad, ask, load, run, team, teamName, may, place, top, words, answer, ago, day, face, hue, out, leave, logOut, again, redraw: () => redraw(), refetch: () => refresh(), pick: (id) => looks({ team: id }),
    side, board: { ...board, start() { was = null; board.start(); Thumbs.start(); }, stop() { board.stop(); Thumbs.stop(); } }, arrive, key, refresh: () => again('recent', 'files', 'shared', 'projects'), forget, target, drafts, projectName,
    /** Back to where Home was left. */
    back: (again) => Route.go(VIEWS[last.view] || PAGES[last.view] ? last.view : 'recents', last, again),
    /** A file came on screen: that is what 'Last opened' goes by. */
    opened(id) { opened[id] = Date.now(); const all = Object.entries(opened); if (all.length > 300) for (const [k] of all.sort((a, b) => a[1] - b[1]).slice(0, 100)) delete opened[k]; store.set(OPENED, opened); }, teamOf: (id) => project(id)?.teamId ?? null, drop,
  };
})();
