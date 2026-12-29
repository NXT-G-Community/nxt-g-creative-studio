// Sharing a file, over the canvas and in a presentation: who can open it, the link for the team, and links to the presentation for
// everybody else. Nobody can open the address of such a link inside the app as a visitor would, and it is never shown: the app only
// knows its own address, and the right one gets into it on the way to the clipboard.
const Share = (() => {
  const { icon, button, iconButton } = Kit, P = Engine.show, MOST = 200, say = (e) => console.warn('[Studio] share', e?.message ?? e), some = (n, one, more) => `${Kit.count(n)} ${n === 1 ? one : more}`, bad = (text) => Kit.toast(text, { bad: true });
  const ROLES = { owner: 'Owner', admin: 'Admin', editor: 'Editor', viewer: 'Viewer' }, rank = (m) => (m.isOwner ? 'owner' : m.isAdmin ? 'admin' : m.canEdit ? 'editor' : 'viewer');
  /**
   * it: the file the window is about, {id, name, team, people: null | 'bad' | [...], part: 'all' | 'new', pages: a Set and comment for a new link, busy: what is on its way, wrong}.
   * known: file → {list: its links, all: false while there may be others}. The server lists the links only together with the whole file, so they are asked for by hand, once. A presentation knows them when it began with a question to the server.
   */
  let box = null, it = null; const known = new Map(), draw = () => box?.redraw(), here = (own) => P.file().id === own.id;
  const mine = () => Home.D.me?.id ?? null, teamOf = (own) => Home.D.teams.find((t) => t.id === own.team) ?? null, links = (own) => (P.allLinks() ? { list: P.links(), all: true } : known.get(own.id) ?? { list: [], all: false });
  /** Keeps the links here, and in the engine while it plays the file. */
  function keep(own, fn, all = links(own).all) { const list = fn(links(own).list); known.set(own.id, { list, all }); if (Route.kind() === 'show' && here(own)) P.setLinks(list); draw(); }
  const why = (e, own) => Account.why(e, { 'object-not-found': 'Your role does not allow that any more, or the file is gone.', ...own });

  // ---- The team -----------------------------------------------------------------------------------------------------------
  async function people(own) {
    own.people = null; draw(); try {
      await Promise.all([!mine() && Home.load.me(), Home.load.teams()]); const t = teamOf(own); if (!t) throw new Error('the team did not come');
      own.people = t.isDefault ? [] : (await Server.call('get-team-members', { 'team-id': own.team })).map((m) => ({ id: m.id, name: String(m.name || m.fullname || m.email || 'Somebody').trim(), email: m.email ?? '', photo: m.photoId ?? null, role: rank(m), since: +new Date(m.createdAt) || 0 })).sort((a, b) => (b.role === 'owner') - (a.role === 'owner') || a.since - b.since);
    } catch (e) { say(e); own.people = 'bad'; } if (it === own) draw();
  }
  /** Other windows take the place of this one. It comes back when nothing came of them, and after a question. */
  async function invite() { const own = it; if ((await People.invite(own.team)) === null && here(own)) show(own); }
  async function copy(text, said) { try { await navigator.clipboard.writeText(text); Kit.toast(said); return true; } catch (e) { say(e); bad('The link could not be copied. Click “Copy link” once more.'); return false; } }

  /** Out of the personal space into a team, where others can open it. The page loads again, because the file has another address then. */
  async function move() {
    const own = it, teams = Home.D.teams.filter((t) => !t.isDefault && t.permissions?.canEdit !== false), projects = () => (Home.D.projects[team] ?? []).filter((p) => !p.deletedAt).sort((a, b) => !!b.isDefault - !!a.isDefault), to = () => projects().find((p) => p.id === project) ?? projects()[0]; let team = teams[0].id, project = null, again = () => {};
    const load = () => Home.load.projects(team).then(() => again()), used = Engine.library.libraries().length > 1, line = (label, field) => h('div', { class: 'joins wider', key: label }, h('b', { class: 'grow' }, label), field); load();
    const done = await Kit.form({ title: 'Move to a team', width: 400, yes: 'Move file', view: (redraw) => { again = redraw; return [h('p', { class: 'soft lead', key: 'lead' }, `Everybody in the team can open “${own.name}” then.`),
      line('Team', Kit.select({ title: 'Team', value: team, options: teams.map((t) => ({ value: t.id, label: t.name })), onset: (v) => { team = v; project = null; load(); redraw(); } })), line('Project', Kit.select({ title: 'Project', value: to()?.id, shown: to() ? undefined : 'Loading...', off: !to(), options: projects().map((p) => ({ value: p.id, label: p.isDefault ? 'Drafts' : p.name })), onset: (v) => { project = v; redraw(); } })),
      used && h('div', { class: 'note', key: 'note' }, icon('info'), h('span', { class: 'grow' }, 'Libraries of your personal space stay there. What uses them keeps its look, but gets no more updates.'))]; },
    send: async () => {
      const p = to(); if (!p) return 'The projects of this team did not come. Choose the team once more.'; if (!(await Engine.sendAll())) return 'Your last changes did not reach the server yet. Check your connection and try again.';
      try { await Server.call('move-files', { ids: [own.id], 'project-id': p.id }); } catch (e) { say(e); return why(e, { 'object-not-found': 'You may not add files to this project.', else: 'This team cannot take the file. Try another one.' }); } return null;
    } });
    if (done) location.assign(Route.fileUrl({ team, file: own.id })); else if (here(own)) show(own);
  }

  // ---- Links for everybody --------------------------------------------------------------------------------------------------
  const address = (l) => { const first = P.pages().find((p) => l.pages.includes(p.id)); return first && `${location.origin}${location.pathname}?${new URLSearchParams({ screen: 'viewer', 'file-id': it.id, 'page-id': first.id, section: 'interactions', index: '0', zoom: 'fit', 'share-id': l.id })}`; };
  const link = (l) => ({ id: l.id, pages: l.pages ?? [], comment: l.whoComment === 'all', inspect: l.whoInspect === 'all', owner: l.ownerId ?? null });
  /** The whole file comes along with this answer; only its links are kept. */
  async function find() {
    const own = it; if (own.busy) return; own.busy = 'find'; own.wrong = null; draw();
    try { const list = ((await Server.call('get-view-only-bundle', { 'file-id': own.id })).shareLinks ?? []).map(link); keep(own, () => list, true); } catch (e) { say(e); own.wrong = why(e); } own.busy = null; draw();
  }
  async function make() {
    const own = it, pages = P.pages().map((p) => p.id).filter((id) => own.pages.has(id)); if (own.busy || !pages.length) return; own.busy = 'make'; own.wrong = null; draw(); let l = null;
    try { l = link(await Server.call('create-share-link', { 'file-id': own.id, pages, 'who-comment': own.comment ? 'all' : 'team', 'who-inspect': 'team' })); } catch (e) { say(e); own.wrong = why(e); own.busy = null; if (it !== own || !box) bad(`The link was not made. ${own.wrong}`); return draw(); }
    own.busy = null; own.part = 'all'; own.fresh = l.id; keep(own, (list) => [...list.filter((x) => x.id !== l.id), l]); if (it !== own || !box) return Kit.toast('The link is made. You find it under Share.');
    try { await navigator.clipboard.writeText(address(l)); Kit.toast('The link is made and copied'); } catch (e) { say(e); Kit.toast('The link is made. Click “Copy link” to get it.'); }
  }
  async function remove(l) {
    const own = it; if (own.busy) return; const yes = await Kit.ask({ title: 'Delete this link?', body: 'Whoever has it cannot open the presentation any more. A new link has another address.', yes: 'Delete link', danger: true }); if (!here(own)) return; show(own); if (!yes) return; own.busy = l.id; draw();
    try { await Server.call('delete-share-link', { id: l.id }); own.busy = null; keep(own, (list) => list.filter((x) => x.id !== l.id)); Kit.toast('The link is deleted'); } catch (e) {
      say(e); own.busy = null; if (e.type === 'not-found' && P.rights().edit) return keep(own, (list) => list.filter((x) => x.id !== l.id)); // somebody else was faster
      bad(why(e, { 'not-share-link-owner': 'Only who made this link, or an admin of the team, can delete it.' })); draw();
    }
  }

  // ---- The window --------------------------------------------------------------------------------------------------------------
  const row = (key, lead, title, note, ...does) => h('div', { class: 'item', key }, lead.tag ? lead : h('i', { class: 'tile' }, icon(lead)), h('div', { class: 'names' }, h('b', { class: 'cut' }, title), h('small', null, note)), does), wrongLine = (text) => text && h('p', { class: 'wrong', role: 'alert', key: 'wrong' }, icon('warning'), h('span', null, text));
  function team() {
    const t = teamOf(it), all = it.people, r = P.rights(); if (all === 'bad') return row('team', 'users', 'The people of this team did not come', 'Check your connection.', button('Try again', () => people(it))); if (!t || !all) return h('div', { class: 'item', key: 'team', role: 'status' }, h('i', { class: 'tile' }, h('i', { class: 'turn' })), h('span', { class: 'soft' }, 'Looking who can open it...'));
    const others = Home.D.teams.some((x) => !x.isDefault && x.permissions?.canEdit !== false);
    if (t.isDefault) return row('team', 'lock', 'In your personal space', others ? 'Only you can open this file. Move it to a team to work on it with others.' : 'Only you can open this file. To work on it with others, make a team at Home first.', others && r.edit && Route.kind() === 'editor' && button('Move to a team', move));
    const face = (m) => Home.face(m.name, m.photo, Kit.tone(m.id));
    return [row('team', Home.face(t.name, t.photo, Home.hue(t.id)), t.name, `${some(all.length, 'person', 'people')} can open this file`, (r.admin || r.owner) && button('Invite people', invite)),
      h('div', { class: 'folks scroll', key: 'mates', role: 'list', 'aria-label': 'People' }, all.slice(0, MOST).map((m) => h('div', { class: 'folk', role: 'listitem', key: m.id }, face(m), h('span', { class: 'cut grow', 'data-tip': m.email }, m.name, m.id === mine() && h('span', { class: 'soft' }, ' (you)')), h('span', { class: 'soft' }, ROLES[m.role]))), all.length > MOST && h('p', { class: 'soft', key: 'rest' }, `And ${some(all.length - MOST, 'other', 'others')}`)),
      row('link', 'link', 'Link to this file', `Opens it for the people of “${t.name}”`, button('Copy link', () => copy(Route.fileUrl({ team: it.team, file: it.id }), 'Link copied')))];
  }
  /** The pages of a link in words, in the order of the file. */
  function named(l) { const all = P.pages(), its = all.filter((p) => l.pages.includes(p.id)).map((p) => p.name); return !its.length ? 'Its pages are gone' : its.length === all.length && all.length > 1 ? `All ${all.length} pages` : its.length < 4 ? its.join(', ') : `${its.slice(0, 2).join(', ')} and ${its.length - 2} more`; }
  function everybody() {
    if (!P.rights().edit) return null; const { list, all } = links(it), r = P.rights(), off = !!it.busy;
    return [row('public', 'external', 'Public links', 'Whoever has one can play the presentation in a browser, without an account.', button('New link', () => { it.part = 'new'; it.wrong = null; it.pages = new Set([(P.pages().find((p) => p.current) ?? P.pages()[0])?.id]); it.comment = false; draw(); }, { off })),
      list.slice(0, MOST).map((l) => h('div', { class: 'item public', key: l.id }, h('div', { class: 'names' }, h('b', { class: 'cut', 'data-tip': named(l) }, named(l)), h('small', null, [l.comment ? 'Visitors with an account can comment' : 'Visitors cannot comment', l.inspect && 'they see the code'].filter(Boolean).join(', '))),
        it.busy === l.id ? h('span', { class: 'soft', role: 'status' }, 'Deleting...') : [address(l) && button('Copy link', () => copy(address(l), 'Link copied'), { off, kind: l.id === it.fresh ? 'primary' : 'secondary' }), (r.admin || r.owner || (l.owner && l.owner === mine())) && iconButton('trash', 'Delete link', () => remove(l), { off, tone: 'quiet' })])),
      !all && h('div', { class: 'item public', key: 'find' }, h('span', { class: 'soft grow', role: it.busy === 'find' ? 'status' : null }, it.busy === 'find' ? 'Looking for the links. A large file takes a moment.' : list.length ? 'There may be older links.' : 'Links made before are not shown yet.'), button(list.length ? 'Show all' : 'Show links', find, { off })),
      all && !list.length && h('p', { class: 'soft none-yet', key: 'none' }, 'There are no public links yet.'), wrongLine(it.wrong)];
  }
  function maker() {
    const pages = P.pages(), n = pages.filter((p) => it.pages.has(p.id)).length, off = !!it.busy, flip = (id) => { it.pages.has(id) ? it.pages.delete(id) : it.pages.add(id); draw(); };
    return [h('p', { class: 'soft', key: 'lead' }, 'It plays in the browser of whoever has it, in the plain viewer of your server, until you delete it.'),
      h('div', { class: 'pagepick', key: 'pages', role: 'group', 'aria-label': 'Pages' }, pages.length > 1 && Kit.check(`All ${pages.length} pages`, n === pages.length ? true : n ? Engine.MIXED : false, () => { it.pages = new Set(n === pages.length ? [] : pages.map((p) => p.id)); draw(); }, { off }), h('div', { class: 'scroll', key: 'each' }, pages.map((p) => h('div', { key: p.id }, Kit.check(h('span', { class: 'cut' }, p.name || 'Page'), it.pages.has(p.id), () => flip(p.id), { off }))))),
      h('div', { class: 'item', key: 'talk' }, h('div', { class: 'names' }, h('b', null, 'Visitors can comment'), h('small', null, 'Only those who have an account on this server. All others just look.')), Kit.toggle({ title: 'Visitors can comment', value: it.comment, off, run: (yes) => { it.comment = yes; draw(); } })),
      h('div', { class: 'note', key: 'note' }, icon('info'), h('span', { class: 'grow' }, 'You and your team see the whole file with this link. To see what visitors see, open it in a browser where nobody is signed in.')), wrongLine(it.wrong),
      h('div', { class: 'ends', key: 'ends' }, button('Back', () => { it.part = 'all'; it.wrong = null; draw(); }, { off }), h('button', { type: 'button', key: 'yes', class: 'btn primary', disabled: off || !n, onclick: make }, off ? h('i', { class: 'turn' }) : null, h('span', null, 'Make link')))];
  }
  function show(own) {
    it = own; let off = null; box = Kit.dialog({ title: `Share “${own.name}”`, width: 480, closed: () => { off?.(); box = null; if (own.busy !== 'make') own.part = 'all'; }, view: () => h('div', { class: 'sharing', key: own.part }, own.part === 'new' ? maker() : [team(), everybody()]) });
    off = Engine.on('rights links pages', () => { if (here(own)) draw(); else box?.close(); });
  }
  /** Opens the window for the file on screen. */
  function open() { const f = P.file(); if (box || CONFIG.offline || !f.id || !f.team) return; const own = { id: f.id, name: f.name || 'Untitled', team: f.team, people: null, part: 'all', pages: new Set(), comment: false, busy: null, wrong: null, fresh: null }; if (P.allLinks()) known.set(own.id, { list: P.links(), all: true }); else if (known.has(own.id)) known.set(own.id, { list: known.get(own.id).list, all: false }); show(own); people(own); }
  return { open };
})();
