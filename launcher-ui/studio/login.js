// Everything before the sign-in: signing in, making an account, a forgotten password, and what the links of emails open. The address says which of
// these it is, so Back works. A password goes from its field to the user's own server and is kept nowhere. Ways in we do not know stay on the server's own page.
const Login = (() => {
  let view = 'in', busy = null, wrong = null, good = null, next = null, mail = '', open = false, agreed = false, live = false, seen = null, turn = 0, looked = false, link = {}, stuck = null, s = Account.secret(); // busy: what is on its way; good: said above the fields, next: the same for the next page; link: what the address brought; turn: grows with every change of place
  const icon = Kit.icon, { why, isMail, minutes } = Account, used = new Set(), host = () => CONFIG.server || location.host; // used: links that were sent to the server; it takes each of them once
  const plain = () => Server.flag('login-with-password', true) || Server.flag('login'), ldap = () => Server.flag('login-with-ldap'), others = () => ['google', 'github', 'gitlab', 'oidc', 'custom-sso'].some((f) => Server.flag('login-with-' + f)), known = () => typeof globalThis.penpotFlags === 'string'; // known: the page has said what this server can do
  const WHY = {
    'wrong-credentials': 'That email and password do not belong together.', 'profile-blocked': 'This account is blocked. Ask the person who runs your server.', 'account-without-password': 'This account has no password yet. “Forgot it?” sends you a link to choose one.', 'account-locked': (e) => `Too many tries. Try again in ${minutes(e.wait)}.`,
    'profile-not-verified': 'This account is not confirmed yet. Open the link in the email you got.', 'login-disabled': 'This server does not allow signing in with a password.', 'ldap-not-initialized': 'LDAP is not ready on this server. Ask the person who runs it.', 'params-validation': 'That is not an email address.',
  };
  // What single sign-on comes back with. Without a word for it: the person pressed Cancel there.
  const BACK = { 'registration-disabled': 'This server is closed for new accounts. Ask for an invitation.', 'profile-blocked': WHY['profile-blocked'], 'auth-provider-not-allowed': 'This server does not take accounts from there. Try another way to sign in.', 'email-domain-not-allowed': 'This server does not take addresses like yours. Ask the person who runs it.', 'unable-to-auth': null };
  const JOIN = { ...Account.PASSWORD, 'params-validation': 'Look at your name and your email again.', 'registration-disabled': BACK['registration-disabled'], 'email-does-not-match-invitation': 'The invitation is for another email. Use the address it was sent to.', 'email-domain-is-not-allowed': BACK['email-domain-not-allowed'], 'email-already-exists': 'There is an account with this email already. Sign in, or choose a new password with “Forgot it?”.', 'email-has-permanent-bounces': Account.BOUNCED, 'email-has-complaints': Account.BOUNCED };
  const SORRY = 'The invitation does not work any more. Ask for a new one.';

  // ---- Coming and going --------------------------------------------------------------------------------------------------
  const set = (o) => { ({ view = view, busy = busy, wrong = wrong, open = open } = o); panel.now(); }, first = (n) => { const all = panel.node.querySelector('.middle'); (all?.querySelector(n ?? 'input') ?? all?.querySelector('.btn'))?.focus(); };
  const go = (to, more) => Route.go(to, { more }, true), invited = () => (link.invitation ? { 'invitation-token': link.invitation } : {}), visit = (to) => { const v = panel.node.querySelector('[name=email]')?.value.trim(); if (v) mail = v; Route.go(to, { more: invited() }); };
  /** Loads the page again, now with the engine as the person who has signed in. `team`: that one is chosen. */
  const land = (team) => { if (team) { Home.pick(team); Account.next('joined'); } location.replace(location.pathname + (team ? `?screen=dashboard-recent&team-id=${encodeURIComponent(team)}` : '')); };
  const TITLES = { in: 'Sign in', join: 'Make an account', finish: 'Make an account', closed: 'Make an account', made: 'Make an account', forgot: 'Forgot password', sent: 'Forgot password', recover: 'Choose a password' };
  /** What the address asks for. The same address twice changes nothing: what is being typed stays. */
  function arrive() {
    const r = Route.read(), now = location.search; if (!live || seen === now) return; seen = now; turn++; link = { invitation: r.get('invitation-token'), token: r.get('token'), error: r.get('error') };
    if (['login', 'join', 'forgot'].includes(r.view) && !(r.view === 'join' && link.token) && known() && !plain() && !(ldap() && r.view === 'login')) return Route.other({ ...invited(), error: link.error }, true); // in place of this entry, so that Back does not lead here again
    mail = r.get('email') || r.get('invite-email') || mail; busy = wrong = stuck = null; good = next; next = null; open = agreed = false; s = Account.secret();
    if (r.view === 'verify') { view = 'verify'; verify(link.token); } else if (r.view === 'recover') { view = 'recover'; if (!link.token) broken(); } else if (r.view === 'forgot') view = 'forgot'; else if (r.view === 'join') view = link.token ? 'finish' : link.invitation || !known() || Server.flag('registration', true) ? 'join' : 'closed'; else { view = 'in'; if (link.error) wrong = link.error in BACK ? BACK[link.error] : 'Signing in did not work there. Try again.'; }
    document.title = TITLES[view] ?? stuck?.title ?? 'NXT-G Creative Studio'; panel.now(); const mine = turn; setTimeout(() => live && turn === mine && first(mail && view === 'in' ? '[name=password]' : mail && view === 'join' ? '[name=fullname]' : null), 60);
    // This window may have been signed in from another one. Looked at once only, so that it can never go round in circles.
    if (!looked && ['in', 'join', 'closed'].includes(view)) { looked = true; Server.me().then((p) => { if (p && live && turn === mine && !busy) return link.invitation ? enter(link.invitation) : Route.go('recents', {}, true); }).catch(() => {}); }
  }

  // ---- Signing in ----------------------------------------------------------------------------------------------------------
  /** Somebody is signed in now. The invitation that came along is taken up, then the page starts anew. */
  async function enter(invitation) {
    let p; try { p = await Server.me(); } catch (e) { if (view !== 'verify') throw e; return failed(e, () => enter(invitation)); }
    if (!p) return view === 'verify' ? broken('You are not signed in yet', 'Your link is right, but this server did not keep the sign-in. It needs an https address.') : set({ busy: null, wrong: 'Your password is right, but this server did not keep the sign-in. It needs an https address.' }); if (!invitation) return land();
    let r; try { r = await Server.call('verify-token', { token: invitation }); } catch (e) { return failed(e, () => enter(invitation)); } r?.state === 'created' ? land(r.teamId ?? r.organizationTeamId) : land();
  }
  async function signIn(form, how) {
    if (busy) return; const email = form.email.value.trim(), password = form.password.value, mine = turn; mail = email; if (!isMail(email)) { set({ wrong: email ? WHY['params-validation'] : 'Type your email.' }); return first('[name=email]'); } if (!password) { set({ wrong: 'Type your password.' }); return first('[name=password]'); }
    good = null; set({ busy: how, wrong: null });
    try { const r = await Server.call(how, { email, password, ...invited() }); await enter(r?.invitationToken ?? link.invitation); } catch (e) {
      if (turn !== mine) return; const dead = link.invitation && (e.code === 'invalid-token' || (e.status < 500 && !(e.code in WHY) && !Server.passing(e))); if (dead) link.invitation = null; // the password was not wrong: an invitation that has ended keeps the door shut
      set({ busy: null, wrong: dead ? `${SORRY} You can sign in without it.` : why(e, WHY) }); if (!dead) { first('[name=password]'); panel.node.querySelector('[name=password]')?.select(); }
    }
  }
  async function send(form) {
    if (busy) return; const email = form.email.value.trim(), mine = turn; mail = email; if (!isMail(email)) { set({ wrong: email ? WHY['params-validation'] : 'Type your email.' }); return first(); } set({ busy: 'send', wrong: null });
    try { await Server.call('request-profile-recovery', { email }); } catch (e) { if (turn !== mine) return; if (e.code === 'offline' || e.status === 429 || e.status >= 500) return set({ busy: null, wrong: why(e) }); } // whether the address has an account is not told
    if (turn === mine) { set({ busy: null, view: 'sent' }); first(); }
  }

  // ---- A new account ----------------------------------------------------------------------------------------------------------
  /** The server has made the account: signed in at once, or after a link in an email. */
  async function made(r) { if (r?.invitationToken || r?.isActive) return enter(r.invitationToken); mail = r?.email ?? mail; set({ busy: null, view: 'made' }); first(); }
  async function make(form) {
    if (busy) return; const fullname = form.fullname.value.trim(), email = form.email.value.trim(), password = form.password.value, mine = turn; mail = email;
    const no = !fullname ? ['[name=fullname]', 'Type your name.'] : !isMail(email) ? ['[name=email]', email ? WHY['params-validation'] : 'Type your email.'] : Account.lacks(password, email) ? ['[name=password]', Account.lacks(password, email)] : needsYes() && !agreed ? ['.check', 'Agree to the terms first.'] : null; if (no) { set({ wrong: no[1] }); return first(no[0]); }
    set({ busy: 'make', wrong: null });
    try { const { token } = await Server.call('prepare-register-profile', { fullname: fullname.slice(0, 250), email, password, ...invited() }); await made(await Server.call('register-profile', { token })); }
    catch (e) { if (turn !== mine) return; if (link.invitation && (e.code === 'invalid-token' || (e.code === 'server-error' && e.status === 500))) return failed(e); set({ busy: null, wrong: why(e, JOIN) }); first(`[name=${/password/.test(e.code) ? 'password' : 'email'}]`); }
  }
  /** Single sign-on has prepared everything, only the yes is missing. */
  async function finish() { if (busy) return; if (needsYes() && !agreed) return set({ wrong: 'Agree to the terms first.' }); const mine = turn; set({ busy: 'make', wrong: null }); try { await made(await Server.call('register-profile', { token: link.token })); } catch (e) { if (turn === mine) Server.passing(e) || e.code in JOIN ? set({ busy: null, wrong: why(e, JOIN) }) : failed(e); } }
  const needsYes = () => Server.flag('terms-and-privacy-checkbox'), paper = (name, label) => { const at = globalThis[name]; return /^https?:/.test(at ?? '') && link_(label, () => window.open(at, '_blank', 'noopener')); };
  const terms = () => needsYes() && h('div', { class: 'terms', key: 'terms' }, Kit.check('I agree to the terms of this server', agreed, (v) => { agreed = v; set({ wrong: null }); }), paper('penpotTermsOfServiceURI', 'Terms'), paper('penpotPrivacyPolicyURI', 'Privacy'));

  // ---- The links of emails ----------------------------------------------------------------------------------------------------
  async function recover(form) {
    if (busy) return; const password = form.password.value, no = Account.lacks(password) ?? (password !== form.again.value ? 'The two passwords are not the same.' : null), mine = turn; if (no) { set({ wrong: no }); return first(); } set({ busy: 'recover', wrong: null });
    try { await Server.call('recover-profile', { token: link.token, password }); } catch (e) { if (turn !== mine) return; if (e.code in Account.PASSWORD || Server.passing(e)) { set({ busy: null, wrong: why(e, Account.PASSWORD) }); return first(); } return broken('This link does not work any more', 'A link for a new password works for 15 minutes, and only once.', [['Send a new link', () => go('forgot')], ['Back to sign in', () => go('login')]]); }
    next = 'Your new password is set.'; go('login');
  }
  const HOME = ['Go to Home', () => land()], SIGN = ['Go to sign in', () => go('login')];
  /** A page that says what went wrong and what can be done. `ways`: [[label, run]], the first one is the big button. */
  function broken(title = 'This link does not work any more', body = 'It was used already, or somebody took it back. Ask for a new one.', ways = [SIGN]) { stuck = { title, body, ways }; set({ busy: null, wrong: null, view: 'stuck' }); document.title = title; first(); }
  /** The server did not take a link or an invitation. `again` is offered when it did not even look at it. */
  async function failed(e, again) {
    const mine = turn; if (again && Server.passing(e)) return broken(e.status === 429 ? 'One moment' : 'The server did not answer', why(e), [['Try again', () => { set({ view: 'verify' }); again(); }]]);
    const p = await Server.me().catch(() => null); if (turn !== mine || !live) return; const way = [p ? HOME : SIGN], { reason, code } = { ...e.body, code: e.code };
    if (reason === 'email-mismatch') return broken('This is for somebody else', `You are signed in as ${p?.email ?? 'somebody else'}, and the invitation is for another email.`, [['Log out and go on', () => Home.logOut(location.href)], ['Stay signed in', () => land()]]);
    if (reason === 'token-expired') return broken('This link is too old', 'Links work for a short time only. Ask for a new one.', way);
    if (code === 'email-already-exists') return broken('Another account has that email', 'So your email was not changed.', way); if (code === 'profile-blocked') return broken('This account is blocked', 'Ask the person who runs your server.', way);
    if (code === 'max-quote-reached') return broken('This team is full', 'Ask the person who invited you to make room.', way); if (code === 'canceled-invitation') return broken('The invitation was taken back', 'Ask the person who invited you for a new one.', way);
    if (code === 'already-an-organization-member') return broken('You are in already', 'There is nothing left to do.', [['Go to Home', () => land(e.body.teamId)]]); if (code === 'organization-not-found') return broken('What you were invited to is gone', 'Ask the person who invited you.', way); broken(undefined, undefined, way);
  }
  async function verify(token) {
    if (!token || used.has(token)) return broken(); const mine = turn, was = await Server.me().catch(() => null); if (turn !== mine || !live) return; used.add(token);
    let r; try { r = await Server.call('verify-token', { token }); } catch (e) { return turn === mine && failed(e, () => { used.delete(token); verify(token); }); } if (!live) return;
    const on = () => enter(r.invitationToken).catch((e) => failed(e, () => enter(r.invitationToken)));
    if (r?.iss === 'verify-email' && was && r.profileId && was.id !== r.profileId) return broken('You are in another account now', `This link belongs to ${r.email}, so you are signed in there now and no longer as ${was.email}.`, [['Go on', () => { set({ view: 'verify' }); on(); }], ['Log out', () => Home.logOut()]]); // the server has done it already
    if (r?.iss === 'verify-email' || r?.iss === 'auth') return on();
    if (r?.iss === 'team-invitation' && r.state === 'created') return land(r.teamId ?? r.organizationTeamId);
    if (r?.iss === 'team-invitation' && r.state === 'pending') return go(r.redirectTo === 'auth-login' ? 'login' : 'join', { 'invitation-token': r.invitationToken });
    if (r?.iss !== 'change-email') return broken(); const p = await Server.me().catch(() => null); if (turn !== mine) return;
    if (p && r.profileId && p.id !== r.profileId) return broken('The email is changed', `The link was for another account, which signs in with ${r.email} from now on. You are still signed in as ${p.email}.`, [HOME]);
    if (p) { Engine.profileChanged(); Route.go('profile', {}, true); Home.again('me'); Kit.toast('Your email is changed'); } else { mail = r.email ?? mail; next = 'Your email is changed. Sign in with the new one.'; go('login'); }
  }

  // ---- What is seen -------------------------------------------------------------------------------------------------------------
  const field = (label, props, beside, inside) => Kit.entry(label, { required: true, ...props }, { beside, inside }), link_ = (label, run) => h('button', { type: 'button', class: 'link', onclick: () => run() }, label);
  const message = () => [good && h('p', { class: 'fine', role: 'status', key: 'good' }, icon('check'), h('span', null, good)), wrong && h('p', { class: 'wrong', role: 'alert', key: 'wrong' }, icon('warning'), h('span', null, wrong))];
  const big = (label, what, run, second) => h('button', { type: run ? 'button' : 'submit', class: Kit.cls('btn huge', second ? 'secondary' : 'primary'), key: label, disabled: !!busy, onclick: run ?? null }, busy === what ? h('i', { class: 'turn' }) : null, h('span', null, label));
  const eye = () => Kit.iconButton(open ? 'eye-off' : 'eye', open ? 'Hide password' : 'Show password', () => set({ open: !open })), emailField = () => field('Email', { type: 'email', name: 'email', autocomplete: 'username', maxlength: '250', value: mail });
  const form = (key, run, ...kids) => h('form', { key, novalidate: true, onsubmit: (e) => { e.preventDefault(); run(e.currentTarget); } }, kids), head = (title, lead) => [h('h1', { key: 'title' }, title), h('p', { class: 'lead', key: 'lead' }, lead)];
  const back = (label = 'Back to sign in', words) => h('p', { class: 'also', key: 'back' }, words && h('span', { class: 'soft' }, words), link_(label, () => visit('login'))), fresh = (label, twice) => Account.chosen(label, s, () => panel.now(), twice);
  const VIEWS = {
    in: () => form('in', (f) => signIn(f, plain() || !known() ? 'login-with-password' : 'login-with-ldap'), head('Sign in', link.invitation ? `to join your team on ${host()}` : `to ${host()}`), emailField(), field('Password', { type: open ? 'text' : 'password', name: 'password', autocomplete: 'current-password', maxlength: '500' }, Server.flag('smtp') && plain() && link_('Forgot it?', () => visit('forgot')), eye()),
      message(), big('Sign in', plain() || !known() ? 'login-with-password' : 'login-with-ldap'), ldap() && plain() && big('Sign in with LDAP', 'login-with-ldap', (e) => signIn(e.currentTarget.closest('form'), 'login-with-ldap'), true),
      (others() || (plain() && (link.invitation || Server.flag('registration', true)))) && h('p', { class: 'also', key: 'also' }, others() && link_('Other ways to sign in', () => Route.other(invited())), plain() && (link.invitation || Server.flag('registration', true)) && link_('Make an account', () => visit('join')))),
    join: () => form('join', make, head(link.invitation ? 'Join your team' : 'Make an account', link.invitation ? `Make your account on ${host()}` : `on ${host()}`), field('Your name', { type: 'text', name: 'fullname', autocomplete: 'name', autocapitalize: 'words', maxlength: '250' }), emailField(), fresh('Password'), terms(), message(), big('Make account', 'make'), back('Sign in', 'Already have one?')),
    finish: () => form('finish', finish, head('Almost there', `Your account on ${host()} is ready to be made.`), terms(), message(), big('Make account', 'make'), back()),
    closed: () => h('div', { key: 'closed' }, head('This server is closed', `New people come to ${host()} by invitation. Ask the person who runs it to invite you.`), big('Back to sign in', null, () => visit('login'))),
    made: () => h('div', { key: 'made' }, head('Look in your inbox', `We sent a link to ${mail}. Open it within 3 days and your account is ready.`), back()),
    forgot: () => form('forgot', send, head('Forgot password', 'We send you a link to choose a new one.'), emailField(), message(), big('Send the link', 'send'), back()),
    sent: () => h('div', { key: 'sent' }, head('Look in your inbox', `If ${mail} has an account here, a link is on its way. It works for 15 minutes. If nothing comes, try again a quarter of an hour later.`), back()),
    recover: () => form('recover', recover, head('Choose a new password', 'You are signed out everywhere when it is set.'), fresh('New password', true), message(), big('Set password', 'recover'), back()),
    verify: () => h('div', { key: 'verify', 'aria-busy': 'true' }, head('One moment', 'Your link is being looked at.'), h('i', { class: 'turn' })),
    stuck: () => h('div', { key: 'stuck' }, head(stuck?.title, stuck?.body), (stuck?.ways ?? []).map(([label, run], i) => big(label, null, () => run(), i > 0))),
  };
  /** The seven bars, moving slowly on the dark side. */
  function scene(node) { const c = document.createElement('canvas'); c.setAttribute('aria-hidden', 'true'); node.append(c); let play = null; node.play = () => { play ??= Stage.play(c, { scene: 'idle', stage: 'ink', view: 46, pointer: document }); }; node.rest = () => { play?.stop(); play = null; }; }
  const panel = Kit.panel({ name: 'login', on: 'claude', view: () => [h('div', { class: 'side', key: 'side' }, h('div', { class: 'brand' }, h('i', { html: Tabs.MARK }), 'NXT-G Creative Studio'), h('div', { class: 'middle' }, VIEWS[view]()), h('p', { class: 'foot' }, 'Your password goes only to your own server.')), h('div', { class: 'scene', key: 'scene', use: scene, data: null })] });
  Route.on(() => { if (live && Route.kind() === 'login') arrive(); });
  return {
    ...panel, start() { live = true; seen = null; view = 'in'; busy = wrong = null; panel.start(); arrive(); const n = panel.node.querySelector('.scene'); n?.rest(); if (Route.kind() === 'login') n?.play(); Shell.shown(); },
    stop() { live = false; turn++; panel.stop(); panel.node.querySelector('.scene')?.rest(); panel.node.replaceChildren(); }, redraw: panel.redraw,
  };
})();
