// A file as it will be used: the bar, the pictures of its screens, what is said when there is nothing to play, and the keys.
// The screens themselves are played by the engine (engine-viewer.js); PAGE is what its page needs to stand under our bar.
const Present = (() => {
  const { icon, iconButton, button, cls } = Kit, P = Engine.show, html = document.documentElement, KEY = 'nx-screens', NAME = 'NXT-G Creative Studio', LATE = 8000, STUCK = 45000; // after so many ms of waiting the server is asked, and after so many it can be tried again
  let live = false, now = 'loading', settled = false, seen = false, talks = false, asked = false, idle = false, mended = false; // now: what the engine can play, or 'door': nobody is signed in; settled: this page was made ready; seen: something was played already; talks: comments are on, also while a page is on its way; asked: they were switched on again for this page
  let trouble = null, slow = 0, soon = 0, rest = 0, px = 0, py = 0, turn = 0, offs = []; // trouble: 'slow', 'stuck' or 'away'; slow, soon, rest: timers; turn: grows with every start, so that late answers count for nothing
  let side = (() => { try { return localStorage.getItem(KEY) !== 'no'; } catch { return true; } })();

  // ---- What goes on ----------------------------------------------------------------------------------------------------------
  const playable = () => now === 'ready', comments = () => !CONFIG.offline && P.rights().comment, opened = () => side && !P.isFull() && ['ready', 'loading'].includes(now) && P.screens().length > 0;
  /** The page of the engine and our own parts keep room for each other. */
  function dress() {
    const on = { screens: live && opened(), full: live && P.isFull(), idle: live && idle }; for (const [k, yes] of Object.entries(on)) { html.classList.toggle('nx-' + k, yes); Shell.ui.classList.toggle(k, yes); }
    html.classList.toggle('nx-lost', live && !!wall()); if (live) document.title = P.file().name ? `${P.file().name} – ${NAME}` : NAME;
  }
  const fitSoon = () => requestAnimationFrame(() => requestAnimationFrame(() => live && playable() && P.refit()));
  function follow() {
    if (!live) return; clearTimeout(soon); const was = now, mine = turn; now = P.state();
    if (now === 'page') { if (!mended) { mended = true; const to = new URL(location.href); for (const k of ['page-id', 'index', 'frame-id']) to.searchParams.delete(k); location.replace(to.href); } now = 'loading'; } // the engine does not come back from this one by itself
    if (now === 'screen') { P.goTo(0); now = 'loading'; }
    if (now === 'loading') { settled = asked = false; if (!slow) slow = setTimeout(late, LATE); soon = setTimeout(follow, 300); } else { clearTimeout(slow); slow = 0; trouble = null; }
    if (now === 'lost' && !P.rights().signed) { if (was === 'door') now = was; else Server.me().then((p) => { if (live && mine === turn && now === 'lost' && !p) { now = 'door'; show(); } }).catch(() => {}); }
    dress(); if (now === 'empty') seen = true;
    if (playable() && !settled) { settled = P.settle(); if (!settled) soon = setTimeout(follow, 50); else { seen = true; if (P.talking() && !comments()) talk(false); } } else if (playable()) P.named();
    if (settled && talks && !P.talking() && !asked) { asked = true; setTimeout(() => live && talks && P.talk(true), 300); } // the engine takes who may only look out of the comments when a page arrives
    if (was !== now) show();
  }
  const show = () => { dress(); panel.now(); bar.now(); list.now(); Pins.redraw(); };
  /** It takes long. The server is asked whether it is there at all. */
  async function late() {
    const mine = turn; let away = false; try { await Server.call('get-profile'); } catch (e) { away = Server.passing(e); }
    if (!live || mine !== turn || now !== 'loading' || !slow) return; trouble = away ? 'away' : 'slow'; show(); if (!away) slow = setTimeout(() => { if (live && now === 'loading') { trouble = 'stuck'; show(); } }, STUCK - LATE);
  }

  // ---- What can be done -----------------------------------------------------------------------------------------------------------
  const talk = (yes) => { if (yes && !comments()) return; talks = yes; P.talk(yes); };
  function toggle() { if (P.isFull()) return; side = !side; try { localStorage.setItem(KEY, side ? 'yes' : 'no'); } catch { /* private window */ } show(); dispatchEvent(new Event('resize')); }
  const full = () => P.full(!P.isFull()), sizes = () => { const how = P.zoomType(); how === 'fit' ? P.fill() : how === 'fill' ? P.zoomTo(1) : P.fit(); };
  const zoomMenu = (n) => Kit.menu(n, [{ label: 'Fit', checked: P.zoomType() === 'fit', run: P.fit }, { label: 'Fill', checked: P.zoomType() === 'fill', run: P.fill }, { label: '100%', key: 'shift+0', checked: !P.zoomType() && P.zoom() === 1, run: () => P.zoomTo(1) }, '-', { label: 'Zoom in', note: '+', run: P.zoomIn }, { label: 'Zoom out', note: '−', run: P.zoomOut }], { width: 176, right: true });
  const pageMenu = (n) => Kit.menu(n, P.pages().map((p) => ({ label: p.name, checked: p.current, run: () => P.openPage(p.id) })), { width: 208 }), flowMenu = (n) => Kit.menu(n, P.flows().map((f) => ({ label: f.name, checked: f.id === P.flow()?.id, run: () => P.startFlow(f.id) })), { width: 208, right: true });

  // ---- The bar ------------------------------------------------------------------------------------------------------------------------
  const chooser = (title, label, open, o = {}) => h('button', { type: 'button', key: title, class: cls('chooser', o.class), 'aria-haspopup': 'menu', 'aria-label': `${title}: ${label}`, 'data-tip': title, disabled: !!o.off, onclick: (e) => open(e.currentTarget) }, h('span', { class: 'cut' }, label), icon('chevron-down', 12));
  const bar = Kit.panel({ name: 'show-bar', on: 'viewer stage place lost team', view: () => {
    if (wall()) return null; const f = P.file(), pages = P.pages(), page = pages.find((p) => p.current), all = P.screens(), i = P.index(), on = playable(), r = P.rights(), flows = on ? P.flows() : [], home = r.link || !f.team;
    return [
      h('div', { key: 'from', class: 'from' }, iconButton('arrow-left', home ? 'Go to Home' : 'Back to the file', P.back), !P.isFull() && iconButton('sidebar', 'Screens', toggle, { on: side, key: 'mod+\\', off: now === 'empty' }), f.name && h('b', { key: 'name', class: 'cut', 'data-tip': f.projectName ? `${f.projectName} / ${f.name}` : null }, f.name),
        page && (pages.length > 1 ? chooser('Page', page.name, pageMenu, { class: 'soft' }) : h('span', { key: 'page', class: 'soft cut one' }, page.name))),
      h('div', { key: 'steps', class: 'steps-of' }, on && [iconButton('chevron-left', 'Previous screen', P.prev, { off: i < 1, key: '←' }), h('span', { key: 'count', class: 'count', role: 'status' }, `${i + 1} of ${all.length}`), iconButton('chevron-right', 'Next screen', P.next, { off: i > all.length - 2, key: '→' }), iconButton('undo', 'Start again', P.again, { key: 'r' })]),
      h('div', { key: 'does', class: 'does-of' }, on && [flows.length > 1 && chooser('Flow', P.flow()?.name ?? 'Flows', flowMenu), iconButton('cursor', P.lit() ? 'Hide links' : 'Show links', () => P.light(!P.lit()), { on: P.lit() }), comments() && iconButton('comment', 'Comments', () => talk(!P.talking()), { on: P.talking(), key: 'c' }), chooser('Zoom', Math.round(P.zoom() * 100) + '%', zoomMenu, { class: 'zoom' }), iconButton('maximize', P.isFull() ? 'Leave full screen' : 'Full screen', full, { on: P.isFull(), key: 'f' })],
        typeof Share.open === 'function' && !CONFIG.offline && r.team && button('Share', (n) => Share.open(n), { kind: 'primary' })),
    ];
  } });

  // ---- The screens -----------------------------------------------------------------------------------------------------------------------
  // Every picture has a shadow root of its own: the styles of our panels do not reach it, and the names inside one drawing do not meet those of another. Only those in view are there.
  const near = new Set(), sight = new IntersectionObserver((all) => { for (const { target: n, isIntersecting: yes } of all) { yes ? near.add(n) : near.delete(n); n.paint(); } }, { rootMargin: '240px 0px' }), WIDE = 208, HIGH = 120;
  function shot(node) {
    const root = node.attachShadow({ mode: 'open' }); let from = null;
    node.paint = () => {
      if (!near.has(node)) { if (from) { from = null; root.replaceChildren(); } return; } const svg = playable() ? P.picture(node.data.i) : null; if (!svg || svg === from) return; from = svg;
      const copy = svg.cloneNode(true), box = svg.viewBox?.baseVal, w = box?.width || node.data.w, high = box?.height || node.data.h, wide = Math.max(w * Math.min((WIDE - 16) / w, (HIGH - 16) / high), Math.min(72, w)), tall = (wide * high) / w; // a phone would be too narrow to see anything: it is cut off at the bottom
      for (const [k, v] of [['width', wide], ['height', tall]]) copy.setAttribute(k, v); copy.setAttribute('aria-hidden', 'true'); copy.style.cssText = `display:block;width:${wide}px;height:${tall}px;margin:${tall > HIGH - 16 ? 10 : (HIGH - tall) / 2}px auto 0`; root.replaceChildren(copy);
    };
    node.sync = (d) => { node.data = d; node.paint(); }; sight.observe(node);
  }
  /** How many open comments there are on every screen, while comments are on. */
  function counts() { const all = new Map(); if (!P.talking() || !playable()) return all; const page = P.pages().find((p) => p.current)?.id; for (const t of Engine.talk.threads()) if (t.page === page && !t.resolved) { const i = P.screenOf(t); if (i != null) all.set(i, (all.get(i) ?? 0) + 1); } return all; }
  let shown = -1; const list = Kit.panel({ name: 'show-list', on: 'viewer place talk', view: () => {
    if (!opened()) return (shown = -1, null); const at = P.index(), said = counts(); if (at !== shown) { shown = at; requestAnimationFrame(() => list.node.querySelector('.screen-of.on')?.scrollIntoView({ block: 'nearest' })); }
    return h('nav', { key: 'all', class: 'scroll grow', 'aria-label': 'Screens' }, P.screens().map((f, i) => { const n = said.get(i); return h('button', { key: f.id, type: 'button', class: cls('screen-of', i === at && 'on'), 'aria-current': i === at ? 'true' : null, 'aria-label': `${i + 1}, ${f.name}${n ? `, ${n} ${n === 1 ? 'comment' : 'comments'}` : ''}`, onclick: () => playable() && P.goTo(i) },
      h('span', { key: 'shot', class: 'shot', use: shot, data: { i, w: f.w, h: f.h } }), h('span', { key: 'says', class: 'says' }, h('span', { class: 'soft' }, String(i + 1)), h('span', { class: 'cut grow' }, f.name), n && h('span', { class: 'soft said-of' }, icon('comment', 12), String(n)))); }));
  } });

  // ---- When there is nothing to play --------------------------------------------------------------------------------------------------------
  const HOME = () => button('Go to Home', () => P.leave(() => Route.go('recents'))), AGAIN = () => button('Try again', () => location.reload(), { kind: 'primary' });
  /** A page of its own, without the bar; null when the bar stays. */
  function wall() {
    if (now === 'door') return ['user', 'Sign in first', 'This presentation is only for people with an account on this server.', [() => button('Sign in', () => P.leave(() => Route.go('login')), { kind: 'primary' })]];
    if (now === 'lost') return ['eye-off', 'This presentation cannot be opened', 'It was deleted, its link was taken back, or you are not in its team. Whoever gave it to you can invite you.', [HOME]];
    if (now === 'failed') return ['play', 'The presentation stopped', 'Something went wrong while showing it. Try again.', [HOME, AGAIN]];
    if (now === 'broken' || (now === 'loading' && trouble === 'away')) return ['server', 'The server did not answer', 'Check your connection, then try again.', [HOME, AGAIN]]; if (now === 'loading' && trouble === 'stuck') return ['clock', 'This takes longer than usual', 'It may still arrive. You can also try again.', [HOME, AGAIN]]; return null;
  }
  const words = ([name, title, body, does]) => Home.words(name, title, body, does.map((b) => b()));
  /** While a file opens the mark moves, as everywhere; another page of the same file only gets a small ring, and only when it takes a moment. */
  let play = null; function waits(node) {
    const canvas = document.createElement('canvas'), said = document.createElement('div'), ring = document.createElement('i'); canvas.setAttribute('aria-hidden', 'true'); said.className = 'opening-of'; said.setAttribute('role', 'status'); ring.className = 'turn'; node.append(canvas, said, ring);
    node.sync = ({ first, long }) => { Kit.draw(said, first ? [h('b', { key: 'what' }, 'Opening the presentation'), long && h('p', { key: 'why' }, 'This is a large file. It takes a little longer.')] : []); if (first && !play) play = Stage.play(canvas, { scene: 'loader', stage: 'ink', view: 62, y: 0.42 }); };
  }
  const calm = () => { play?.stop(); play = null; };
  const panel = Kit.panel({ name: 'present', on: 'viewer place lost', view: () => {
    const all = wall(), wait = now === 'loading' && !all; if (!wait || seen) calm();
    return [Kit.hold(bar), Kit.hold(list), all && h('div', { key: 'wall', class: 'show-page whole' }, words(all)), now === 'empty' && h('div', { key: 'empty', class: 'show-page' }, words(['frame', 'Nothing to show on this page', P.pages().length > 1 ? 'Only frames are shown here. Choose another page above, or draw a frame on this one.' : 'Only frames with “Show in presentation” are shown. Draw one in the file, or turn it on in Design.', [() => button('Back to the file', P.back, { kind: 'primary' })]])),
      wait && h('div', { key: seen ? 'later' : 'first', class: cls('show-wait', seen && 'later'), use: waits, data: { first: !seen, long: trouble === 'slow' } })];
  } });

  // ---- Comments: what the pins of comments.js stand on -------------------------------------------------------------------------------------------
  let stood = ''; const current = () => P.pages().find((p) => p.current)?.id;
  const surface = {
    visible: () => playable() && P.talking() && comments(), writes: () => P.talking() && comments(), off: () => talk(false), page: current, view: () => P.view(), shows: (t, page) => !!t && t.page === page && P.screenOf(t) === P.index(), among: (t) => P.screenOf(t) != null,
    asked: () => P.asked(), start: (p, said, who) => Engine.talk.start(p, said, who, { page: current(), frame: P.screens()[P.index()]?.id }), hear: P.hear, tool: 'place', place: 'file viewer place',
    go: async (id) => { const t = Engine.talk.thread(id), i = t && P.screenOf(t); return i != null && (i === P.index() || P.goTo(i)); }, moved: () => { const was = stood; stood = `${current()} ${P.index()}`; return was !== stood; },
    wheel: (e) => { if (e.ctrlKey || e.metaKey) return e.deltaY < 0 ? P.zoomIn() : P.zoomOut(); document.getElementById('viewer-section')?.scrollBy(e.shiftKey ? e.deltaY : e.deltaX, e.shiftKey ? 0 : e.deltaY); },
    beside: (e) => { const path = e.composedPath(), on = (name) => path.some((n) => n.classList?.contains(name)); return path.some((n) => n.id === 'viewer-section') && !on('main_ui_viewer_comments__comments-section'); }, // a click on the screen itself is told by the engine
  };

  // ---- In full screen the bar goes away when the pointer rests ------------------------------------------------------------------------------------------
  function wake() { clearTimeout(rest); if (idle) { idle = false; dress(); } if (live && P.isFull()) rest = setTimeout(sleep, 3000); }
  function sleep() { if (!live || !P.isFull()) return; if (Kit.busy() || Pins.open || bar.node.matches(':hover') || bar.node.contains(Shell.root.activeElement)) return wake(); idle = true; dress(); }
  const pointed = (e) => { if (e.clientX === px && e.clientY === py) return; px = e.clientX; py = e.clientY; wake(); }; // a page that is drawn anew says that the pointer moved, although it did not
  function turned() { show(); wake(); dispatchEvent(new Event('resize')); }

  // ---- Keys -------------------------------------------------------------------------------------------------------------------------------------------------
  const KEYS = {
    ArrowRight: P.next, ArrowDown: P.next, PageDown: P.next, ArrowLeft: P.prev, ArrowUp: P.prev, PageUp: P.prev, Home: P.first, End: P.last, ' ': (e) => (e.shiftKey ? P.prev() : P.next()), Enter: (e) => (e.shiftKey ? P.prev() : P.next()),
    r: P.again, f: full, z: sizes, c: () => talk(!P.talking()), '+': P.zoomIn, '=': P.zoomIn, '-': P.zoomOut, _: P.zoomOut,
  };
  /** True when the key is dealt with. The engine has keys of its own here that lead to pages of its own, so nearly all of them are. */
  function key(e) {
    const mod = e.ctrlKey || e.metaKey, k = e.key.length === 1 ? e.key.toLowerCase() : e.key, focus = Shell.root.activeElement?.tagName === 'BUTTON';
    if (k === 'Escape') { if (Pins.escape()) return true; if (P.isFull()) { P.full(false); return true; } return false; } if (/^(F\d+|Tab|Shift|Control|Alt|Meta)$/.test(e.key)) return false;
    if (mod) { if (e.altKey) return false; if (k === '\\') toggle(); else if (['+', '=', '-', '_'].includes(k)) { if (playable()) KEYS[k](e); } else if (k === '0') P.zoomTo(1); else return k === 'a'; return true; }
    if (e.altKey) return k === 'm' || k === 'Enter'; if (focus && (k === ' ' || k === 'Enter')) return false; // it presses the button
    const does = e.shiftKey && e.code === 'Digit0' ? () => P.zoomTo(1) : e.shiftKey && /^[a-z]$/.test(k) ? null : KEYS[k]; if (does && playable()) does(e); return !!does || k.length === 1;
  }
  panel.node.addEventListener('keydown', (e) => { if (e.key === 'Enter' || e.key === ' ') e.stopPropagation(); }); // and it does not reach the engine, which would go to the next screen

  // ---- Coming and going ----------------------------------------------------------------------------------------------------------------------------------------------
  Engine.on('saving', () => Kit.toast('Saving your last changes…'));
  Engine.on('unsaved', async (go) => { if (await Kit.ask({ title: 'Present without the last changes?', body: 'They did not reach the server yet, so the presentation does not have them, and they may be lost.', yes: 'Present anyway', danger: true })) go(); });
  function start() {
    if (live) return; live = true; turn++; now = 'loading'; settled = seen = idle = mended = false; trouble = null; stood = ''; talks = P.talking(); Pins.over(surface); Pins.start();
    offs = [Engine.on('viewer place lost stage', follow), Engine.on('pictures', () => { for (const n of near) n.paint(); })]; document.addEventListener('fullscreenchange', turned); addEventListener('resize', fitSoon); addEventListener('pointermove', pointed, true);
    bar.start(); list.start(); panel.start(); follow(); wake(); requestAnimationFrame(() => Shell.shown());
  }
  function stop() {
    if (!live) return; live = false; for (const off of offs) off(); offs = []; for (const t of [slow, soon, rest]) clearTimeout(t); slow = 0; idle = false; document.removeEventListener('fullscreenchange', turned); removeEventListener('resize', fitSoon); removeEventListener('pointermove', pointed, true);
    bar.stop(); list.stop(); panel.stop(); calm(); Kit.draw(list.node, null); near.clear(); Pins.over(null); if (P.isFull()) P.full(false); dress(); document.title = NAME; P.left();
  }

  const V = '.main_ui_viewer', S = 'html.nx-show';
  const PAGE = `
    ${S} body { background: #26262B !important; }
    ${S} #viewer-layout { position: fixed !important; inset: 40px 0 0 0 !important; block-size: auto !important; display: block !important; }
    ${S}.nx-screens #viewer-layout { inset: 40px 0 0 240px !important; }
    ${S}.nx-full #viewer-layout { inset: 0 !important; }
    ${S} ${V}__viewer-content { position: absolute !important; inset: 0 !important; block-size: auto !important; display: block !important; transform: none !important; background-color: #26262B !important; }
    ${S} #viewer-section { position: absolute !important; inset: 0 !important; block-size: auto !important; }
    ${S} :is(${V}_header__viewer-header, ${V}_thumbnails__viewer-thumbnails, ${V}__thumbnails-close, ${V}__viewer-go-prev, ${V}__viewer-go-next, ${V}__viewer-bottom, ${V}_comments__comments-sidebar, ${V}_comments__threads, ${V}__empty-state, .main_ui_ds_product_loader__wrapper) { display: none !important; }
    ${S}.nx-lost #app { visibility: hidden !important; }
    ${S}.nx-idle, ${S}.nx-idle * { cursor: none !important; }`;
  return { ...panel, start, stop, key, PAGE };
})();
