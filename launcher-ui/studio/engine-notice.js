// What the engine wants to say: `Engine.notice`. It speaks in four ways: a notice (one at a time), a window of its own, a
// page in the place of the file, and what the server tells every open window about others. All of it is brought here and
// given to one listener as {kind, …}, told apart by tag, type and code. Most notices have neither, only a sentence in the
// language of the person: `code` is then the name of that sentence in the engine's own dictionary, never the sentence itself.
Engine.notice = (() => {
  const { get, S, kw, word, emit, find, list, patch, deref, slice, needs, started, say } = Engine._;
  const HIDE = '$app$main$data$notifications$hide', SHUT = '$app$main$data$modal$hide', PAGE = '$app$main$router$assign_exception', SAID = '$app$util$i18n$tr', STREAM = '$app$main$store$stream', TYPE = '$potok$v2$core$type',
    SOCKET = '$app$main$data$websocket$initialize', PROFILE = '$app$main$data$profile$refresh_profile', TRYING = '$app$main$data$persistence$save_retrying_QMARK_', LOOKING = '$app$main$data$workspace$common$set_workspace_read_only';
  needs(HIDE, SHUT, PAGE, SAID, STREAM, TYPE, SOCKET, PROFILE, TRYING, LOOKING);
  const WINDOW = 'app.main.data.modal/modal', MESSAGE = ':app.main.data.websocket/message', NOBODY = '00000000-0000-0000-0000-000000000000', text = (v) => (v == null ? null : String(v)), run = (fn) => (typeof fn === 'function' ? () => { try { fn(); } catch (e) { say(e); } } : null);

  // ---- Which sentence it is ------------------------------------------------------------------------------------------------
  const PLAIN = ['generic', 'connection-error', 'save-failed', 'save-rejected-changes-undone', 'save-rejected-damaged-data', 'paste-data-validation', 'version-locked', 'only-creator-can-lock', 'only-creator-can-unlock', 'version-already-locked', 'profile-props-too-large', 'internal-worker-error', 'svg-parser.invalid-svg',
    'comment-error', 'media-type-not-allowed', 'media-too-large', 'media-type-mismatch', 'cannot-upload', 'clipboard-not-implemented', 'clipboard-api-unavailable', 'export-too-large', 'circular-library-reference', 'token-theme-already-exists', 'token-set-already-exists', 'version-not-supported', 'deprecated'].map((k) => 'errors.' + k)
    .concat(['workspace.clipboard.copying', 'workspace.clipboard.image-copied', 'workspace.clipboard.image-copy-failed', 'workspace.versions.create-failed-unsaved', 'workspace.tokens.notifications.source-sets-or-themes-updated', 'workspace.tokens.unknown-token-type-message', 'workspace.tokens.error-text-edition', 'workspace.tokens.font-variant-not-found',
      'workspace.toast.comments-visible', 'workspace.toast.comments-hidden', 'media.loading', 'webgl.webgl-context-lost.toast', 'webgl.webgl-context-recovered.toast', 'notifications.by-code.upgrade-version', 'notifications.by-code.maintenance', ...['viewer', 'editor', 'admin', 'owner'].map((r) => 'dashboard.permissions-change.' + r)]);
  const NAMING = ['errors.save-rejected-changes-undone-in-file', 'workspace.libraries.broken-library-disconnected', 'dashboard.removed-from-team', 'errors.migration-in-progress', 'errors.team-feature-mismatch', 'errors.file-feature-mismatch', 'errors.feature-mismatch', 'errors.feature-not-supported', 'errors.max-quota-reached'], MARK = '\u0001'; // these have a name in them, for example of a file
  /** {code, name}: which sentence of the engine this is, and the name in it. `code` is null for one we do not know. */
  function which(sentence) {
    if (typeof sentence !== 'string' || !sentence) return { code: null, name: null };
    for (const k of PLAIN) if (find(SAID, 1)(k) === sentence) return { code: k, name: null };
    for (const k of NAMING) { const [a, b = ''] = String(find(SAID, 2)(k, MARK)).split(MARK); if ((a || b) && sentence.length >= a.length + b.length && sentence.startsWith(a) && sentence.endsWith(b)) return { code: k, name: sentence.slice(a.length, sentence.length - b.length) || null }; }
    return { code: null, name: null };
  }

  // ---- Bringing it ------------------------------------------------------------------------------------------------------------
  let hear = null; const last = {};
  /** Gives it to the listener. What that takes, the engine forgets; what it does not take stays with the engine, and visible. */
  const bring = (what, forget) => queueMicrotask(() => { let took = false; try { took = !!hear?.(what); } catch (e) { say(e); } if (took) forget?.(); });
  /** A notice may be gone again with the next change, so it is caught at once and not at the next frame. */
  slice('notice', (s) => {
    const n = get(s, 'notification'); if (n === last.notice) return n; last.notice = n; if (n == null) return n; const tag = word(get(n, 'tag')); if (tag === 'sync-dialog') return n; // engine-library.js asks this one
    bring({ kind: 'notice', tag, ...which(get(n, 'content')), level: word(get(n, 'level')) ?? 'info', yes: run(get(n, 'accept', 'callback')), no: run(get(n, 'cancel', 'callback')) }, () => { if (S('notification') === n) emit(find(HIDE, 0)()); }); return n;
  });
  slice('window', (s) => {
    const m = get(s, kw(WINDOW)); if (m === last.window) return m; last.window = m; if (m == null) return m; const p = get(m, 'props'), at = get(p, 'date');
    bring({ kind: 'window', type: word(get(m, 'type')), ...which(get(p, 'message')), by: get(p, 'fullname'), label: get(p, 'label'), at: at == null ? null : Number(at.valueOf()), unsaved: !!get(p, 'unsaved'), yes: run(get(p, 'on-accept')) }, () => { if (S(kw(WINDOW)) === m) emit(find(SHUT, 0)()); }); return m;
  });
  const teamOf = (id) => (S('teams') ? get(S('teams'), Engine._.uuid(id), 'name') : null);
  function person(id) { if (!id) return null; const u = Engine._.uuid(id); return get(S('profiles'), u, 'fullname') ?? get(list(get(S('teams'), S('current-team-id'), 'members')).find((m) => text(get(m, 'id')) === id), 'name') ?? null; }
  /** What the server tells this window about others. It arrives at Home too, where the engine itself does not listen. */
  function message(m) {
    const type = word(get(m, 'type')), team = text(get(m, 'team-id')), file = text(get(m, 'file-id'));
    if (type === 'team-role-change') bring({ kind: 'role', team, name: teamOf(team), role: word(get(m, 'role')) });
    else if (type === 'team-membership-change' && word(get(m, 'change')) === 'removed') bring({ kind: 'removed', team, name: get(m, 'team-name') ?? teamOf(team), file: Engine.file() });
    else if (type === 'file-deleted') { const by = text(get(m, 'profile-id')), f = Engine.file(); bring({ kind: 'deleted', file, name: f.id === file ? f.name : null, mine: by === text(S('profile', 'id')), by: person(by) }); }
    else if (type === 'notification') bring({ kind: 'server', code: word(get(m, 'code')), text: text(get(m, 'message')) });
  }
  started(() => find(STREAM, 0).subscribe((e) => { try { if (e != null && String(find(TYPE, 1)(e)) === MESSAGE) message(deref(e)); } catch (x) { say(x); } }));

  // ---- How it is now ----------------------------------------------------------------------------------------------------------
  slice('saves', (s) => get(s, 'persistence', 'error') ?? get(s, 'persistence', 'recovering')); slice('canvas', (s) => get(s, 'render-state', 'lost')); slice('held', (s) => get(s, 'workspace-global', 'read-only?'));
  const KIND = { 'not-found': 'missing', authorization: 'missing', authentication: 'out', 'bad-gateway': 'away', 'service-unavailable': 'away', 'gateway-error': 'away', network: 'away', offline: 'away' };
  /** What stands in the place of the file: 'missing' (the server does not give it), 'out' (nobody is signed in any more), 'away' (the server), 'broken', or null. */
  const page = () => { const e = S('exception'); return e ? KIND[word(get(e, 'type'))] ?? 'broken' : Engine.failed() ? 'broken' : null; };
  /** Null while saving works or was only just interrupted. 'trying': it goes on by itself; 'refused': this person may not change the file any more; 'out'; 'stopped': nothing that was done since is on the server, and nothing will be. */
  function saving() {
    const p = S('persistence'), bad = word(get(p, 'status')) === 'error'; if (!bad && get(p, 'recovering') !== true) return null; if (find(TRYING, 1)(p)) return 'trying';
    return word(get(p, 'error', 'cause-type')) === 'authentication' ? 'out' : word(get(p, 'error', 'code')) === 'save-permission-denied' ? 'refused' : 'stopped';
  }
  /** True while the graphics card has let go of the canvas. The engine paints it again when the card comes back. */
  const dark = () => !!S('render-state', 'lost');
  /** True when the engine only lets one look at the file, though this person may change it, and nothing of the above is the reason. */
  const held = () => S('workspace-global', 'read-only?') === true && !S('workspace-global', 'preview-id') && !S('workspace-global', 'persistence-lock') && !dark() && Engine.canEdit(), release = () => emit(find(LOOKING, 1)(false));
  /** The person this window belongs to: {id, email}, or null. */
  const whose = () => { const id = text(S('profile', 'id')); return id && id !== NOBODY ? { id, email: get(S('profile'), 'email') ?? '' } : null; };

  // ---- Going on ---------------------------------------------------------------------------------------------------------------
  /** Asks for the file once more. What was not saved yet is kept. False when only loading the whole window again can help. */
  const again = () => !!S('exception') && word(get(S('exception'), 'type')) !== 'wasm-error' && emit(find(PAGE, 1)(null));
  /** Loads the window again, without the question the browser would ask. */
  const reload = () => { globalThis.onbeforeunload = null; location.reload(); };
  /** The same person has signed in again. The connection is made anew, and changes that were turned away meanwhile are sent when the file is back; opened as it is, the engine would throw them away. */
  function welcome() {
    const p = S('persistence'), waits = list(get(p, 'queue')).length + list(get(p, 'buffer')).length > 0;
    if (p && saving() && S('exception')) emit((s) => patch(s, { persistence: patch(get(s, 'persistence'), { error: null, attempts: null, recovering: null, 'retry-token': null, 'retry-for': null, 'failing-since': null, 'slow-failures': null, ...(waits ? { status: kw('retrying'), suspended: true } : { status: kw('saved') }) }) }));
    emit(find(SOCKET, 0)(), find(PROFILE, 0)()); return again();
  }
  return { hear: (fn) => { hear = fn; }, which, page, saving, dark, held, release, whose, again, reload, welcome };
})();
