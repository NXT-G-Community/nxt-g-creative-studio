// Decides what this window shows: Home, the sign-in page, a file with our panels, or a presentation. If this is not the Penpot we know, nothing of ours is shown and Penpot is left as it is. The page itself is not
// changed: one element is added to the body, and one stylesheet.
const Shell = (() => {
  const PARTS = { waiting: Waiting, rulers: Rulers, handles: Handles, pins: Pins, bar: Tabs, left: Left, right: Right, tools: Tools, side: Home.side, board: Home.board, login: Login, present: Present, notices: Notices.view };
  // 'ours' (our panels), 'closed' (only the canvas and the bars), 'opening' (a file is on its way), 'home', 'login', 'show' (a presentation), 'off'
  const SHOWS = { ours: 'waiting rulers handles pins bar left right tools notices', closed: 'waiting rulers handles pins bar left right tools notices', opening: 'waiting bar notices', home: 'bar side board', login: 'login', show: 'present', off: '' }, EDITOR = ['ours', 'closed'];
  const host = document.createElement('div'), root = host.attachShadow({ mode: 'open' }), ui = document.createElement('div');
  let mode = 'off', editor = 'ours', refused = false, due = 0, guessed = null; // editor: how the last file was shown; refused: this is not the engine we know
  const page = new CSSStyleSheet(), html = document.documentElement, W = '.main_ui_workspace__workspace';
  // The engine's own comments (#comments) are hidden, not taken away: that part of it hears the clicks on the canvas and says
  // where a new comment goes, which is how Pins knows (Engine.talk.asked). Hidden, its field cannot take the keyboard either.
  // The canvas keeps its size while Home, a presentation or a file on its way is in front of it: the engine would hold the middle of the
  // drawing while the size changes, note that place, and open the file there next time, with everything moved.
  page.replaceSync(`
    html.nx-sized ${W}-content { position: fixed !important; inset: 40px 240px 0 240px !important; width: auto !important; height: auto !important; z-index: 0 !important; }
    html.nx-sized.nx-closed ${W}-content { inset: 40px 0 0 0 !important; }
    html.nx-ours ${W}-loader { visibility: hidden !important; }
    html.nx-ours [data-testid="context-menu"], html.nx-ours [class*="main_ui_workspace_context_menu"] { display: none !important; }
    html.nx-ours #comments { display: none !important; }
    html.nx-ours [class*="grid_layout_editor__grid-actions"] { display: none !important; }
    html.nx-wait ${W} > :not(${W}-content):not(${W}-loader), html.nx-wait [class*="main_ui_workspace_top_toolbar"], html.nx-wait [class*="main_ui_workspace_sidebar"], html.nx-wait [class*="main_ui_workspace_left_header"], html.nx-wait [class*="main_ui_workspace_right_header"] { visibility: hidden !important; }
    html.nx-cover :is(#app, #modal, [id^="portal-container"]) { visibility: hidden !important; }
    ${Present.PAGE}
    ${Notices.PAGE}`);

  /** Until the engine has read the profile, the theme of last time. The sign-in page is light the first time. */
  const theme = () => { const t = Route.kind() === 'login' ? null : Engine.theme(); if (t) { if (t !== guessed) guess(t); return t; } if (guessed == null) try { guessed = localStorage.getItem('nx-theme') ?? ''; } catch { guessed = ''; } return guessed || (Route.kind() === 'login' ? 'light' : 'dark'); };
  function guess(t) { guessed = t === 'system' ? (matchMedia('(prefers-color-scheme: dark)').matches ? 'dark' : 'light') : t === 'light' ? 'light' : 'dark'; try { localStorage.setItem('nx-theme', guessed); } catch { /* private window */ } ui.classList.toggle('light', theme() === 'light'); }

  /** Changes what the window shows. For a file: 'ours' or 'closed'. */
  function show(next) {
    if (next !== mode) {
      const was = mode; mode = next; if (EDITOR.includes(mode)) { if (editor !== mode) Engine.shiftViews(mode === 'closed' ? -240 : 240); editor = mode; } const ours = ['ours', 'closed', 'opening'].includes(mode);
      for (const [name, on] of Object.entries({ 'nx-ours': ours, 'nx-sized': mode !== 'off', 'nx-closed': editor === 'closed', 'nx-cover': mode === 'home' || mode === 'login', 'nx-show': mode === 'show', 'nx-wait': mode === 'opening' })) html.classList.toggle(name, on);
      ui.dataset.mode = mode; ui.classList.toggle('closed', mode === 'closed'); host.style.display = mode === 'off' ? 'none' : ''; Kit.close(); Kit.float?.close();
      const now = SHOWS[mode].split(' '), before = SHOWS[was].split(' '); for (const [name, part] of Object.entries(PARTS)) if (!now.includes(name)) part.stop(); else if (!before.includes(name)) part.start(); Waiting.look();
      if (EDITOR.includes(mode)) dispatchEvent(new Event('resize')); // the canvas measures itself again
    }
    if (EDITOR.includes(mode)) Engine.hidePanels(); // it forgets this with every file
  }
  /** After every change of place, file or panels. */
  function look() {
    clearTimeout(due); const kind = refused ? '' : Route.kind(); ui.classList.toggle('light', theme() === 'light');
    if (kind === 'editor') { const there = Engine.hasPanels() && !!Tabs.here(); show(there ? editor : 'opening'); if (!there) due = setTimeout(look, 80); return; }
    show(kind || 'off'); if (kind === 'home') Home.arrive(); Tabs.redraw();
  }
  /** The loader waits for this: something of ours can be seen. */
  const shown = () => html.classList.add('nx-shown');
  /** For mcp-canvas-bridge.js, which tells Claude what the user can click. */
  const tellBridge = () => { const c = Engine.claude(); host.dataset.claude = !Engine.loaded() ? '' : Engine.ready() && !Engine.canEdit() ? 'view' : !c ? 'off' : c.key ? c.state : 'no-key'; };
  const closed = () => mode === 'closed', toggle = () => show(mode === 'closed' ? 'ours' : 'closed');

  function listen() {
    // Typing in our fields and menus must not reach the shortcuts of the canvas. The release of a key may.
    const ours = (e) => Kit.busy() || Kit.isField(e.composedPath()[0]);
    let escape = false; const took = (e) => { if (e.key === 'Escape') escape = true; }; // the engine leaves a text when Escape is released, also when it was pressed to close something of ours
    document.addEventListener('keyup', (e) => { if (e.key === 'Escape' && escape) { escape = false; e.stopImmediatePropagation(); } }, true);
    // Space and the middle button move the canvas, also where a guide or the line of a gradient lies over it.
    const pans = (yes) => ui.classList.toggle('pans', yes); document.addEventListener('keydown', (e) => { if (e.key === ' ' && !ours(e)) pans(true); }, true); document.addEventListener('keyup', (e) => { if (e.key === ' ') pans(false); }, true); addEventListener('blur', () => pans(false));
    root.addEventListener('pointerdown', (e) => { if (e.button !== 1 || !e.target.closest?.('.rulers, .handles')) return; pans(true); addEventListener('pointerup', () => pans(false), { once: true, capture: true }); Engine.talk.press(e); }, true);
    for (const t of ['keydown', 'keypress', 'copy', 'cut', 'paste', 'beforeinput', 'input']) host.addEventListener(t, (e) => { if (ours(e)) e.stopPropagation(); });
    for (const t of ['wheel', 'contextmenu', 'pointerdown', 'mousedown', 'click', 'dblclick']) host.addEventListener(t, (e) => { e.stopPropagation(); if (t === 'contextmenu' && !Kit.isField(e.composedPath()[0])) e.preventDefault(); });
    root.addEventListener('mousedown', (e) => { if (!Kit.isField(e.composedPath()[0])) e.preventDefault(); }); // a button does not take the keyboard away from the canvas
    host.addEventListener('wheel', (e) => { if (e.ctrlKey) e.preventDefault(); }, { passive: false });
    document.addEventListener('keydown', (e) => {
      if (mode !== 'off' && ours(e) && e.composedPath().includes(host)) took(e); else if (mode !== 'off' && Kit.busy()) return e.stopImmediatePropagation();
      if (mode === 'off' || mode === 'login' || mode === 'opening' || Kit.isField(e.composedPath()[0]) || Kit.busy() || (mode !== 'home' && document.querySelector('#portal-container-modal > *, #modal > *'))) return;
      const t = document.activeElement; if (mode !== 'home' && t && t !== document.body && (Kit.isField(t) || t.isContentEditable)) return; // someone writes in a text layer or in one of Penpot's fields
      const button = e.key === 'Enter' && root.activeElement?.tagName === 'BUTTON'; if (button && !EDITOR.includes(mode)) return; // it was reached with the Tab key
      if ((EDITOR.includes(mode) ? Tools : mode === 'show' ? Present : Home).key(e)) { took(e); e.preventDefault(); e.stopImmediatePropagation(); }
    }, true);
  }
  const body = () => new Promise((done) => { const o = new MutationObserver(() => document.body && (o.disconnect(), done())); document.body ? done() : o.observe(html, { childList: true }); });

  async function start() {
    if (window !== window.top) return; document.adoptedStyleSheets = [...document.adoptedStyleSheets, page]; const css = new CSSStyleSheet(); css.replaceSync(CSS_OF_STUDIO); root.adoptedStyleSheets = [css];
    host.id = 'nx-studio'; host.dataset.keepEditingOnBlur = ''; host.dataset.dontClearPath = ''; host.style.cssText = 'all:initial;position:fixed;inset:0;z-index:1;pointer-events:none;display:none';
    ui.className = 'ui';
    for (const [name, part] of Object.entries(PARTS)) { part.node.classList.add(name); ui.append(part.node); } root.append(ui); Kit.attach(ui);
    await body(); document.body.append(host); listen(); Route.on(look); new MutationObserver(look).observe(document.body, { attributes: true, attributeFilter: ['class'] }); look();
    while (document.readyState === 'loading') await new Promise((r) => setTimeout(r, 20)); if (!document.getElementById('app')) { refused = true; look(); return Route.leave(); } // the sign-in page of a gate, or an error page of the server
    let late = false; const away = () => { late = true; Kit.toast('The editor did not load yet. Check your connection.', { bad: true, stay: true, action: { label: 'Load again', run: () => location.reload() } }); };
    Notices.start(); const answer = await Engine.start(away); if (!answer.ok) { console.warn('[Studio]', answer.why); if (answer.away) return away(); refused = true; look(); return Route.refuse(); }
    if (late) Kit.toast('The editor is ready'); Engine.on('file page panels team', look); Engine.on('claude rights file page', tellBridge); tellBridge(); Engine.on('error', () => Kit.toast('That did not work. Nothing was changed.', { bad: true })); look(); if (mode === 'home') Thumbs.start();
  }
  return { start, show, toggle, closed, shown, guess, light: () => ui.classList.contains('light'), root, get mode() { return mode; }, get ui() { return ui; } };
})();
