// What the engine says, in our words: a short message, a window, a line over the canvas that stays, or a page in the place of the file. It is told
// apart by tag, type and code (see engine-notice.js), never by its text. What cannot be seen now, in a hidden window for example, waits.
const Notices = (() => {
  const N = Engine.notice, { icon, button } = Kit, quote = (t) => (t ? `“${t.length > 60 ? `${t.slice(0, 60)}…` : t}”` : ''), file = () => Route.read().file ?? '', admin = 'Ask the person who runs your server.';

  // ---- One after the other -----------------------------------------------------------------------------------------------
  const MODES = ['ours', 'closed', 'opening', 'home', 'show'], queue = []; let due = 0, said = { text: '', at: 0 };
  /** Puts a message or a window in the queue. A message about this moment (`now`) is worth nothing a minute later. */
  function add(it) { if (it.text && (queue.some((x) => x.text === it.text) || (it.text === said.text && Date.now() - said.at < 10000))) return true; queue.push({ ...it, at: Date.now() }); pump(); return true; }
  const say = (text, o = {}) => add({ text, o }), no = (text, o) => add({ text, o: { bad: true, ...o }, now: true });
  function pump() {
    clearTimeout(due); for (let i = queue.length - 1; i >= 0; i--) if (queue[i].now && Date.now() - queue[i].at > 60000) queue.splice(i, 1); if (!queue.length) return;
    const seen = !document.hidden && MODES.includes(Shell.mode), i = seen ? queue.findIndex((it) => (it.text ? Date.now() - said.at > 3000 : !Kit.busy())) : -1;
    if (i >= 0) { const [it] = queue.splice(i, 1); if (it.text) { said = { text: it.text, at: Date.now() }; Kit.toast(it.text, it.o); } else it.show(); } if (queue.length) due = setTimeout(pump, 400);
  }
  document.addEventListener('visibilitychange', () => { if (!document.hidden) pump(); });
  /** A window with one thing to read and one way out of it. `then` runs however it is closed. */
  const tell = (title, body, label, then) => add({ show: () => { const box = Kit.dialog({ title, width: 360, stay: true, closed: () => then?.(), view: () => h('p', { class: 'soft', key: 'body' }, body), foot: () => [h('span', { class: 'grow' }), button(label, () => box.close(), { kind: 'primary' })] }); setTimeout(() => box.node.querySelector('.btn.primary')?.focus(), 30); } });

  // ---- The engine's notices ----------------------------------------------------------------------------------------------
  const RELOAD = { label: 'Load again', run: () => load() }, PICTURE = 'That file cannot be used as a picture. PNG, JPG, WebP, GIF and SVG work.', LOCKED = 'Somebody has locked this version.';
  /** By the engine's name of its sentence. Null: it can be seen anyway, or is said below in another way. */
  const SAID = {
    'errors.generic': () => no('That did not work. Try again in a moment.'), 'errors.connection-error': () => no('The server did not answer. Check your connection.'), 'errors.internal-worker-error': () => no('A part of the editor stopped working.', { action: RELOAD }),
    'errors.save-rejected-damaged-data': () => say('Something on this page is damaged, so your last change was undone.', { bad: true }), 'errors.save-rejected-changes-undone-in-file': (n) => say(`The server did not take your last change to ${quote(n) || 'another file'}, so it was undone.`, { bad: true }),
    'errors.paste-data-validation': () => no('That cannot be pasted here.'), 'errors.clipboard-not-implemented': () => no(`This window may not use the clipboard. Use ${Kit.keyName('mod+c')} and ${Kit.keyName('mod+v')}.`), 'errors.clipboard-api-unavailable': () => no(`This window may not use the clipboard. Use ${Kit.keyName('mod+c')} and ${Kit.keyName('mod+v')}.`),
    'workspace.clipboard.image-copied': () => say('Copied as a picture'), 'workspace.clipboard.image-copy-failed': () => no('That could not be copied as a picture.'), 'workspace.clipboard.copying': null,
    'media.loading': () => { add({ text: 'Adding your picture…', o: {}, now: true }); }, 'errors.media-type-not-allowed': () => no(PICTURE), 'errors.media-type-mismatch': () => no(PICTURE), 'errors.media-too-large': () => no('That picture is too large for this server.'), 'errors.cannot-upload': () => no('The picture could not be added. Try again.'), 'errors.svg-parser.invalid-svg': () => no('That SVG file cannot be read.'),
    'errors.version-locked': () => no(LOCKED), 'errors.version-already-locked': () => no(LOCKED), 'errors.only-creator-can-lock': () => no('Only the person who made this version can lock it.'), 'errors.only-creator-can-unlock': () => no('Only the person who locked this version can unlock it.'),
    'workspace.versions.create-failed-unsaved': () => no('The version was not saved, because your last changes are not on the server yet.'), 'errors.comment-error': () => no('That did not work with the comment. Try again.'), 'errors.profile-props-too-large': () => no('That setting could not be saved.'), 'errors.export-too-large': () => no('That is too large to export. Choose a smaller size.'),
    'errors.circular-library-reference': () => no('That library uses this file already, so this file cannot use it.'), 'workspace.libraries.broken-library-disconnected': (n) => say(`The library ${quote(n)} could not be loaded, so this file no longer uses it. What you took from it stays.`.replace('  ', ' '), { bad: true }),
    'workspace.tokens.unknown-token-type-message': () => say('Some tokens were left out, because they are of a kind we do not know.', { bad: true }), 'workspace.tokens.error-text-edition': () => no('Finish writing first, then choose the token.'), 'workspace.tokens.font-variant-not-found': () => no('This font does not have that weight or style.'), 'errors.token-theme-already-exists': () => no('There is a theme with that name already.'), 'errors.token-set-already-exists': () => no('There is a set with that name already.'),
    ...Object.fromEntries(['workspace.tokens.notifications.source-sets-or-themes-updated', 'workspace.toast.comments-visible', 'workspace.toast.comments-hidden', 'webgl.webgl-context-lost.toast', 'webgl.webgl-context-recovered.toast', 'notifications.by-code.upgrade-version', 'notifications.by-code.maintenance', 'dashboard.removed-from-team', ...['viewer', 'editor', 'admin', 'owner'].map((r) => 'dashboard.permissions-change.' + r)].map((k) => [k, null])),
  };
  const TAG = {
    'persistence-reconnecting': null, 'persistence-failed': null, notification: null, // the bar and the line over the canvas; the message of the server
    'persistence-rejected': () => say('The server did not take your last change, so it was undone.', { bad: true }), 'persistence-rejected-other-file': () => say('The server did not take your last change to another file, so it was undone.', { bad: true }),
    'file-repaired': () => say('The server repaired something in this file. A copy from before is in the version history.'), 'file-repaired-rejected': () => say('The server repaired something in this file, and your last change was undone.', { bad: true }),
    'preview-dialog': (n) => again(n), 'restore-dialog': (n) => again(n),
  };
  const again = (n) => add({ show: async () => ((await Kit.ask({ title: 'Restore this version?', body: 'The file goes back to how it was then, for everybody.', yes: 'Restore' })) ? n.yes : n.no)?.() });
  function notice(n) {
    const own = n.code in SAID ? SAID[n.code] : n.tag in TAG ? TAG[n.tag] : undefined; if (own === null) return true; if (own) { own(n.code in SAID ? n.name : n); return true; }
    if (n.level === 'error') no('That did not work. Try again in a moment.'); else if (n.level === 'warning') no('Not everything worked. Look at what you did last.'); else console.info('[Studio] the engine said something', n.tag ?? n.level); return true;
  }

  // ---- Its windows ---------------------------------------------------------------------------------------------------------
  const CLOSED = 'This file cannot be opened here', PARTS = `It uses a part of the editor that this server has not switched on. ${admin}`;
  const ALERT = {
    'errors.migration-in-progress': ['One moment', 'The files of this team are being brought up to date. Try again in a few minutes.'], 'errors.team-feature-mismatch': ['That does not work in this team', `The team uses a part of the editor that this server has not switched on. ${admin}`], 'errors.max-quota-reached': ['That is as much as this server allows', admin],
    'errors.file-feature-mismatch': [CLOSED, PARTS, true], 'errors.feature-mismatch': [CLOSED, PARTS, true], 'errors.version-not-supported': [CLOSED, `It was made with another version of the editor than this server has. ${admin}`, true], 'errors.deprecated': [CLOSED, `It is very old and has to be converted first. ${admin}`, true],
  };
  const day = (t) => { const d = Kit.date(t); return d === Kit.date(Date.now()) ? `today, ${Kit.time(t)}` : `${d}, ${Kit.time(t)}`; };
  /** True when it is said by us. The windows that are not known here stay the engine's, and visible. */
  function shown(w) {
    if (w.type === 'webgl-unavailable') { flat = file(); panel.redraw(); return true; }
    if (w.type === 'file-restored') {
      const who = w.by || 'Somebody', what = w.label ? `the version ${quote(w.label)}` : w.at ? `the version of ${day(w.at)}` : 'an earlier version'; if (!w.unsaved) return say(`${who} restored ${what}`);
      return tell(`${who} restored an earlier version`, `The file is now ${what}. What you did in the last moments was not saved yet, and is gone.`, 'Show the file');
    }
    if (w.type !== 'alert') return false; if (w.code === 'errors.feature-not-supported') return w.yes ? tell(CLOSED, PARTS, 'Back to Home', () => Home.back()) : no('That cannot be pasted here.'); // the engine gives the way back only when it was a file
    const it = ALERT[w.code]; return it ? tell(it[0], it[1], it[2] ? 'Back to Home' : 'Close', it[2] ? () => Home.back() : w.yes) : false;
  }

  // ---- What others did -------------------------------------------------------------------------------------------------------
  const teamName = (m) => quote(m.name ?? Home.D.teams.find((t) => t.id === m.team)?.name) || 'a team', ROLE = { viewer: (t) => `You can only look at the files of ${t} now`, editor: (t) => `You can change the files of ${t} now`, admin: (t) => `You are an admin of ${t} now`, owner: (t) => `You are the owner of ${t} now` };
  const OTHERS = {
    role(m) { if (ROLE[m.role]) say(`${ROLE[m.role](teamName(m))}.`); if (Route.kind() === 'home') Home.again('teams'); },
    /** The engine leaves the file on screen, whichever team it is of, so a file of another team gets a way back. */
    removed(m) {
      const f = Route.kind() === 'editor' && m.file?.team !== m.team && m.file?.id ? m.file : null, p = Route.read(); if (Route.kind() === 'home' && (p.team === m.team || (p.project && Home.teamOf(p.project) === m.team))) Route.go('recents', {}, true);
      say(`Somebody took you out of ${teamName(m)}. Its files are not in your lists any more.`, { bad: true, ...(f && { action: { label: `Back to ${quote(f.name) || 'your file'}`, run: () => Tabs.show({ file: f.id, team: f.team, project: f.project, name: f.name }) } }) });
      const lose = () => { Tabs.forget(Tabs.list.filter((t) => t.team === m.team).map((t) => t.file)); Home.drop(m.team); }; lose(); setTimeout(lose, 600); // once more when the file on screen is left
    },
    deleted(m) { const name = quote(m.name ?? Tabs.list.find((t) => t.file === m.file)?.name); say(`${m.mine || !m.by ? `${name || 'The file you had open'} was deleted.` : `${m.by} deleted ${name || 'the file you had open'}.`} It is in Trash for a while.`, { bad: true }); setTimeout(() => Tabs.forget([m.file]), 600); },
    server(m) {
      const CLOSE = { label: 'Close', run() {} }; if (m.code === 'upgrade-version') say('There is a new version of the editor.', { stay: true, action: RELOAD }); else if (m.code === 'maintenance') say('The server will be away for a short time in a few minutes. Your work is saved as you go.', { stay: true, action: CLOSE });
      else if (m.text) say(m.text.slice(0, 400), { stay: true, action: CLOSE }); // written by the person who runs the server
    },
  };
  function hear(it) { if (Shell.mode === 'off') return false; if (it.kind === 'notice') return notice(it); if (it.kind === 'window') return shown(it); OTHERS[it.kind]?.(it); return true; }

  // ---- Why a file does not open --------------------------------------------------------------------------------------------------
  const asked = { id: null, at: 0, answer: null };
  /** The server says the same to who asks for a file that is gone and for one of somebody else. 'gone', 'closed' (it is there, but not for this person), 'broken' (nothing is wrong with it), 'out' or 'away'. */
  function why(id) {
    if (asked.id === id && Date.now() - asked.at < 15000) return asked.answer; const ask = (name, o) => Server.call(name, o).then(() => 'yes', (e) => (Server.passing(e) ? 'away' : e.type === 'authentication' || e.status === 401 ? 'out' : e.status === 404 || e.type === 'not-found' || e.type === 'validation' ? 'no' : 'broken'));
    asked.id = id; asked.at = Date.now(); return (asked.answer = !id ? Promise.resolve('gone') : ask('get-file-info', { id }).then((a) => (a === 'no' ? 'gone' : a !== 'yes' ? a : ask('get-file-libraries', { 'file-id': id }).then((b) => (b === 'yes' ? 'broken' : b === 'no' ? 'closed' : b)))));
  }

  // ---- What stays: a page or a line --------------------------------------------------------------------------------------------------
  let flat = null, shut = false, found = null, since = {}, tried = 0, busy = false, live = false, eyes = 0, seen = null; // flat: the file this computer cannot draw; shut: our own questions came back with "who are you?"; found: {id, why} for a file that the server does not give; since: when something began that may pass in a moment; tried: when the file was asked for once more
  /** True when it has been so for a while. The canvas, for one, often comes back within a moment, and that is not worth a word. */
  function still(what, yes) { if (!yes) { delete since[what]; return false; } const left = (since[what] ??= Date.now()) + 1500 - Date.now(); if (left > 0) setTimeout(() => panel.redraw(), left + 20); return left <= 0; }
  function missing(id) { if (found?.id === id) return found.why; found = { id, why: 'asking' }; why(id).then((w) => { if (found?.id !== id) return; found.why = w; if (w === 'gone') Tabs.forget([id]); panel.now(); toButton(); }); return 'asking'; }
  const toButton = () => { if (!Kit.busy()) panel.node.querySelector('.sorry .btn.primary')?.focus({ preventScroll: true }); };
  /** The page or the line that is due: ['page' or 'line', which]. */
  function trouble() {
    if (Route.kind() !== 'editor') return null; const id = file(), p = N.page(); if (p !== 'missing') found = null; if (!p) seen = null; if (p) return ['page', p === 'missing' ? missing(id) : p]; if (flat != null && flat !== id) flat = null; if (flat != null) return ['page', 'flat'];
    const s = N.saving(), line = s === 'out' || shut ? 'out' : s ?? (still('dark', N.dark()) ? 'dark' : still('held', N.held()) ? 'held' : null); return line && ['line', line];
  }
  /** Asks for the file once more, which keeps what was not saved. When that was tried already, the whole window is loaded again. */
  async function load() {
    if (busy) return; if (N.page() && Date.now() - tried > 30000 && N.again()) { tried = Date.now(); return; } busy = true; panel.redraw(); try {
      if (!Engine.clean() && !(!N.page() && !N.saving() && (await Engine.sendAll())) && !(await Kit.ask({ title: 'Load again without saving?', body: 'Your last changes to this file did not reach the server. They will be gone.', yes: 'Load again', danger: true }))) return; N.reload();
    } finally { busy = false; panel.redraw(); }
  }

  // ---- Signing in again, with the file still open -----------------------------------------------------------------------------------------
  const WHY = { 'wrong-credentials': 'That password is not right.', 'profile-blocked': `This account is blocked. ${admin}`, 'account-without-password': 'This account has no password. Go to the sign-in page for the other ways.', 'account-locked': (e) => `Too many tries. Try again in ${Account.minutes(e.wait)}.`, 'login-disabled': 'This server does not allow signing in with a password.' };
  /** The password goes from its field to the server, and is kept nowhere. */
  async function signIn() {
    const plain = Server.flag('login-with-password', true) || Server.flag('login'), how = plain ? 'login-with-password' : Server.flag('login-with-ldap') ? 'login-with-ldap' : null, who = N.whose(); if (!how) return Tabs.home(); let open = false; // Home sends to the sign-in page
    const others = ['google', 'github', 'gitlab', 'oidc', 'custom-sso'].some((f) => Server.flag('login-with-' + f));
    await Kit.form({ title: who ? 'Sign in again' : 'Sign in', yes: 'Sign in', extra: () => others && button('Other ways', () => { Kit.close(); Tabs.home(); }), view: (redraw) => [who?.email && h('p', { class: 'lead', key: 'who' }, `As ${who.email}, to go on where you were.`), !who?.email && Kit.entry('Email', { type: 'email', name: 'email', autocomplete: 'username', maxlength: '250' }),
      Kit.entry('Password', { type: open ? 'text' : 'password', name: 'password', autocomplete: 'current-password', maxlength: '500' }, { inside: Kit.iconButton(open ? 'eye-off' : 'eye', open ? 'Hide password' : 'Show password', () => { open = !open; redraw(); }) })],
    send: async (f) => {
      const email = who?.email || f.email.trim(); if (!Account.isMail(email)) return email ? 'That is not an email address.' : 'Type your email.'; if (!f.password) return 'Type your password.';
      let p; try { await Server.call(how, { email, password: f.password }); p = await Server.me(); } catch (e) { return Account.why(e, WHY); } if (!p) return 'Your password is right, but this server did not keep the sign-in. It needs an https address.';
      shut = false; asked.id = null; if (who?.id === p.id) N.welcome(); else N.reload(); panel.redraw(); // for somebody else the engine has to begin anew
    } });
  }

  // ---- What is seen -------------------------------------------------------------------------------------------------------------------------
  const home = (kind) => button('Back to Home', () => Tabs.home(), { kind, off: busy }), more = () => button('Load again', () => load(), { kind: 'primary', off: busy }), sign = () => button('Sign in', () => signIn(), { kind: 'primary', off: busy }), kept = () => (Engine.clean() ? '' : ' What you did last is not saved yet, but it is still here.');
  const PAGES = {
    gone: () => ['file', 'This file is gone', 'Somebody deleted it, or the address is wrong. Deleted files stay in Trash for a while.', home('primary')], closed: () => ['lock', 'You cannot open this file', `It belongs to a team you are not in. Ask somebody there to invite you${N.whose()?.email ? `, as ${N.whose().email}` : ''}.`, home('primary')],
    out: () => (N.whose() ? ['user', 'You are signed out', `Sign in to go on with this file.${kept()}`, home(), sign()] : ['user', 'Sign in to open this file', 'Then it opens here.', home(), sign()]), away: () => ['server', 'The server does not answer', `It may be busy, or the connection is gone.${kept()}`, home(), more()],
    flat: () => ['desktop', 'This window cannot draw the canvas', 'It needs WebGL 2, which is switched off or missing here. Updating the driver of the graphics card often helps.', home(), more()], broken: () => ['warning', 'This file could not be shown', `Something went wrong on the way. What was saved is safe.`, home(), more()],
  };
  const LINES = {
    trying: () => ['Not saved yet. Leave this window open: we keep trying, and you can go on when it worked.'], stopped: () => ['Saving has stopped, so nothing can be changed right now.', more()], refused: () => ['You may not change this file any more, so your last changes were not saved.', more()], out: () => ['You are signed out. Sign in to save your work.', sign()],
    dark: () => ['The canvas has stopped. It often comes back by itself.', more()], held: () => ['You can only look at this file right now.', button('Go on editing', () => N.release(), { kind: 'primary' })],
  };
  const panel = Kit.panel({ name: 'notices', on: 'lost saves save canvas held file rights name', view: () => {
    const t = trouble(); if (!t) return []; const [as, which] = t; if (which === 'asking') return h('div', { class: 'sorry', key: 'page' }, h('div', { class: 'nothing', key: 'asking' }, h('i', { class: 'turn' }))); if (as === 'line') { const [text, act] = LINES[which](); return h('div', { class: 'stays', role: 'alert', key: which }, icon('warning'), h('span', null, text), act); }
    const [name, title, body, ...acts] = PAGES[which](); return h('div', { class: 'sorry', key: 'page' }, h('div', { class: 'nothing', role: 'alert', key: which }, h('i', { class: 'round' }, icon(name, 24)), h('h2', null, title), h('p', null, body), h('div', { class: 'pair' }, acts)));
  } });
  panel.node.addEventListener('keydown', (e) => { if ((e.key === 'Enter' || e.key === ' ') && !Kit.isField(e.target)) e.stopPropagation(); }); // it presses the button, and is not for the canvas
  /** The engine can fall over without a word in its state, so its page is looked for as well. */
  function eye() { const p = N.page(); if (p === seen) return; seen = p; panel.now(); toButton(); }
  const view = { ...panel, start() { live = true; panel.start(); clearInterval(eyes); eyes = setInterval(eye, 500); }, stop() { live = false; clearInterval(eyes); flat = found = seen = null; shut = false; since = {}; tried = 0; panel.stop(); panel.node.replaceChildren(); } };
  addEventListener('online', () => { if (live && N.page() === 'away') N.again(); }); Server.onout(() => { if (Route.kind() === 'editor' && !shut) { shut = true; panel.redraw(); } });

  /** For the page's own stylesheet: the three kinds of notice of the engine, and its bar over the canvas (not those for a path or a grid), wherever one of our screens is shown. */
  const PAGE = 'html:is(.nx-ours, .nx-show, .nx-cover) :is(.main_ui_ds_notifications_toast__toast, .main_ui_notifications_inline_notification__new-inline, .main_ui_notifications_context_notification__context-notification, .main_ui_workspace_viewport_top_bar__viewport-actions) { display: none !important; }';
  /** Called once by the shell, before the engine starts, so that nothing is missed. */
  const start = () => { N.hear(hear); }, stop = () => { N.hear(null); clearTimeout(due); queue.length = 0; };
  return { start, stop, PAGE, view, why };
})();
