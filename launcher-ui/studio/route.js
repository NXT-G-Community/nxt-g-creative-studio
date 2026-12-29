// Where this window is. Penpot keeps its place in the address: `?screen=<name>&…`. While our Home or our sign-in page
// is on screen, Penpot gets the one name it draws nothing for, and our own place stands beside it as `nx`. So Back,
// Forward and Reload work, and a window that waits at Home costs next to nothing.
const Route = (() => {
  const BLANK = 'render-sprite', KEY = 'nx-studio', USUAL = '2.20.0', THEIRS = {
    'dashboard-recent': 'recents', 'dashboard-files': 'project', 'dashboard-search': 'search', 'dashboard-libraries': 'libraries', 'dashboard-deleted': 'trash',
    'dashboard-members': 'members', 'dashboard-invitations': 'members', 'dashboard-webhooks': 'webhooks', 'dashboard-settings': 'team', 'dashboard-fonts': 'fonts', 'dashboard-font-providers': 'fonts',
    'settings-profile': 'profile', 'settings-password': 'profile', 'settings-subscription': 'profile', 'settings-feedback': 'profile', 'settings-options': 'preferences', 'settings-notifications': 'preferences', 'settings-shortcuts': 'preferences', 'settings-integrations': 'access',
    'auth-login': 'login', 'auth-register': 'join', 'auth-register-validate': 'join', 'auth-recovery-request': 'forgot', 'auth-recovery': 'recover', 'auth-verify-token': 'verify',
  }, DOOR = ['login', 'join', 'forgot', 'recover', 'verify'], CARRY = ['token', 'invitation-token', 'email', 'error', 'invite-email']; // DOOR: the pages for people who are not signed in; CARRY: what the server puts into the links of its emails
  const push = history.pushState.bind(history), replace = history.replaceState.bind(history), listeners = new Set(), address = (q) => `${location.pathname}?${new URLSearchParams(Object.entries(q).filter(([, v]) => v != null && v !== ''))}`;
  const memory = { get: () => { try { return localStorage.getItem(KEY); } catch { return null; } }, set: (v) => { try { v ? localStorage.setItem(KEY, v) : localStorage.removeItem(KEY); } catch { /* private window */ } } };
  const no = { get: () => { try { return !!sessionStorage.getItem('nx-refused'); } catch { return false; } }, set: () => { try { sessionStorage.setItem('nx-refused', '1'); } catch { /* private window */ } } };
  let ours = memory.get() === USUAL && !no.get(); // this server ran the version we know last time; `known()` corrects it

  function read() {
    const q = new URLSearchParams(location.search);
    return { screen: q.get('screen') ?? location.hash.replace(/^#\/?/, '').split('?')[0], view: q.get('nx'), team: q.get('team-id'), project: q.get('project-id'), file: q.get('file-id'), find: q.get('find') ?? '', get: (name) => q.get(name) };
  }
  /** 'home' and 'login' (everything before the sign-in) are ours; 'editor' is a file; 'show' is a presentation; anything else is '' and stays as it is. */
  function kind() {
    const r = read(); if (!ours) return r.screen.startsWith('workspace') ? 'editor' : '';
    if (r.screen === BLANK) return DOOR.includes(r.view) ? 'login' : r.view ? 'home' : '';
    return r.screen.startsWith('workspace') ? 'editor' : r.screen === 'viewer' ? 'show' : '';
  }
  /** Penpot's pages for files, teams, the account and signing in have a place of ours. Null for every other address. */
  function translate() {
    if (!ours || !/^#?$/.test(location.hash)) return null; const q = new URLSearchParams(location.search), screen = q.get('screen');
    if (screen == null) return [...q.keys()].length ? null : { nx: 'recents' };
    if (screen.startsWith('auth-') && (q.has('nx-other') || q.has('callback-url'))) return null; // another way in, and the way back to the program that asked for it
    const nx = THEIRS[screen], project = q.get('project-id'); if (!nx) return null;
    return { nx: nx === 'project' && !project ? 'recents' : nx, 'team-id': q.get('team-id'), 'project-id': nx === 'project' ? project : null, find: nx === 'search' ? q.get('search-term') : null, ...Object.fromEntries(CARRY.map((k) => [k, q.get(k)])) };
  }
  let due = 0; const tell = () => { for (const fn of listeners) try { fn(); } catch (e) { console.warn('[Studio]', e); } };
  const wake = () => { if (!due) due = setTimeout(() => { due = 0; dispatchEvent(new PopStateEvent('popstate', { state: history.state })); }); }; // Penpot reads its address again
  function adopt() { const to = translate(); if (!to) return false; replace(history.state, '', address({ screen: BLANK, ...to })); return true; }
  for (const [name, plain] of [['pushState', push], ['replaceState', replace]]) history[name] = (...a) => { plain(...a); if (adopt()) wake(); setTimeout(tell); };
  addEventListener('popstate', () => { if (adopt()) wake(); tell(); });

  function visit(q, again) { const to = address(q), was = read().screen; if (to === location.pathname + location.search) return tell(); (again ? replace : push)(null, '', to); if (was !== BLANK || q.screen !== BLANK) wake(); tell(); }
  /**
   * Our places: 'recents', 'project' {project}, 'libraries', 'trash', 'search' {find}, for a team 'members', 'webhooks', 'team', 'fonts', for the person 'profile', 'preferences',
   * 'access', and before the sign-in 'login', 'join', 'forgot', 'recover', 'verify', which carry what a link brought in `more`. `again` takes the place of the present entry of the history.
   */
  const go = (view, { team, project, find, more } = {}, again) => visit({ screen: BLANK, nx: view, 'team-id': team, 'project-id': project, find, ...more }, again);
  const file = (t) => visit({ screen: 'workspace', 'team-id': t.team, 'file-id': t.file, 'page-id': t.page });
  const fileUrl = (t) => location.origin + address({ screen: 'workspace', 'team-id': t.team, 'file-id': t.file });
  /** Penpot's own sign-in page, for the servers that have a way in we do not know. `more`: an invitation, or what went wrong there, goes along. */
  const other = (more, again) => visit({ screen: 'auth-login', 'nx-other': 1, ...more }, again);
  /** Said when the version of the server is certain. Without it everything stays Penpot's, now and at the next start. */
  function known(yes) {
    yes &&= !no.get(); memory.set(yes ? USUAL : null); if (yes === ours) return; ours = yes;
    if (yes) { if (adopt()) wake(); tell(); } else if (read().screen === BLANK) location.replace(location.pathname);
  }
  /** This page is not Penpot, but something in front of it: it gets its own address back. */
  const leave = () => { ours = false; replace(history.state, '', first); };
  const first = location.href;
  if (window === window.top) {
    adopt(); let version = globalThis.penpotVersion; // the page says which Penpot it is before Penpot starts
    if (version != null) known(String(version).startsWith(USUAL)); else Object.defineProperty(globalThis, 'penpotVersion', { configurable: true, enumerable: true, get: () => version, set: (v) => { version = v; Object.defineProperty(globalThis, 'penpotVersion', { value: v, writable: true, configurable: true, enumerable: true }); known(String(v).startsWith(USUAL)); } });
  }
  /** The version is right but its engine is not: this window keeps Penpot's own pages until it is closed. */
  const refuse = () => { no.set(); known(false); };
  return { read, kind, go, file, fileUrl, other, refuse, leave, on: (fn) => { listeners.add(fn); }, get ours() { return ours; } };
})();
