// The team: who is in it, who is invited, its name and picture, leaving and deleting it, and its webhooks.
// Two things decide how this looks. Whether an email of the server arrives cannot be known, so an invitation is a link to copy. And
// somebody who has an account may be in the team at once, which the answer does not say, so after inviting it is asked who is there.
const People = (() => {
  const { icon, button, iconButton, cls } = Kit, ROLES = [['admin', 'Admin'], ['editor', 'Editor'], ['viewer', 'Viewer']].map(([value, label]) => ({ value, label })), NAMES = { owner: 'Owner', admin: 'Admin', editor: 'Editor', viewer: 'Viewer' };
  const MAY = { admin: 'Admins can change every file, invite people and set their roles.', editor: 'Editors can change every file of this team.', viewer: 'Viewers can open every file and comment, but change nothing.' };
  const GROUP = 25, MOST = 200, HOOKS = 8; // so many invitations at once; so many lines are drawn; so many webhooks a team can have
  const say = (e) => console.warn('[Studio]', e?.message ?? e), redraw = () => Home.redraw(), mine = () => Home.D.me?.id ?? null, teamOf = (id) => Home.D.teams.find((t) => t.id === id) ?? null, admin = (t) => !!t?.permissions?.isAdmin;
  const some = (n, one, more = one + 's') => `${Kit.count(n)} ${n === 1 ? one : more}`, listed = (l) => (l.length > 3 ? `${l.slice(0, 2).join(', ')} and ${l.length - 2} more` : l.length > 1 ? `${l.slice(0, -1).join(', ')} and ${l.at(-1)}` : l[0] ?? ''), are = (l) => (l.length === 1 ? 'is' : 'are');
  const hooksOn = () => Server.flag('webhooks', false); // without it the server takes webhooks and never uses them

  // ---- What the server says ----------------------------------------------------------------------------------------------
  const NOT_YOURS = 'Your role in this team does not allow that any more.', AWAY = 'The server did not answer. Try again in a moment.', WHY = {
    offline: 'The server did not answer. Look whether it worked before you try again.', 'insufficient-permissions': NOT_YOURS, 'object-not-found': NOT_YOURS, 'member-does-not-exist': 'This person is not in the team any more.',
    'cant-change-role-to-owner': 'This person is the owner now, and the owner has no other role.', 'cant-promote-to-owner': 'Only the owner can hand the team over.', 'cant-remove-owner': 'The owner cannot be removed.', 'cant-remove-yourself': 'To go yourself, choose “Leave team”.',
    'no-enough-members-for-leave': 'You are the only one here now. Delete the team instead.', 'owner-cant-leave-team': 'You are the owner now. Hand the team over first.', 'only-owner-can-delete-team': 'Only the owner can delete this team.', 'non-deletable-team': 'Your personal team cannot be deleted.',
    'not-allowed': 'The organization of this team does not allow that.', 'email-not-organization-member': 'The organization of this team lets in only its own people.', 'max-quote-reached': 'This is as much as your server allows. Ask the person who runs it.', 'params-validation': 'The server did not take that. Look at what you typed.',
  };
  const why = (e, own = {}) => (e.status === 429 ? 'That was a lot at once. Wait a minute and try again.' : /^nitrate/.test(e.type ?? '') || [502, 503, 504].includes(e.status) ? 'The server is busy. Try again in a moment.' : own[e.code] ?? WHY[e.code] ?? 'That did not work. Try again in a moment.');
  const rank = (m) => (m.isOwner ? 'owner' : m.isAdmin ? 'admin' : m.canEdit ? 'editor' : 'viewer'), address = (u) => (typeof u === 'string' ? u : u?.host ? `${u.scheme ?? 'https'}://${u.host}${u.port ? ':' + u.port : ''}${u.path ?? ''}${u.query ? '?' + u.query : ''}` : ''); // the server may write an address as an object
  const READ = {
    people: ['get-team-members', (l) => l.map((m) => ({ id: m.id, name: (m.name || m.fullname || m.email || 'Somebody').trim(), email: (m.email ?? '').toLowerCase(), photo: m.photoId ?? null, role: rank(m), since: +new Date(m.createdAt) || 0 })).sort((a, b) => (b.role === 'owner') - (a.role === 'owner') || a.since - b.since)],
    invited: ['get-team-invitations', (l) => l.map((i) => ({ email: String(i.email).toLowerCase(), role: i.role, over: !!i.expired }))],
    hooks: ['get-webhooks', (l) => l.map((w) => ({ id: w.id, uri: address(w.uri), type: w.mtype, on: !!w.isActive, error: w.errorCode ?? null, by: w.profileId ?? null }))],
  };
  const turns = new Map(), next = (key) => { const n = (turns.get(key) ?? 0) + 1; turns.set(key, n); return n; }, of = (what, id) => Home.D.more[what]?.[id] ?? null;
  /** Asks, also while an older question is on its way. The older answer is not kept then, and none of somebody who has logged out meanwhile. */
  async function read(what, id) { const key = `${what} ${id}`, n = next(key), more = Home.D.more, [name, make] = READ[what], l = make((await Server.call(name, { 'team-id': id })) ?? []); if (turns.get(key) === n) { (more[what] ??= {})[id] = l; Home.bad.delete(key); redraw(); } return l; }
  const ask = (what, id) => Home.ask(`${what} ${id}`, () => read(what, id));
  /** Changes a list here, after the server has done the same. */
  const put = (what, id, fn) => { next(`${what} ${id}`); const l = of(what, id); if (l) Home.D.more[what][id] = fn(l); redraw(); }, sync = (what, id) => read(what, id).catch(say);
  const busy = new Set();
  /** Does one thing at a time to a line or the team: a second click while the first is on its way does nothing. Null when it did not work, and then it is said why; `own` are sentences by code, or a function that makes one. */
  async function work(key, run, own) {
    if (busy.has(key)) return null; busy.add(key); redraw();
    try { return (await run()) ?? true; } catch (e) { say(e); Kit.toast(typeof own === 'function' ? own(e) : why(e, own), { bad: true }); if ([0, 400, 403, 404].includes(e.status)) Home.refetch(); return null; } finally { busy.delete(key); redraw(); } // a refusal means that this page was not up to date, and only the answer may have got lost
  }
  async function copy(text, said) {
    try { await navigator.clipboard.writeText(text); Kit.toast(said); return true; } catch (e) { say(e); const box = Kit.dialog({ title: 'Copy it from here', width: 440, view: () => Kit.entry('The clipboard could not be reached', { name: 'copy', value: text, readonly: true, onfocus: (x) => x.currentTarget.select() }), foot: () => button('Done', () => box.close(), { kind: 'primary' }) }); setTimeout(() => box.node.querySelector('input')?.focus(), 30); return false; }
  }

  // ---- Members -------------------------------------------------------------------------------------------------------------
  let find = '', open = null; // open: the line whose menu is shown
  function menu(key, at, items) { open = key; redraw(); Kit.menu(at, items, { right: true, closed: () => { if (open === key) { open = null; redraw(); } } }); }
  const lineProps = (key, items) => ({ key, class: cls('person', open === key && 'on'), role: 'listitem', oncontextmenu: (e) => { if (!e.target.closest('input')) menu(key, { x: e.clientX, y: e.clientY }, items()); } });
  const more = (key, items, always) => iconButton('more', 'More', (n) => menu(key, n, items()), { tone: always ? null : 'dots' });

  async function setRole(t, m, role) {
    if (role === m.role) return; const me = m.id === mine(), a = `${role === 'editor' ? 'an' : 'a'} ${role}`;
    if (me && !(await Kit.ask({ title: `Become ${a}?`, body: 'You can no longer invite people or set roles. Only the owner or another admin can undo this.', yes: `Become ${a}` }))) return;
    if (await work('person ' + m.id, () => Server.call('update-team-member-role', { 'team-id': t.id, 'member-id': m.id, role }))) { put('people', t.id, (l) => l.map((x) => (x.id === m.id ? { ...x, role } : x))); if (me) Home.load.teams(); }
  }
  /** The team gets another owner; the one of now becomes an admin. */
  const crown = async (t, m) => { await Server.call('update-team-member-role', { 'team-id': t.id, 'member-id': m.id, role: 'owner' }); Kit.toast(`${m.name} is the owner now`); await Promise.all([sync('people', t.id), Home.load.teams()]); }, AFTER = 'You become an admin. Only the new owner can delete the team or hand it over again.';
  async function makeOwner(t, m) { if (await Kit.ask({ title: `Make ${m.name} the owner?`, body: AFTER, yes: 'Make owner' })) work('person ' + m.id, () => crown(t, m)); }
  async function remove(t, m) {
    if (!(await Kit.ask({ title: `Remove ${m.name} from “${t.name}”?`, body: 'They can no longer open its files. What they made stays in the team.', yes: 'Remove from team', danger: true }))) return;
    if (await work('person ' + m.id, () => Server.call('delete-team-member', { 'team-id': t.id, 'member-id': m.id }).catch((e) => { if (e.code !== 'member-does-not-exist') throw e; }))) { put('people', t.id, (l) => l.filter((x) => x.id !== m.id)); Kit.toast(`${m.name} is not in the team any more`); }
  }
  function person(t, m) {
    const key = 'person ' + m.id, me = m.id === mine(), items = () => [m.email && { label: 'Copy email', run: () => copy(m.email, 'Email copied') }, '-', t.permissions?.isOwner && m.role !== 'owner' && { label: 'Make owner', run: () => makeOwner(t, m) }, me ? { label: 'Leave team', danger: true, run: () => leave(t.id) } : admin(t) && m.role !== 'owner' && { label: 'Remove from team', danger: true, run: () => remove(t, m) }];
    return h('div', lineProps(key, items), Home.face(m.name, m.photo, Kit.tone(m.id)), h('div', { class: 'names' }, h('b', { class: 'cut' }, m.name, me && h('span', { class: 'soft' }, 'you')), h('small', { class: 'cut' }, m.email)),
      admin(t) && m.role !== 'owner' ? Kit.select({ title: 'Role', value: m.role, options: ROLES, off: busy.has(key), onset: (r) => setRole(t, m, r) }) : h('span', { class: 'role' }, NAMES[m.role]), more(key, items));
  }

  // ---- Invitations -----------------------------------------------------------------------------------------------------------
  /** After inviting: who is in the team now, who needs the link, and of whom the server said nothing. */
  async function outcome(id, emails) {
    const [people, invited] = await Promise.all([read('people', id), read('invited', id)]), joined = people.filter((m) => emails.includes(m.email)), left = emails.filter((x) => !joined.some((m) => m.email === x)), waiting = invited.filter((i) => left.includes(i.email));
    if (joined.length && Engine.loaded() && Engine.file().team === id) Engine.mates(); return { joined, waiting, lost: left.filter((x) => !waiting.some((i) => i.email === x)) };
  }
  const renew = (id, i) => Server.call('create-team-invitations', { 'team-id': id, invitations: [{ email: i.email, role: i.role }] }), inNow = (l) => `${listed(l.map((m) => m.name))} ${are(l)} in the team now`;
  /** Puts the link of an invitation on the clipboard. A link that has ended is made new first. */
  const copyLink = (id, i) => work('invited ' + i.email, async () => {
    if (i.over) { await renew(id, i); const r = await outcome(id, [i.email]); if (!r.waiting.length) { tell(id, r); return false; } }
    const { token } = await Server.call('get-team-invitation-token', { 'team-id': id, email: i.email }), base = globalThis.penpotPublicURI || location.origin + location.pathname;
    return copy(`${String(base).replace(/\/*$/, '/')}?screen=auth-verify-token&token=${encodeURIComponent(token)}`, i.over ? 'New link copied. It works for 7 days.' : 'Link copied');
  }, { offline: AWAY, 'object-not-found': 'This invitation is not there any more.' });
  const sendAgain = (t, i) => work('invited ' + i.email, async () => { await renew(t.id, i); const r = await outcome(t.id, [i.email]); if (!r.waiting.length) tell(t.id, r); else Kit.toast('The link works for 7 more days', { action: { label: 'Copy link', run: () => copyLink(t.id, { ...i, over: false }) } }); }, mailWhy([i.email]));
  async function takeBack(t, i) {
    if (!(await Kit.ask({ title: 'Take back the invitation?', body: `The link for ${i.email} stops working.`, yes: 'Take back', danger: true }))) return;
    if (await work('invited ' + i.email, () => Server.call('delete-team-invitation', { 'team-id': t.id, email: i.email }))) { put('invited', t.id, (l) => l.filter((x) => x.email !== i.email)); Kit.toast('The invitation is taken back'); }
  }
  async function setInvited(t, i, role) { if (role !== i.role && (await work('invited ' + i.email, () => Server.call('update-team-invitation-role', { 'team-id': t.id, email: i.email, role })))) put('invited', t.id, (l) => l.map((x) => (x.email === i.email ? { ...x, role } : x))); }
  function invitation(t, i) {
    const key = 'invited ' + i.email, off = busy.has(key), items = () => [{ label: 'Copy email', run: () => copy(i.email, 'Email copied') }, { label: 'Send again', off, run: () => sendAgain(t, i) }, '-', { label: 'Take back', off, danger: true, run: () => takeBack(t, i) }];
    return h('div', lineProps(key, items), h('i', { class: 'round' }, icon('user')), h('div', { class: 'names' }, h('b', { class: 'cut' }, i.email)), h('span', { class: cls('badge', i.over ? 'gone' : 'plain') }, i.over ? 'Link has ended' : 'Waiting'), button('Copy link', () => copyLink(t.id, i), { off }),
      ROLES.some((r) => r.value === i.role) ? Kit.select({ title: 'Role', value: i.role, options: ROLES, off, onset: (r) => setInvited(t, i, r) }) : h('span', { class: 'role' }, NAMES[i.role] ?? ''), more(key, items, true));
  }

  // ---- The window "Invite people" ----------------------------------------------------------------------------------------------
  // As the server checks it. One wrong address makes it refuse all of them, so none is sent.
  const EMAIL = /^[a-z0-9!#$%&'*+/=?^_`{|}~-]+(\.[a-z0-9!#$%&'*+/=?^_`{|}~-]+)*@[a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?(\.[a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?)*\.[a-z]{2,63}$/;
  /** The addresses in a text: typed, one per line, or a list of a mail program with names in it, “Ann Example <ann@example.com>; …”. */
  function split(text) { const all = text.toLowerCase().split(/[\s,;<>"()]+/).map((s) => s.replace(/^mailto:/, '').replace(/^[.']+|[.':]+$/g, '')).filter(Boolean); return /<[^<>\s]+@/.test(text) ? all.filter((s) => s.includes('@')) : all; }
  const SPOILT = { 'member-is-muted': (m) => `Email to ${m} keeps coming back, so this server does not invite it.`, 'email-has-permanent-bounces': (m) => `Email to ${m} keeps coming back, so this server does not invite it.`, 'email-has-complaints': (m) => `${m} does not want email from this server, so it cannot be invited.` };
  function mailWhy(emails) {
    const one = emails.length === 1; return { offline: AWAY, ...Object.fromEntries(Object.entries(SPOILT).map(([k, fn]) => [k, one ? fn(emails[0]) : 'One of these addresses cannot be invited, because its email keeps coming back.'])),
      'email-domain-is-not-allowed': one ? `This server does not invite addresses like ${emails[0]}.` : 'This server does not invite addresses of one of these domains. Try them one by one.', 'profile-blocked': one ? `The account of ${emails[0]} is blocked on this server.` : 'The account of one of these is blocked on this server. Try them one by one.' };
  }
  /** Says what came of it. With links to hand out it is a window, because they have to be copied one by one. */
  function tell(id, r) {
    const lost = r.lost.length ? `${listed(r.lost)} did not come into the list. Invite them once more.` : ''; if (!r.waiting.length) return Kit.toast([r.joined.length ? inNow(r.joined) : '', lost].filter(Boolean).join('. '), { bad: !!lost });
    const one = r.waiting.length === 1, copied = new Set(), box = Kit.dialog({ title: one ? 'Send them the link' : 'Send them their links', width: 480, stay: true, view: () => [
      r.joined.length > 0 && h('p', { class: 'joined', key: 'joined' }, h('b', null, `${inNow(r.joined)}.`)),
      h('p', { class: 'soft', key: 'why' }, one ? 'An email may not reach them, so copy the link and send it yourself. It works only for this address, for 7 days.' : 'An email may not reach them, so copy the links and send them yourself. Each one works only for its own address, for 7 days.'),
      h('div', { class: 'items', key: 'items' }, r.waiting.map((i) => h('div', { class: 'item', key: i.email }, h('i', { class: cls('tile', copied.has(i.email) && 'done') }, icon(copied.has(i.email) ? 'check' : 'user')), h('div', { class: 'names' }, h('b', { class: 'cut' }, i.email), h('small', null, `Joins as ${NAMES[i.role]?.toLowerCase() ?? i.role}`)), button('Copy link', async () => { if ((await copyLink(id, i)) === true) { copied.add(i.email); box.redraw(); } }, { kind: one ? 'primary' : 'secondary' })))),
      lost && h('p', { class: 'told bad', key: 'lost' }, lost)], foot: () => button('Done', () => box.close(), { kind: one ? 'secondary' : 'primary' }) });
  }
  /**
   * Opens the window for a team, also over the canvas; `emails` are filled in. Resolves with {joined, waiting, lost} when people were
   * invited, or with null when the window was closed.
   */
  async function invite(id, emails = []) {
    if (!admin(teamOf(id))) await Home.load.teams(); const t = teamOf(id), no = (text) => { Kit.toast(text, { bad: true }); return null; };
    if (!t) return no(Home.bad.has('teams') ? AWAY : 'You are not in that team.'); if (t.isDefault) return no('Your personal team is only for you. Make a team to work with others.'); if (!admin(t)) return no('Only the owner or an admin of this team can invite people.');
    if (!mine()) Home.load.me(); return new Promise((answer) => {
      let list = [], role = 'editor', wrong = null, sending = false, closed = false, typed = ''; // list: {mail, why: what the server had against it}
      const field = () => box.node.querySelector('.mails input'), there = () => new Set((of('people', id) ?? []).map((m) => m.email)), draw = () => { if (!closed) box.redraw(); };
      const state = (c, set = there()) => (c.why || !EMAIL.test(c.mail) ? 'bad' : set.has(c.mail) ? 'here' : 'good'), add = (text) => { for (const mail of split(text)) if (!list.some((c) => c.mail === mail)) list.push({ mail, why: null }); wrong = null; };
      /** What stands in the field becomes a pill, or several. */
      const take = (text) => { const n = field(); if (n.value.trim()) add(n.value); if (text) add(text); n.value = typed = ''; draw(); n.scrollIntoView({ block: 'nearest' }); };
      const out = (c) => { list = list.filter((x) => x !== c); wrong = null; draw(); field().focus(); }, change = (c) => { if (field().value.trim()) take(); list = list.filter((x) => x !== c); field().value = typed = c.mail; wrong = null; draw(); field().focus(); };
      const good = () => { const set = there(), all = list.filter((c) => state(c, set) === 'good').map((c) => c.mail), last = split(typed); return last.length === 1 && EMAIL.test(last[0]) && !set.has(last[0]) && !all.includes(last[0]) ? [...all, last[0]] : all; };
      const keys = (e) => {
        const n = e.currentTarget; if (e.isComposing) return; if (['Enter', ' ', ',', ';'].includes(e.key)) { e.preventDefault(); if (n.value.trim()) take(); }
        else if (e.key === 'Backspace' && !n.value && !e.repeat && list.length) { e.preventDefault(); list = list.slice(0, -1); wrong = null; draw(); n.focus(); }
      };
      const paste = (e) => { const text = e.clipboardData?.getData('text') ?? ''; if (!/[\s,;<]/.test(text.trim()) && !EMAIL.test(text.trim().toLowerCase())) return; e.preventDefault(); take(text); };
      async function send() {
        if (sending) return; if (field().value.trim()) take(); const to = good(); if (!to.length || list.some((c) => state(c) === 'bad')) return draw(); sending = true; wrong = null; draw(); const done = []; let no = null, r = null;
        try { while (to.length) { const part = to.splice(0, GROUP); await Server.call('create-team-invitations', { 'team-id': id, emails: part, role }); done.push(...part); list = list.filter((c) => !part.includes(c.mail)); draw(); } } catch (e) { say(e); no = e; }
        if (done.length) try { r = await outcome(id, done); } catch (e) { say(e); } sending = false; if (r) answer(r);
        if (!no) { answer(null); const left = closed; if (!left) box.close(); return r ? (left && r.waiting.length ? Kit.toast(`${some(r.waiting.length, 'person needs', 'people need')} the link. Copy it under Members.`) : tell(id, r)) : Kit.toast('They are invited, but the list did not come. Look under Members in a moment.', { bad: true }); }
        const mail = String(no.body?.email ?? '').toLowerCase(), c = list.find((x) => x.mail === mail), own = (of('people', id) ?? []).find((m) => m.id === mine())?.email;
        if (c && SPOILT[no.code]) c.why = SPOILT[no.code](mail); else wrong = no.code === 'member-is-muted' && mail && mail === own ? 'Too much email to your own address came back, so this server lets you invite nobody. Ask the person who runs it.' : why(no, mailWhy(list.map((x) => x.mail)));
        if (done.length) wrong = `${some(done.length, 'person is', 'people are')} invited, you find them under Members. The rest is still here. ${wrong ?? ''}`.trim(); if (closed) Kit.toast(wrong ?? c.why, { bad: true }); else { draw(); field().focus(); } if (no.status) Home.refetch();
      }
      const words = (l) => { const said = listed(l.map((c) => `“${c.mail}”`)); return l.length === 1 ? `${said} is not an email address. Click it to correct it.` : `${said} are not email addresses. Click one to correct it.`; };
      const box = Kit.dialog({ title: `Invite people to ${t.name}`, width: 480, stay: true, closed: () => { closed = true; if (!sending) answer(null); }, view: () => {
        const set = there(), wrongs = list.filter((c) => !EMAIL.test(c.mail)), known = list.filter((c) => state(c, set) === 'here');
        return [h('div', { class: 'field', key: 'mails' }, h('span', { class: 'pair' }, h('b', { class: 'grow' }, 'Email addresses')), h('div', { class: 'well mails scroll', onclick: (e) => { if (!e.target.closest('button')) field().focus(); } },
          list.map((c) => h('span', { key: c.mail, class: cls('mail', state(c, set)) }, h('button', { type: 'button', class: 'cut', 'aria-label': `Change ${c.mail}`, disabled: sending, onclick: () => change(c) }, c.mail), h('button', { type: 'button', class: 'x', 'aria-label': `Take out ${c.mail}`, disabled: sending, onclick: () => out(c) }, icon('close', 12)))),
          h('input', { key: ' field', 'aria-label': 'Email addresses', placeholder: list.length ? 'Add another' : 'name@example.com', spellcheck: 'false', autocapitalize: 'off', autocomplete: 'off', disabled: sending, onkeydown: keys, onpaste: paste, oninput: (e) => { typed = e.currentTarget.value; if (/\S[\s,;]/.test(typed)) take(); else { wrong = null; draw(); } }, onblur: () => setTimeout(() => { if (!closed && !sending && document.hasFocus() && field().value.trim()) take(); }, 300) })),
        h('small', { class: 'soft' }, 'Separate them with a space, a comma or Enter.')),
        wrongs.length > 0 && h('p', { class: 'told bad', key: 'bad', role: 'alert' }, words(wrongs)), list.filter((c) => c.why).map((c) => h('p', { class: 'told bad', key: 'why ' + c.mail, role: 'alert' }, c.why)), known.length > 0 && h('p', { class: 'told', key: 'known' }, `${listed(known.map((c) => c.mail))} ${are(known)} in the team already.`),
        h('div', { class: 'joins', key: 'role' }, h('b', { class: 'grow' }, 'They join as'), Kit.select({ title: 'Role', value: role, options: ROLES, off: sending, onset: (v) => { role = v; draw(); } })), h('div', { class: 'note', key: 'may' }, icon('info'), h('span', { class: 'grow' }, MAY[role])), wrong && h('p', { class: 'wrong', role: 'alert', key: 'wrong' }, icon('warning'), h('span', null, wrong))];
      }, foot: () => { const n = good().length; return [button('Cancel', () => box.close()), h('button', { type: 'button', key: 'yes', class: 'btn primary', disabled: sending || !n || list.some((c) => state(c) === 'bad'), onclick: send }, sending ? h('i', { class: 'turn' }) : null, h('span', null, n ? `Invite ${some(n, 'person', 'people')}` : 'Invite people'))]; } });
      add([].concat(emails).join(' ')); draw(); setTimeout(() => { if (!closed) field().focus(); }, 30); read('people', id).then(draw, say); // from before the window was opened, it may not know who came in since
    });
  }

  // ---- Leaving, handing over, deleting -------------------------------------------------------------------------------------------
  const inside = (id) => { const l = Home.D.projects[id]?.filter((p) => !p.deletedAt); return l ? [some(l.filter((p) => !p.isDefault).length, 'project'), some(l.reduce((n, p) => n + p.count, 0), 'file')] : []; };
  /** The team is not ours any more. */
  function away(t, said) { Home.drop(t.id); Route.go('recents', {}, true); Kit.toast(said); Home.load.teams(); }
  /** A window to choose the next owner in. run(person) throws what the server said. */
  function choose(t, { title, lead, yes, danger, run }) {
    const all = (of('people', t.id) ?? []).filter((m) => m.id !== mine()); let picked = all.length === 1 ? all[0].id : null, seek = '';
    return Kit.form({ title, width: 440, yes, danger, view: (draw) => { const l = all.filter((m) => `${m.name} ${m.email}`.toLowerCase().includes(seek.trim().toLowerCase())); return [h('p', { class: 'soft', key: 'lead' }, lead), all.length > 8 && h('div', { key: 'seek', style: 'margin-top:12px;display:flex' }, Kit.text({ id: 'seek', class: 'big', title: 'Find a person', placeholder: 'Find a person', lead: icon('search', 14), value: seek, ontype: (s) => { seek = s; if (!all.some((m) => m.id === picked && `${m.name} ${m.email}`.toLowerCase().includes(s.trim().toLowerCase()))) picked = null; draw(); } })),
      h('div', { class: 'choices', key: 'all', role: 'radiogroup', 'aria-label': 'New owner' }, l.slice(0, MOST).map((m) => h('button', { type: 'button', role: 'radio', key: m.id, class: cls('person item', picked === m.id && 'on'), 'aria-checked': String(picked === m.id), onclick: () => { picked = m.id; draw(); } }, Home.face(m.name, m.photo, Kit.tone(m.id)), h('div', { class: 'names' }, h('b', { class: 'cut' }, m.name), h('small', { class: 'cut' }, m.email)), picked === m.id && icon('check'))), !l.length && h('p', { class: 'soft' }, 'Nobody found'))]; },
      send: async () => { const m = all.find((x) => x.id === picked); if (!m) return 'Choose who becomes the owner.'; try { await run(m); return null; } catch (e) { say(e); return why(e); } } });
  }
  const handOver = async (t) => { if (await fresh(t.id)) choose(t, { title: `Hand over “${t.name}”`, lead: `Who becomes the owner? ${AFTER}`, yes: 'Hand over', run: (m) => crown(t, m) }); };
  /** Who we are in this team and who else is there, as it is now: the server leaves a wrong idea about that without a word. */
  const fresh = async (id) => (await work('team', async () => { await Home.load.teams(); if (Home.bad.has('teams')) throw Home.bad.get('teams'); return teamOf(id) ? read('people', id) : false; }, { offline: AWAY })) || null;
  async function leave(id) {
    const all = await fresh(id), t = teamOf(id), me = all?.find((m) => m.id === mine()); if (!all || !t) return; if (!me) return Home.refetch(); const gone = `You left “${t.name}”`;
    if (me.role === 'owner' && all.length === 1) return erase(id, true);
    if (me.role === 'owner') return choose(t, { title: `Leave “${t.name}”`, lead: 'A team needs an owner. Who takes over? You lose access to its files.', yes: 'Hand over and leave', danger: true, run: async (m) => { await Server.call('leave-team', { id, 'reassign-to': m.id }); away(t, `${gone}. ${m.name} is the owner now.`); } });
    if ((await Kit.ask({ title: `Leave “${t.name}”?`, body: 'You lose access to its files. To come back, somebody there has to invite you.', yes: 'Leave team', danger: true })) && (await work('team', () => Server.call('leave-team', { id })))) away(t, gone);
  }
  /** Deletes the team. `alone`: this is what leaving means for the only person in it. */
  async function erase(id, alone) {
    const t = teamOf(id); if (!t) return; const n = of('people', id)?.length ?? 0, holds = inside(id), goes = holds.length ? `Its ${holds.join(' and ')} are deleted${n > 1 ? ` for all ${n} members` : ''}.` : `All its projects and files are deleted${n > 1 ? ` for all ${n} members` : ''}.`;
    if (!(await Kit.ask({ title: alone ? `Leave and delete “${t.name}”?` : `Delete “${t.name}”?`, body: `${alone ? 'You are the only one here, so the team goes with you. ' : ''}${goes} Nobody can bring them back.`, yes: alone ? 'Leave and delete' : 'Delete team', danger: true }))) return;
    if (await work('team', () => Server.call('delete-team', { id }))) away(t, `“${t.name}” is deleted`);
  }

  // ---- Settings of the team ------------------------------------------------------------------------------------------------------
  const nameWrong = (s) => (/[.:/]/.test(s) ? 'A team name cannot have a dot, a colon or a slash in it.' : s.length > 250 ? 'This name is too long.' : null);
  let named = null; // {team, text, why}: a name that cannot be, still in the field
  const retell = (id, o) => { Home.D.teams = Home.D.teams.map((t) => (t.id === id ? { ...t, ...o } : t)); redraw(); };
  async function rename(t, text) {
    const name = text.trim(), no = nameWrong(name); named = no ? { team: t.id, text, why: no } : null; if (no || !name || name === t.name) return redraw();
    retell(t.id, { name }); if (await work('name', () => Server.call('update-team', { id: t.id, name }), { 'params-validation': 'The server did not take this name.' })) Home.load.teams(); else retell(t.id, { name: t.name });
  }
  const TYPES = ['image/jpeg', 'image/png', 'image/webp'];
  async function picture(t) {
    const [file] = await Kit.files({ accept: TYPES.join() }); if (!file) return; if (!TYPES.includes(file.type)) return Kit.toast('Choose a JPG, PNG or WebP picture.', { bad: true }); if (file.size > 30 * 1048576) return Kit.toast('This picture is larger than 30 MB. Choose a smaller one.', { bad: true });
    const r = await work('picture', () => Server.call('update-team-photo', { 'team-id': t.id, file }, { form: true }), { 'media-type-not-allowed': 'Choose a JPG, PNG or WebP picture.', 'media-max-file-size-reached': 'This picture is too large for your server. Choose a smaller one.' }); if (r) { if (r.photoId) retell(t.id, { photo: r.photoId }); Home.load.teams(); }
  }
  function settings(t) {
    const all = of('people', t.id), owner = all?.find((m) => m.role === 'owner'), mineToo = !!t.permissions?.isOwner, alone = all?.length === 1, off = busy.has('team'), bad = named?.team === t.id ? named : null, face = Home.face(t.name, t.photo, Home.hue(t.id)), numbers = [all && some(all.length, 'member'), ...inside(t.id)].filter(Boolean).join(', ');
    return Home.pane(admin(t) && Home.setting('Picture', 'JPG, PNG or WebP. It is cut to a square.', button('Change', () => picture(t), { off: busy.has('picture') }), { tall: true, lead: { ...face, props: { ...face.props, class: 'who square' } } }),
      admin(t) && Home.setting('Name', bad ? h('span', { class: 'bad', role: 'alert' }, bad.why) : 'Shown to everybody in the team', Kit.text({ id: 'name ' + t.id, title: 'Name of the team', value: bad?.text ?? t.name, off: busy.has('name'), onset: (s) => rename(t, s), onkey: (e) => { if (e.key === 'Escape' && named) { named = null; redraw(); } }, ontype: (s) => { const no = nameWrong(s.trim()); if (no !== (named?.why ?? null)) { named = no ? { team: t.id, text: s, why: no } : null; redraw(); } } })),
      Home.setting('Owner', [owner && `${owner.name}.`, numbers && `${numbers}.`].filter(Boolean).join(' ') || ' ', mineToo && all?.length > 1 && button('Hand over', () => handOver(t), { off })),
      Home.setting('Leave the team', alone && mineToo ? 'You are the only one here, so leaving deletes the team.' : `You lose access to its files.${mineToo ? ' Somebody else becomes the owner first.' : ''}`, button('Leave', () => leave(t.id), { off })),
      mineToo && Home.setting('Delete the team', 'All projects and files go with it, for everybody.', button('Delete team', async () => { if (await fresh(t.id)) erase(t.id); }, { kind: 'danger', off })));
  }
  /** A new team; its page of members comes up, because the next thing is to invite people. */
  const create = () => Kit.form({ title: 'New team', width: 360, yes: 'Make team', view: () => Kit.entry('Name', { name: 'name', autocomplete: 'off' }), send: async (v) => {
    const name = v.name.trim(), no = name ? nameWrong(name) : 'Give the team a name.'; if (no) return no; let made; try { made = await Server.call('create-team', { name }); } catch (e) { say(e); return why(e, { 'params-validation': 'The server did not take this name.' }); }
    await Home.load.teams(); if (!teamOf(made.id)) await Home.load.teams(); Home.pick(made.id); Route.go('members', { team: made.id }); return null;
  } });

  // ---- Webhooks --------------------------------------------------------------------------------------------------------------------
  const KINDS = [{ value: 'application/json', label: 'JSON' }, { value: 'application/transit+json', label: 'Transit' }];
  /** The words of the server about an address: 'unexpected-status:404', 'blocked-request:…'. */
  const fault = (hint) => { const [what, status] = String(hint ?? '').split(':'); return { 'unexpected-status': `The address answered with ${status}.`, 'ssl-validation-error': 'The certificate of this address is not valid.', 'connection-error': 'Nothing answers at this address.', 'invalid-uri': 'This is not a web address.', timeout: 'The address took too long to answer.', 'blocked-request': 'Your server may not reach this address: its name is not known, or it is in a private network.' }[what] ?? 'The address could not be tried out. Try again in a moment.'; };
  const hookWhy = (e) => (e.code === 'webhook-validation' ? `${fault(e.body?.hint)}${/^unexpected-status/.test(e.body?.hint) ? ' It has to answer a HEAD request with 200.' : ''}` : why(e, { 'webhooks-quote-reached': `A team can have ${HOOKS} webhooks. Delete one first.`, 'params-validation': 'This is not a web address. It starts with https://.', 'object-not-found': 'This webhook is not there any more, or your role does not allow that.' }));
  const hookForm = (t, w) => { let type = w?.type ?? KINDS[0].value; return Kit.form({ title: w ? 'Change webhook' : 'New webhook', width: 440, yes: w ? 'Save' : 'Add webhook',
    view: (draw) => [Kit.entry('Address', { name: 'uri', type: 'url', value: w?.uri ?? '', placeholder: 'https://example.com/hook', autocomplete: 'off' }, { note: 'Your server tries it out first: it has to answer a HEAD request with 200.' }), h('div', { class: 'joins', key: 'kind' }, h('b', { class: 'grow' }, 'Sent as'), h('div', { style: 'width:160px;display:flex' }, Kit.segments(KINDS, type, (v) => { type = v; draw(); }, { title: 'Sent as' })))],
    send: async (v) => { const uri = v.uri.trim(); let ok = false; try { ok = /^https?:$/.test(new URL(uri).protocol); } catch { /* not an address */ } if (!ok) return 'Type a web address. It starts with https://.';
      try { await (w ? Server.call('update-webhook', { id: w.id, uri, mtype: type, 'is-active': w.on }) : Server.call('create-webhook', { 'team-id': t.id, uri, mtype: type, 'is-active': true })); } catch (e) { say(e); return hookWhy(e); } sync('hooks', t.id); Kit.toast(w ? 'Webhook saved' : 'Webhook added'); return null; } }); };
  async function flip(t, w, on) { put('hooks', t.id, (l) => l.map((x) => (x.id === w.id ? { ...x, on } : x))); if (!(await work('hook ' + w.id, () => Server.call('update-webhook', { id: w.id, uri: w.uri, mtype: w.type, 'is-active': on }), hookWhy))) put('hooks', t.id, (l) => l.map((x) => (x.id === w.id ? { ...x, on: w.on } : x))); else sync('hooks', t.id); }
  async function unhook(t, w) { if (!(await Kit.ask({ title: 'Delete this webhook?', body: `${w.uri} is not told about changes any more.`, yes: 'Delete webhook', danger: true }))) return; if (await work('hook ' + w.id, () => Server.call('delete-webhook', { id: w.id }), hookWhy)) { put('hooks', t.id, (l) => l.filter((x) => x.id !== w.id)); Kit.toast('Webhook deleted'); } }
  function hook(t, w) {
    const key = 'hook ' + w.id, off = busy.has(key), can = t.permissions?.canEdit && (admin(t) || w.by === mine()), items = () => [{ label: 'Copy address', run: () => copy(w.uri, 'Address copied') }, can && { label: 'Change', off, run: () => hookForm(t, w) }, '-', can && { label: 'Delete webhook', off, danger: true, run: () => unhook(t, w) }];
    return h('div', lineProps(key, items), h('i', { class: 'round' }, icon('bolt')), h('div', { class: 'names' }, h('b', { class: 'cut', 'data-tip': w.uri.length > 60 ? w.uri : null }, w.uri), h('small', { class: 'cut' }, w.error ? fault(w.error) : `Sent as ${KINDS.find((k) => k.value === w.type)?.label ?? w.type}`)),
      w.error ? h('span', { class: 'badge gone' }, w.on ? 'Failed last time' : 'Stopped after failing') : !w.on && h('span', { class: 'badge plain' }, 'Off'), can && Kit.toggle({ title: `Send to ${w.uri}`, value: w.on, off, run: (on) => flip(t, w, on) }), more(key, items, true));
  }

  // ---- The three pages ---------------------------------------------------------------------------------------------------------------
  /** The team of this page. Null while the teams are asked for, and for the personal one, which Home sends to Recents. */
  const shown = () => { const p = Home.place(), t = Home.team(); return t && !t.isDefault && (!p.team || p.team === t.id) ? t : null; };
  const ghosts = () => h('div', { key: 'ghosts', 'aria-busy': 'true' }, [0, 1, 2, 3].map((i) => h('div', { class: 'person ghost', key: i }, h('i', { class: 'who' }), h('i'))));
  /** The list that is there, the reason why there is none, or grey lines for as long as it takes. */
  const got = (what, t, draw) => { const l = of(what, t.id), key = `${what} ${t.id}`; return l ? draw(l) : Home.bad.has(key) ? Home.answer([key], null) : ghosts(); };
  const page = (now, t, body, { actions, right } = {}) => (t ? [Home.top(t.name, actions === undefined ? admin(t) && button('Invite people', () => invite(t.id), { kind: 'primary', icon: 'plus' }) : actions), Home.tabs([['members', 'Members'], hooksOn() && ['webhooks', 'Webhooks'], ['team', 'Settings']], now, right), body(t)] : [Home.top(''), Home.bad.has('teams') ? Home.answer(['teams'], null) : ghosts()]);
  function members(t) {
    return got('people', t, (all) => {
      const words = find.toLowerCase().split(/\s+/).filter(Boolean), fits = (s) => words.every((w) => s.toLowerCase().includes(w)), emails = new Set(all.map((m) => m.email)), l = all.filter((m) => fits(`${m.name} ${m.email}`)), key = 'invited ' + t.id;
      const asked = admin(t) ? (of('invited', t.id) ?? []).filter((i) => !emails.has(i.email)) : [], out = asked.filter((i) => fits(i.email)); // the line of an invitation can outlive it when the person came in another way
      const rest = (n, what) => n > MOST && h('p', { class: 'about', key: 'rest ' + what }, `${n - MOST} more. Type to find them.`);
      return [l.length > 0 && h('div', { key: 'people', role: 'list', 'aria-label': 'Members' }, l.slice(0, MOST).map((m) => person(t, m))), rest(l.length, 'people'),
        out.length > 0 && [h('h2', { key: 'h2' }, 'Invited, not here yet'), h('div', { key: 'invited', role: 'list', 'aria-label': 'Invitations' }, out.slice(0, MOST).map((i) => invitation(t, i))), rest(out.length, 'invited')],
        admin(t) && !of('invited', t.id) && Home.bad.has(key) && h('div', { class: 'files-bar', key: 'no list' }, h('span', { class: 'soft' }, 'The invitations did not load.'), button('Try again', () => { Home.bad.delete(key); ask('invited', t.id); }, { kind: 'quiet' })),
        !l.length && !out.length && Home.words('search', 'Nobody found', `There is no “${find.trim()}” in this team.`), all.length === 1 && !asked.length && !words.length && admin(t) && Home.words('users', 'Only you so far', 'Invite the people you work with. You see each other in the file and can comment.', button('Invite people', () => invite(t.id), { kind: 'primary', icon: 'plus' }))];
    });
  }
  function hooks(t) {
    const can = t.permissions?.canEdit, all = of('hooks', t.id), add = () => button('New webhook', () => hookForm(t), { kind: 'primary', icon: 'plus', off: !all || all.length >= HOOKS, title: all?.length >= HOOKS ? `A team can have ${HOOKS} webhooks` : null });
    return { actions: can ? add() : null, body: () => got('hooks', t, (l) => (l.length ? [h('p', { class: 'about', key: 'about' }, 'Your server tells these addresses when something changes in this team.'), h('div', { key: 'hooks', role: 'list', 'aria-label': 'Webhooks' }, l.map((w) => hook(t, w)))] : Home.words('bolt', 'No webhooks yet', 'A webhook tells another program when something changes in this team.', can && add()))) };
  }
  /** What a page needs. The rights of last time may be old, so what they decide is looked at again when the teams are here. */
  const load = (extra) => async (id) => {
    const p = Home.place(); if ((p.team && p.team !== id) || teamOf(id)?.isDefault !== false) return; ask('people', id); const was = admin(teamOf(id)); extra(id, was);
    if (Date.now() - (Home.at.get('teams') ?? 0) > 3000) await Home.load.teams(); const t = teamOf(id); if (!t || Home.place().view !== p.view) return; if (admin(t) && !was) extra(id, true);
    const mail = Route.read().get('invite-email'); if (mail) { Route.go(p.view, { team: id }, true); invite(id, [mail]); }
  };
  Home.page('members', { title: 'Members', team: 'shared', load: load((id, yes) => { if (yes) ask('invited', id); }), view: () => page('members', shown(), members, { right: Kit.text({ id: 'find', title: 'Find a person', placeholder: 'Find a person', lead: icon('search', 14), value: find, ontype: (s) => { find = s; redraw(); }, onkey: (e) => { if (e.key === 'Escape' && find) { find = ''; redraw(); } } }) }) });
  Home.page('team', { title: 'Team settings', team: 'shared', load: load(() => {}), view: () => page('team', shown(), settings) });
  Home.page('webhooks', { title: 'Webhooks', team: 'shared', load: load((id) => { if (hooksOn()) ask('hooks', id); else Route.go('team', { team: id }, true); }), view: () => { const t = shown(); return hooksOn() && t ? page('webhooks', t, (x) => hooks(x).body(), { actions: hooks(t).actions }) : page('team', t, settings); } });
  return { invite, create };
})();
