// Your account, in the sheet of Home: Profile, Preferences and Access. A change is shown at once, sent, and taken back when the server says no.
// Passwords and tokens stay in their field, or in one variable for as long as its window is open. The sign-in page uses the words and the password fields that are here.
const Account = (() => {
  const { icon, button, entry } = Kit, mine = () => Home.D.more.account ?? null, bad = (text) => Kit.toast(text, { bad: true }), local = !!CONFIG.offline; // local: the files of this computer, without accounts

  // ---- Words -----------------------------------------------------------------------------------------------------------
  const minutes = (s) => { const m = Math.max(1, Math.ceil((s ?? 60) / 60)); return `${m} ${m === 1 ? 'minute' : 'minutes'}`; }, list = (all) => (all.length > 1 ? `${all.slice(0, -1).join(', ')} and ${all.at(-1)}` : all[0] ?? '');
  /** Why the server said no, as a sentence. `own`: {code: text, or (e) => text} of the place that asked, `own.else` for what has no code of its own. */
  function why(e, own = {}) {
    const it = own[e.code]; if (it) return typeof it === 'function' ? it(e) : it; if (e.code === 'offline') return 'The server did not answer. Check your connection and try again.';
    if (e.status === 429) return e.code === 'unknown' ? 'The server is busy. Try again in a moment.' : e.wait ? `Too many tries. Try again in ${minutes(e.wait)}.` : 'Too many tries. Wait a few minutes and try again.';
    return Server.passing(e) ? 'The server is not ready. Try again in a moment.' : own.else ?? 'That did not work. Try again in a moment.';
  }
  const brief = (t) => (t.length > 60 ? `${t.slice(0, 60)}…` : t), isMail = (t) => /^[^\s@]+@[^\s@]+\.[^\s@]+$/.test(t), same = (a, b) => a.trim().toLowerCase() === b.trim().toLowerCase();

  // ---- A new password ---------------------------------------------------------------------------------------------------
  // The same five things the server asks for. A sign that it does not take after all is told by its answer.
  const NEEDS = [['8 characters', 'too-short', (t) => t.length >= 8], ['a small letter', 'insufficient-lowercase', (t) => /[a-z]/.test(t)], ['a capital letter', 'insufficient-uppercase', (t) => /[A-Z]/.test(t)], ['a number', 'insufficient-digits', (t) => /[0-9]/.test(t)], ['a sign like ! or ?', 'insufficient-special', (t) => /[\p{P}\p{S}]/u.test(t)]];
  const still = (all) => `Your password still needs ${list(all.length ? all : ['more kinds of characters'])}.`;
  /** What is wrong with a new password, before the server is asked. `mail` is the address it belongs to. */
  const lacks = (text, mail) => { const no = NEEDS.filter(([, , ok]) => !ok(text)).map(([w]) => w); return no.length ? still(no) : mail && same(text, mail) ? PASSWORD['email-as-password'] : null; };
  const PASSWORD = { 'email-as-password': 'Your password cannot be your email.', 'weak-password': (e) => still(NEEDS.filter(([, code]) => (e.body.details ?? []).some((d) => String(d).endsWith(code))).map(([w]) => w)), 'old-password-not-match': 'Your old password is not right.', 'params-validation': 'That password is too long.' };
  /** The memory of a form with a new password: whether it can be read, and which of the five are met. The text itself stays in the field. */
  const secret = () => ({ open: false, met: NEEDS.map(() => false) });
  /** The field for a new password with what it needs below it; `twice`: a second one to type it again. */
  function chosen(label, s, redraw, twice) {
    const kind = { type: s.open ? 'text' : 'password', autocomplete: 'new-password', maxlength: '500', required: true }, see = (t) => { const met = NEEDS.map(([, , ok]) => ok(t)); if (String(met) !== String(s.met)) { s.met = met; redraw(); } };
    return [entry(label, { ...kind, name: 'password', oninput: (e) => see(e.currentTarget.value) }, { inside: Kit.iconButton(s.open ? 'eye-off' : 'eye', s.open ? 'Hide password' : 'Show password', () => { s.open = !s.open; redraw(); }) }),
      h('ul', { class: 'needs', key: 'needs', 'aria-label': 'What it needs' }, NEEDS.map(([w], i) => h('li', { key: w, class: s.met[i] ? 'met' : '' }, s.met[i] ? icon('check', 12) : h('i', { class: 'open' }), h('span', null, w.replace(/^a /, '').replace(/^./, (c) => c.toUpperCase()))))),
      twice && entry(`${label} again`, { ...kind, name: 'again' })];
  }

  // ---- What the server knows of this person -------------------------------------------------------------------------------
  const wish = {}; let last = null, calmed = null, row = Promise.resolve(), sending = false, leaving = false; // wish: changed here, and maybe not yet in the answer that arrives
  /** Every profile that arrives comes by here first (home.js), so nothing is asked twice. */
  function know(p) {
    if (last !== p.id) { last = p.id; for (const k in wish) delete wish[k]; } const n = p.props ?? {}, said = n.notifications ?? {};
    const a = { id: p.id, name: p.fullname ?? '', email: p.email ?? '', photo: p.photoId ?? null, backend: p.authBackend ?? 'penpot', theme: p.theme === 'default' ? 'dark' : p.theme || 'system', news: `${said.emailComments ?? 'partial'} ${said.emailInvites ?? 'all'}`, inApp: said.dashboardComments ?? 'all', claude: !!n.mcpEnabled, keys: Object.values(n.customShortcuts ?? {}).some((g) => Object.keys(g ?? {}).length) };
    for (const k in wish) if (a[k] === wish[k]) delete wish[k]; else a[k] = wish[k];
    p.fullname = a.name; p.theme = a.theme; Home.D.more.account = a; if (Home.D.more.mailed && !same(Home.D.more.mailed.from, a.email)) Home.D.more.mailed = null; calm(p.id, n); greet();
  }
  /** Marks Penpot's welcome windows, release notes and promotion banner as seen in the person's profile, once per account and version: our screens have no place for them. */
  function calm(id, n) {
    const now = /^\d+\.\d+/.exec(String(globalThis.penpotVersion ?? ''))?.[0]; if (!now || calmed === id || (n.onboardingViewed && n.releaseNotesViewed === now)) return; calmed = id;
    Server.call('update-profile-props', { props: { 'onboarding-viewed': true, 'release-notes-viewed': now, 'workspace-visited': true, 'promotional-banner-collapsed': true, 'v2-info-shown': true } }).then(() => Engine.profileChanged(), (e) => console.warn('[Studio]', e.message)); // when it fails, the next start tries again
  }
  // A sentence for after the page was loaded again. Only its name is kept, never who or what it is about.
  const SAID = 'nx-said', SAYS = { joined: () => Home.load.teams().then(() => Kit.toast(`You are in ${Home.teamName(Home.team())} now`)) };
  const next = (word) => { try { sessionStorage.setItem(SAID, word); } catch { /* private window */ } };
  function greet() { let word = null; try { word = sessionStorage.getItem(SAID); sessionStorage.removeItem(SAID); } catch { /* private window */ } if (SAYS[word]) setTimeout(SAYS[word], 700); }

  /** Shows `o` at once, sends it when what was changed before has arrived, and takes it back when the server says no. */
  function change(o, name, params) {
    const a = mine(), was = {}; for (const k in o) was[k] = a[k]; Object.assign(a, o); Object.assign(wish, o); Home.redraw();
    const over = (back) => { for (const k in o) if (wish[k] === o[k]) { delete wish[k]; if (back && mine()?.id === a.id) mine()[k] = was[k]; } };
    return (row = row.then(async () => {
      try { await Server.call(name, params(mine() ?? a)); Engine.profileChanged(); setTimeout(over, 5000); Home.again('me'); return true; } catch (e) { over(true); Home.redraw(); bad(why(e)); Home.again('me'); return false; }
    }));
  }
  /** 'light', 'dark' or 'system'. Also for the menus: it works before the engine is there. */
  async function theme(want) {
    if (!mine()) await Home.load.me(); if (!mine()) return bad('The server did not answer. Nothing was changed.');
    const was = mine().theme, show = (t) => { if (!Engine.wear(t)) Shell.guess(t); }; show(want); if (!(await change({ theme: want }, 'update-profile', (a) => ({ fullname: a.name, theme: a.theme })))) show(mine()?.theme ?? was);
  }

  // ---- Profile --------------------------------------------------------------------------------------------------------------
  async function rename(text) {
    const name = text.trim().slice(0, 250), me = Home.D.me; if (!name || name === mine().name) return Home.redraw();
    const was = me?.name; if (me) me.name = name; if (!(await change({ name }, 'update-profile', (a) => ({ fullname: a.name }))) && me) { me.name = was; Home.redraw(); }
  }
  const PICTURE = { 'media-type-not-allowed': 'Take a PNG, JPEG or WebP picture.', 'media-max-file-size-reached': 'That picture is too large. Take a smaller one.', else: 'The server could not read that picture. Try another one.' };
  async function send(run) { sending = true; Home.redraw(); try { await run(); Engine.profileChanged(); Home.again('me'); await Home.load.me(); } catch (e) { bad(e.status === 413 ? PICTURE['media-max-file-size-reached'] : why(e, PICTURE)); } sending = false; Home.redraw(); }
  async function picture() { if (sending) return; const [file] = await Kit.files({ accept: 'image/png,image/jpeg,image/webp' }); if (file && !sending) send(() => Server.call('update-profile-photo', { file }, { form: true })); }
  async function noPicture() { if (!sending && (await Kit.ask({ title: 'Remove your picture?', body: 'The first letter of your name is shown instead.', yes: 'Remove picture' }))) send(() => Server.call('delete-profile-photo')); }

  const BOUNCED = (e) => (e.body.email ? `Our emails to ${e.body.email} do not arrive. Ask the person who runs your server.` : 'Our emails do not arrive there. Ask the person who runs your server.');
  const EMAIL = { 'email-already-exists': 'Another account has that address.', 'profile-is-muted': 'Our emails do not reach your present address, so the link cannot be sent. Ask the person who runs your server.', 'email-has-permanent-bounces': BOUNCED, 'email-has-complaints': BOUNCED, 'params-validation': 'That is not an email address.' };
  async function email() {
    const from = mine().email, byMail = Server.flag('smtp'), field = { type: 'email', autocomplete: 'off', required: true, maxlength: '250' }; let to = '', at = false;
    if (!(await Kit.form({ title: 'Change your email', yes: byMail ? 'Send the link' : 'Change email', view: () => [byMail && h('p', { class: 'lead', key: 'lead' }, `We send a link to ${from}, the address you have now. Your email changes when you open that link.`), entry('New email', { ...field, name: 'email' }), entry('New email again', { ...field, name: 'again' })],
      send: async (v) => {
        to = v.email.trim(); if (!isMail(to)) return EMAIL['params-validation']; if (!same(to, v.again)) return 'The two addresses are not the same.'; if (same(to, from)) return 'That is the address you have now.';
        try { at = !!(await Server.call('request-email-change', { email: to }))?.changed; } catch (e) { return why(e, EMAIL); }
      } }))) return;
    if (at) { if (mine()) mine().email = to.toLowerCase(); Engine.profileChanged(); Kit.toast('Your email is changed'); Home.again('me'); } else { Home.D.more.mailed = { from, at: Date.now() }; Kit.toast(`We sent a link to ${from}. Open it within 15 minutes.`); }
    Home.redraw();
  }
  async function password() {
    const { backend, email: mail } = mine(), s = secret(), own = backend === 'penpot';
    const sent = await Kit.form({ title: 'Change your password', yes: 'Change password', view: (redraw) => [entry('Old password', { type: s.open ? 'text' : 'password', name: 'old', autocomplete: 'current-password', maxlength: '500' }, { note: !own && 'Leave it empty if you never chose one.' }), chosen('New password', s, redraw, true)],
      send: async (v) => {
        if (own && !v.old) return 'Type your old password.'; const no = lacks(v.password, mail); if (no) return no; if (v.password !== v.again) return 'The two new passwords are not the same.';
        try { await Server.call('update-profile-password', { 'old-password': v.old.trim() ? v.old : null, password: v.password }); } catch (e) { return why(e, PASSWORD); }
      } });
    if (sent) Kit.toast('Your new password is set. You are signed out everywhere else.');
  }
  /** Teams of yours where others work. The server deletes nobody who still owns one. */
  function keepers(teams) {
    const box = Kit.dialog({ title: 'Your teams need you', width: 440, view: () => [h('p', { class: 'soft', key: 'why' }, `Other people work in ${teams.length === 1 ? 'a team' : 'teams'} of yours. Make one of them the owner, or take them out of the team. Then you can delete your account.`), h('div', { class: 'items', key: 'items' }, teams.map((t) => h('div', { class: 'item', key: t.id }, Home.face(t.name, null, Home.hue(t.id)),
      h('div', { class: 'names' }, h('b', { class: 'cut' }, t.name), t.totalMembers > 1 && h('small', null, `${t.totalMembers} people`)), button('Members', () => { box.close(); Route.go('members', { team: t.id }); }))))], foot: () => [button('Close', () => box.close(), { kind: 'primary' })] });
  }
  async function remove() {
    if (leaving) return; leaving = true; Home.redraw(); let own = [], sent = false;
    try {
      own = (await Server.call('get-owned-teams')) ?? []; const shared = own.filter((t) => t.totalMembers > 1), alone = own.filter((t) => !shared.includes(t)); if (shared.length) return keepers(shared);
      const gone = alone.length > 6 ? `your ${alone.length} other teams` : list(alone.map((t) => `“${brief(t.name)}”`));
      if (!(await Kit.ask({ title: 'Delete your account?', body: `Your drafts go with it${alone.length ? `, and so does everything in ${gone}, where nobody else works` : ''}. Files in the teams of others stay. This cannot be undone.`, yes: 'Delete account', danger: true }))) return;
      sent = true; await Server.call('delete-profile'); Home.leave();
    } catch (e) {
      const p = sent && Server.passing(e) ? await Server.me().catch(() => undefined) : true; if (p === null) return Home.leave(); // it is gone, only the answer was lost
      if (e.code !== 'owner-teams-with-people') return bad(p ? `${why(e)} Your account is still there.` : 'The server did not answer, so we do not know whether your account was deleted. Look again in a moment.');
      keepers((e.body.context?.teams ?? []).map((id) => own.find((t) => t.id === id) ?? { id, name: Home.teamName(Home.D.teams.find((t) => t.id === id)) || 'A team' }));
    } finally { leaving = false; Home.redraw(); }
  }
  function profile(a) {
    const waiting = Home.D.more.mailed && Date.now() - Home.D.more.mailed.at < 9e5;
    return [!local && Home.setting('Picture', 'Shown on your comments and your pointer', [a.photo && button('Remove', noPicture, { kind: 'quiet', off: sending }), button(sending ? 'One moment' : 'Change', picture, { off: sending })], { lead: Home.face(a.name, a.photo, Kit.tone(a.id)), tall: true }),
      Home.setting('Name', null, Kit.text({ id: 'my name', title: 'Name', value: a.name, onset: rename })),
      !local && [Home.setting('Email', waiting ? `${a.email}. The link to change it waits there.` : a.email, button('Change', email)), (Server.flag('login-with-password', true) || Server.flag('login')) && Home.setting('Password', 'At least 8 characters', button('Change', password)),
        Home.setting('Delete your account', 'Your drafts go with it. Files in teams with other people stay.', button(leaving ? 'One moment' : 'Delete account', remove, { kind: 'danger', off: leaving }))]];
  }

  // ---- Preferences ------------------------------------------------------------------------------------------------------------
  // The three little pictures show the themes themselves, so their colours are not those of the theme that is on.
  const LOOKS = [['light', 'Light', '#E9E5DC', '#FFFFFF'], ['dark', 'Dark', '#17171B', '#1E1E23'], ['system', /Mac/.test(navigator.platform) ? 'Like your Mac' : 'Like Windows', '#64625C', '#E9E5DC']];
  const look = (now) => ([v, label, around, sheet]) => h('button', { type: 'button', role: 'radio', key: v, class: v === now ? 'on' : '', 'aria-checked': String(v === now), onclick: () => theme(v) }, h('i', { class: 'mini', style: `background:${around}` }, h('i', { style: `background:${sheet}` }), h('b'), h('b'), h('b')), h('span', null, label));
  const COMMENTS = [{ value: 'all', label: 'All comments' }, { value: 'partial', label: 'Mine and mentions' }, { value: 'none', label: 'None' }];
  /** All three are asked for every time. The one for the list of unread comments has no use here, so it goes back as it came. */
  const news = (comments, invites) => change({ news: `${comments} ${invites}` }, 'update-profile-notifications', (a) => { const [c, i] = a.news.split(' '); return { 'dashboard-comments': a.inApp, 'email-comments': c, 'email-invites': i }; });
  async function usualKeys() { if (await Kit.ask({ title: 'Use the standard shortcuts?', body: 'The keys you changed go back to what they were.', yes: 'Use the standard shortcuts' })) change({ keys: false }, 'update-profile-props', () => ({ props: { 'custom-shortcuts': {} } })); }
  function preferences(a) {
    const [comments, invites] = a.news.split(' ');
    return [h('div', { class: 'dress', key: 'theme' }, h('b', null, 'Theme'), h('div', { role: 'radiogroup', 'aria-label': 'Theme' }, LOOKS.map(look(a.theme)))),
      Server.flag('smtp') && [Home.setting('Comments by email', 'When somebody writes or answers', h('div', { class: 'short', key: 'short' }, Kit.select({ title: 'Comments by email', value: comments, options: COMMENTS, onset: (v) => news(v, invites) }))),
        Home.setting('Invitations by email', 'When somebody asks you into a team', Kit.toggle({ title: 'Invitations by email', value: invites !== 'none', run: (yes) => news(comments, yes ? 'all' : 'none') }))],
      a.keys && Home.setting('Keyboard shortcuts', 'Some keys are not the usual ones', button('Use the standard shortcuts', usualKeys))];
  }

  // ---- Access: Claude ------------------------------------------------------------------------------------------------------------
  const hasTokens = () => Server.flag('access-tokens'), hasClaude = () => Server.flag('mcp'), ended = (k) => !!k.ends && new Date(k.ends) <= Date.now(), work = { claude: null, token: null }; // what is on its way
  /** The key of Claude comes with this answer, readable. It is left out here: the engine asks for it by itself. */
  const keys = () => Home.ask('keys', async () => { Home.D.more.keys = ((await Server.call('get-access-tokens')) ?? []).map((k) => ({ id: k.id, name: k.name, claude: k.type === 'mcp', made: k.createdAt, ends: k.expiresAt ?? null })); });
  const newKey = () => Server.call('create-access-token', { name: 'MCP key', type: 'mcp' }).then(() => null), allow = (yes) => Server.call('update-profile-props', { props: { 'mcp-enabled': yes } }), NOKEY = { 'max-quote-reached': 'You have as many keys as this server allows. Delete a token first.' };
  /** One thing at a time: first the server, then the engine, which tells every window. `yes`: whether Claude works afterwards. */
  async function claude(yes, steps) {
    if (work.claude) return; const a = mine(); work.claude = { yes }; Home.redraw();
    try { await steps(); a.claude = yes; Engine.claudeChanged(yes); } catch (e) { bad(why(e, NOKEY)); }
    Home.again('me', 'keys'); await Promise.all([Home.load.me(), keys()]); work.claude = null; Home.redraw();
  }
  const switchClaude = (yes, key) => claude(yes, async () => { if (yes && (!key || ended(key))) await newKey(); await allow(yes); });
  async function renew(on) { if (await Kit.ask({ title: 'Make a new key?', body: 'The old one stops working at once, and Claude is disconnected in the files you have open. Press the Claude button there and choose Connect. Other programs have to be connected again too.', yes: 'Make a new key' })) claude(on, newKey); }
  async function drop(key) { if (await Kit.ask({ title: 'Delete the key?', body: 'Claude is switched off, and other programs that use this key stop working.', yes: 'Delete key', danger: true })) claude(false, async () => { await Server.call('delete-access-token', { id: key.id }); await allow(false); }); }
  const STATES = { connected: ['Connected', 'good'], connecting: ['Connecting', 'plain'], disconnected: ['Not connected', 'plain'] };
  function claudePart(a, key) {
    const gone = key && ended(key), on = work.claude ? work.claude.yes : a.claude && !!key && !gone, now = on && !work.claude && Engine.claude(), state = now ? (now.key ? STATES[now.state] ?? STATES.disconnected : null) : null;
    return [h('div', { class: 'helper', key: 'claude' }, h('i', { class: 'tile' }, icon('sparkle', 20)), h('div', { class: 'names' }, h('b', null, 'Claude works in your files'), h('small', null, on && state?.[0] !== 'Connected' ? 'In a file, press the Claude button in the toolbar and choose Connect.' : 'It may open and change what you may open and change.')),
      state && h('span', { class: `badge ${state[1]}` }, state[0]), Kit.toggle({ title: 'Claude works in your files', value: on, off: !!work.claude, run: (yes) => switchClaude(yes, key) })),
    key && !local && Home.setting('Key for Claude', `Made ${Home.ago(key.made)}. ${gone ? 'It has ended, so Claude cannot use it.' : key.ends ? `Ends on ${Home.day(key.ends)}.` : 'It has no end.'}`, [button('Delete key', () => drop(key), { kind: 'quiet', off: !!work.claude }), button('New key', () => renew(a.claude), { off: !!work.claude })])];
  }

  // ---- Access: tokens for other programs ------------------------------------------------------------------------------------------
  const ENDS = [['720h', '30 days'], ['1440h', '60 days'], ['2160h', '90 days'], ['4320h', '180 days'], ['', 'Never']].map(([value, label]) => ({ value, label }));
  async function makeToken() {
    let ends = '2160h', made = null; const sent = await Kit.form({ title: 'New token', width: 440, yes: 'Make token', view: (redraw) => [entry('Name', { type: 'text', name: 'name', autocomplete: 'off', maxlength: '250', placeholder: 'The program that will use it' }), h('div', { class: 'field ends', key: 'ends' }, h('span', { class: 'pair' }, h('b', null, 'Ends after')), Kit.segments(ENDS, ends, (v) => { ends = v; redraw(); }, { title: 'Ends after' }))],
      send: async (v) => { const name = v.name.trim(); if (!name) return 'Give it a name, so that you know later what it is for.'; try { made = (await Server.call('create-access-token', { name, ...(ends && { expiration: ends }) })).token; Home.again('keys'); } catch (e) { return why(e, { 'max-quote-reached': 'You have as many tokens as this server allows. Delete one first.' }); } } });
    if (sent && made) once(made); made = null;
  }
  /** The only time a token can be seen. It is forgotten when the window closes. */
  function once(token) {
    let copied = false; const field = () => box.node.querySelector('.once input');
    const copy = async () => { try { await navigator.clipboard.writeText(token); copied = true; box.redraw(); } catch { field()?.focus(); field()?.select(); Kit.toast(`Press ${Kit.keyName('mod+c')} to copy it.`); } };
    const box = Kit.dialog({ title: 'Your new token', width: 440, stay: true, closed: () => { const n = field(); if (n) n.value = ''; token = null; }, view: () => [h('p', { class: 'lead', key: 'lead' }, 'Copy it now and keep it in a safe place. When this window closes, nobody can see it again.'),
      h('label', { class: 'field once', key: 'once' }, h('span', { class: 'well' }, h('input', { type: 'text', readonly: true, 'aria-label': 'Token', spellcheck: 'false', use: (n) => { n.value = token; }, onfocus: (e) => e.currentTarget.select() })))], foot: () => [button('Close', () => box.close()), button(copied ? 'Copied' : 'Copy', copy, { kind: 'primary', icon: copied ? 'check' : 'copy' })] });
  }
  async function dropToken(k) {
    if (work.token || !(await Kit.ask({ title: `Delete “${brief(k.name)}”?`, body: ended(k) ? 'It has ended already, so nothing uses it any more.' : 'Programs that use this token stop working at once. This cannot be undone.', yes: 'Delete token', danger: true })) || work.token) return;
    work.token = k.id; Home.redraw(); try { await Server.call('delete-access-token', { id: k.id }); if (Home.D.more.keys) Home.D.more.keys = Home.D.more.keys.filter((x) => x.id !== k.id); } catch (e) { bad(why(e)); } work.token = null; Home.again('keys'); Home.redraw();
  }
  function left(k) { const d = (new Date(k.ends) - Date.now()) / 864e5; return !k.ends ? ['No end', 'plain'] : d <= 0 ? ['Has ended', 'gone'] : [d <= 1 ? 'Less than a day left' : `${Math.ceil(d)} days left`, d <= 7 ? 'soon' : 'plain']; }
  const tokenRow = (k) => { const [word, tone] = left(k); return h('div', { class: 'person', key: k.id }, h('i', { class: 'tile' }, icon('lock')), h('div', { class: 'names' }, h('b', { class: 'cut' }, k.name)), h('span', { class: `badge ${tone}` }, word), Kit.iconButton('trash', `Delete ${brief(k.name)}`, () => dropToken(k), { off: work.token === k.id })); };
  function access(a, all) {
    const own = all.filter((k) => !k.claude).sort((x, y) => ended(x) - ended(y));
    return [hasClaude() && claudePart(a, all.find((k) => k.claude)), hasTokens() && [h('div', { class: 'files-bar', key: 'bar' }, h('span', { class: 'grow' }, 'Access tokens'), button('New token', makeToken, { icon: 'plus' })), h('p', { class: 'about', key: 'about' }, 'For scripts and other programs that read your files. Whoever has a token can do what you can do.'),
      own.length ? h('div', { class: 'keyring', key: 'keyring' }, own.map(tokenRow)) : h('p', { class: 'about', key: 'none' }, 'There are none yet.')]];
  }

  // ---- The pages ---------------------------------------------------------------------------------------------------------------------
  const TABS = () => [['profile', 'Profile'], ['preferences', 'Preferences'], (hasTokens() || hasClaude()) && ['access', 'Access']];
  const ghosts = () => Home.pane(Array.from({ length: 4 }, (_, i) => h('div', { class: 'setting ghost', key: i }, h('div', { class: 'names' }, h('i'), h('i'))))); // while the answer is on its way
  /** One page of the three. `keysToo`: it needs the list of keys as well. */
  const page = (name, draw, keysToo) => Home.page(name, { title: 'Settings', mine: true,
    load: () => { if (keysToo) hasTokens() || hasClaude() ? keys() : Route.go('profile', {}, true); },
    view: () => { const a = mine(), k = Home.D.more.keys, names = keysToo ? ['me', 'keys'] : ['me'], there = a && (!keysToo || k); return [Home.top('Settings'), Home.tabs(TABS(), name), there ? Home.pane(draw(a, k)) : names.some((x) => Home.bad.has(x)) ? Home.answer(names, null) : ghosts()]; } });
  page('profile', profile); page('preferences', preferences); page('access', access, true);
  return { know, theme, next, why, minutes, isMail, lacks, secret, chosen, PASSWORD, BOUNCED };
})();
