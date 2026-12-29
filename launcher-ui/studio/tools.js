// The toolbar at the bottom, every menu that is not a field, and all shortcuts of our own. What is not listed in KEYS
// goes on to the engine, whose own shortcuts (copy, undo, group, arrows and so on) keep working.
const Tools = (() => {
  const { icon, cls } = Kit, act = (name) => () => Engine.act(name), SCALE = 'scale-text';
  /** Scale is no tool of the engine but a way of resizing. It ends when another tool, or Scale again, is chosen. */
  const use = (tool) => () => { Engine.setOption(SCALE, tool === 'scale' && !Engine.option(SCALE)); Engine.useTool(tool === 'scale' ? 'move' : tool); };

  // ---- The toolbar -------------------------------------------------------------------------------------------------
  const TOOL = { move: ['cursor', 'Move', 'v'], scale: ['scale', 'Scale', 'k'], frame: ['frame', 'Frame', 'f'], rect: ['rectangle', 'Rectangle', 'r'], line: ['line', 'Line', 'l'], arrow: ['arrow', 'Arrow', 'shift+l'], ellipse: ['ellipse', 'Ellipse', 'o'], pen: ['pen', 'Pen', 'p'], pencil: ['pencil', 'Pencil', 'shift+p'], text: ['text', 'Text', 't'], comment: ['comment', 'Comment', 'c'] };
  const SHAPES = ['rect', 'line', 'arrow', 'ellipse'], PENS = ['pen', 'pencil'], last = { shapes: 'rect', pens: 'pen' };
  const toolItem = (id) => ({ label: TOOL[id][1], icon: TOOL[id][0], key: TOOL[id][2], run: use(id) });
  function button(id, now) {
    const [name, title, key] = TOOL[id], on = id === now;
    return h('button', { key: 'tool', type: 'button', class: cls('tool', on && 'on'), 'aria-label': title, 'aria-pressed': String(on), 'data-tip': title, 'data-key': Kit.keyName(key), onclick: () => { Kit.close(); use(id)(); } }, icon(name, 18));
  }
  const single = (id, now) => h('div', { key: id }, button(id, now));
  /** A tool with others behind it. The one that was used last stays on the toolbar. */
  function several(kind, ids, title, now, more) {
    if (ids.includes(now)) last[kind] = now;
    return h('div', { key: kind }, button(last[kind], now), h('button', { key: 'more', type: 'button', class: 'more', 'aria-label': title, 'aria-haspopup': 'menu', 'data-tip': title, onclick: (e) => Kit.menu(e.currentTarget.parentNode, [...ids.map(toolItem), ...(more?.() ?? [])], { gap: 16 }) }, icon('chevron-down', 12)));
  }
  const STATE = { connected: 'Claude is connected', connecting: 'Claude is connecting…' }, said = (c) => (c.key ? STATE[c.state] ?? 'Claude is not connected' : 'Claude needs a key first');
  /** What the Claude button and the main menu say about Claude, and what can be done about it. */
  function claudeItems() {
    const c = Engine.claude(), on = c.state in STATE;
    return [{ label: said(c), off: true }, !c.key && { label: 'Make a key', run: () => Tabs.visit('access') }, '-', c.key && { label: !on ? 'Connect' : c.state === 'connecting' ? 'Stop connecting' : 'Disconnect', run: () => Engine.connectClaude(!on) }];
  }
  const panel = Kit.panel({
    name: 'tools', on: 'tool panels rights team claude', view: () => {
      const tool = Engine.tool(), now = tool === 'move' && Engine.option(SCALE) ? 'scale' : tool, edit = Engine.canEdit(), c = edit && Engine.claude();
      return [h('div', { key: 'move' }, button(now === 'scale' ? now : 'move', now)), edit && [single('frame', now), several('shapes', SHAPES, 'More shapes', now, () => [Engine.can('placeImages') && '-', image()]), several('pens', PENS, 'More drawing tools', now), single('text', now)], single('comment', now),
        c && [h('hr', { key: 'line' }), h('div', { key: 'claude' }, h('button', { type: 'button', class: 'tool', 'aria-label': said(c), 'aria-haspopup': 'menu', 'data-tip': said(c), onclick: (e) => Kit.menu(e.currentTarget, claudeItems(), { gap: 16, right: true }) }, icon('sparkle', 18), h('i', { class: cls('dot', c.key && c.state) })))]];
    },
  });
  panel.node.setAttribute('role', 'toolbar'); panel.node.setAttribute('aria-label', 'Tools');

  // ---- What the menus are made of ----------------------------------------------------------------------------------
  let chooser = null; // kept here: a file window without an owner can be cleaned up before it answers
  function placeImage() {
    chooser = Object.assign(document.createElement('input'), { type: 'file', multiple: true, accept: 'image/png,image/jpeg,image/webp,image/gif,image/svg+xml' });
    chooser.onchange = () => { if (chooser.files.length) Engine.placeImages(chooser.files); chooser = null; }; use('move')(); chooser.click();
  }
  const image = () => Engine.canEdit() && Engine.can('placeImages') && { label: 'Place image...', icon: 'image', key: 'mod+shift+k', run: placeImage };
  /** Only a page made here is opened; one that a colleague makes in the same moment is not. */
  function newPage() { const were = new Set(Engine.pages().map((p) => p.id)), stop = Engine.on('pages', () => { const made = Engine.pages().find((p) => !were.has(p.id)); if (made) { stop(); Engine.page.open(made.id); } }); setTimeout(stop, 5000); Engine.page.add(); }

  // The engine may read the clipboard only when the browser allows it; pressing the keys always works. The answer is
  // asked for when a menu opens, because the click itself has to be used at once.
  let refused = false;
  const askClipboard = () => { try { navigator.permissions.query({ name: 'clipboard-read' }).then((p) => { refused = p.state === 'denied'; }, () => {}); } catch { /* this browser cannot say */ } };
  const paste = () => (refused || !navigator.clipboard?.read ? Kit.toast(`Press ${Kit.keyName('mod+v')} to paste`) : Engine.act('paste'));

  const flip = (label, name, key) => ({ label, key, checked: Engine.option(name), run: () => Engine.setOption(name, !Engine.option(name)) });
  /** Every entry of our menus, as things are now. What this person may not do is false, and left out by the menu. */
  function entries() {
    askClipboard();
    const edit = Engine.canEdit(), ids = Engine.selection(), rows = ids.map(Engine.row).filter(Boolean), none = !rows.length, one = rows.length === 1 ? rows[0] : null, past = Engine.history(), closed = Shell.closed();
    const above = [...new Set(ids.flatMap((id) => Engine.parents(id)))].map(Engine.row).filter(Boolean), copied = above.some((r) => r.component === 'copy'), fixed = none || copied; // what sits inside an instance keeps its place
    const sets = rows.some((r) => r.variants), stiff = fixed || sets || above.some((r) => r.variants && rows.some((k) => k.parent === r.id)); // variants stay together
    let looks = 1000; const isMain = (r) => r?.component === 'main', holds = (r) => isMain(r) || (r?.kids > 0 && Engine.children(r.id).some((id) => looks-- > 0 && holds(Engine.row(id)))); // no component goes inside another; looking has an end in a file with 10,000 layers
    const all = (k) => rows.length > 0 && rows.every((r) => r[k]), loose = (r) => !r.head && !r.variants && ['group', 'bool', 'frame'].includes(r.type), grouped = rows.some((r) => loose(r) && r.type !== 'frame');
    const L = Engine.library, its = none ? null : L.about(ids), main = its?.kind === 'instance' && its.component; // what the chosen layers are to components
    const does = (label, name, key, off = none) => edit && { label, key, off, run: act(name) }, order = (label, name, key) => does(label, name, key, fixed);
    return {
      grouped, instance: rows.length > 0 && !copied && rows.every((r) => r.component === 'copy' && r.head),
      home: { label: 'Back to files', run: () => Tabs.home() }, newFile: { label: 'New file', key: 'mod+n', off: !edit, run: () => Tabs.create() }, newPage: edit && { label: 'New page', run: newPage }, image: image(),
      exports: { label: 'Export...', key: 'mod+shift+e', run: () => Export.open() }, download: { label: 'Download a copy...', run: () => Export.file() },
      undo: does('Undo', 'undo', 'mod+z', !past.undo), redo: does('Redo', 'redo', 'mod+shift+z', !past.redo), cut: edit && { label: 'Cut', key: 'mod+x', off: none, run: () => Grid.key('mod+x') || Engine.act('cut') }, copy: { label: 'Copy', key: 'mod+c', off: none, run: act('copy') }, paste: edit && { label: 'Paste', key: 'mod+v', run: paste },
      duplicate: does('Duplicate', 'duplicate', 'mod+d'), remove: edit && { label: 'Delete', key: 'del', off: none, danger: true, run: () => Grid.key('delete') || Engine.act('delete') }, all: { label: 'Select all', key: 'mod+a', run: act('selectAll') }, rename: edit && { label: 'Rename', key: 'mod+r', off: !one, run: () => Left.rename?.(one.id) }, find: { label: 'Find layers', key: 'mod+f', run: () => Left.find?.() },
      frame: does('Frame selection', 'frame', 'mod+alt+g', stiff), group: does('Group', 'group', 'mod+g', stiff), ungroup: does('Ungroup', 'ungroup', 'mod+shift+g', copied || !rows.some(loose)),
      mask: rows.some((r) => r.mask) ? does('Remove mask', 'unmask', 'mod+shift+m', copied) : does('Use as mask', 'mask', 'mod+m', stiff || (!!one && !grouped)),
      component: does('Create component', 'component', 'mod+alt+k', fixed || sets || above.some(isMain) || rows.some(holds)), detach: does('Detach instance', 'detach', 'mod+alt+b', copied || !rows.some((r) => r.component === 'copy' && r.head)),
      goMain: main && { label: 'Go to main component', off: !main.exists, run: () => Component.toMain(main) }, reset: edit && its?.kind === 'instance' && { label: 'Reset changes', off: !its.changed, run: () => L.reset(ids) }, push: edit && its?.push && { label: 'Push changes to main component', run: () => L.push(ids[0]) },
      combine: edit && its?.combine && { label: 'Combine as variants', run: () => L.combine(ids) }, addVariant: edit && one && (its?.kind === 'main' || its?.kind === 'set') && { label: 'Add variant', run: () => L.addVariant(ids[0]) },
      each: edit && !fixed && !sets && rows.length > 1 && rows.length < 200 && !above.some(isMain) && !rows.some(holds) && L.makeable(ids).length === ids.length && { label: 'Create multiple components', run: () => L.makeEach(ids) },
      layout: one?.layout ? edit && { label: one.layout === 'grid' ? 'Remove grid layout' : 'Remove auto layout', key: 'shift+a', off: copied, run: () => Engine.set(one.id, { layout: null }) } : does('Add auto layout', 'autoLayout', 'shift+a', fixed || sets),
      front: order('Bring to front', 'front', ']'), forward: order('Bring forward', 'forward', 'mod+]'), backward: order('Send backward', 'backward', 'mod+['), back: order('Send to back', 'back', '['),
      flipX: does('Flip horizontally', 'flipX', 'shift+h'), flipY: does('Flip vertically', 'flipY', 'shift+v'), hide: does(all('hidden') ? 'Show' : 'Hide', 'hide', 'mod+shift+h'), lock: does(all('locked') ? 'Unlock' : 'Lock', 'lock', 'mod+shift+l'),
      cover: edit && one?.type === 'frame' && Engine.can('cover') && { label: 'Use as file picture', key: 'shift+t', checked: one.cover || null, run: () => { Engine.cover(); Kit.toast(one.cover ? 'The file has its usual picture again' : 'This frame is the picture of the file now'); } },
      zoomIn: { label: 'Zoom in', note: '+', run: act('zoomIn') }, zoomOut: { label: 'Zoom out', note: '-', run: act('zoomOut') }, fit: { label: 'Zoom to fit', key: 'shift+1', run: act('zoomFit') }, near: { label: 'Zoom to selection', key: 'shift+2', off: none, run: act('zoomSelection') }, full: { label: 'Zoom to 100%', key: 'shift+0', run: act('zoom100') },
      libraries: { label: 'Libraries...', run: () => Libraries.open() }, versions: { label: 'Version history', run: () => Versions.open() }, comments: flip('Show comments', 'display-comments', 'shift+c'), rulers: { label: 'Rulers', key: 'shift+r', checked: Rulers.shown(), run: () => Rulers.toggle() },
      pixels: flip('Pixel grid', 'show-pixel-grid', "shift+'"), guides: flip('Layout guides', 'display-guides', 'shift+g'), snapPixels: flip('Snap to pixel grid', 'snap-pixel-grid', "mod+shift+'"), snapLayers: flip('Snap to layers', 'dynamic-alignment'), snapGuides: flip('Snap to layout guides', 'snap-guides'),
      hidePanels: { label: closed ? 'Show panels' : 'Hide panels', key: 'mod+\\', run: Shell.toggle }, theme: Engine.can('theme') && { label: Engine.theme() === 'light' ? 'Dark theme' : 'Light theme', key: 'alt+m', run: () => Engine.toggleTheme() },
      keys: { label: 'Keyboard shortcuts', key: '?', run: sheet }, search: { label: 'Actions...', key: 'mod+k', run: actions },
    };
  }

  // ---- The menus ---------------------------------------------------------------------------------------------------
  const parts = (e) => ({
    File: [e.newFile, e.newPage, '-', e.image, '-', e.exports, e.download, '-', e.libraries, e.versions],
    Edit: [e.undo, e.redo, '-', e.cut, e.copy, e.paste, e.duplicate, e.remove, '-', e.all, e.rename, e.find],
    View: [e.zoomIn, e.zoomOut, e.fit, e.near, e.full, '-', e.rulers, e.pixels, e.guides, e.comments, '-', e.snapPixels, e.snapLayers, e.snapGuides, '-', e.hidePanels, e.theme],
    Object: Engine.canEdit() && [e.frame, e.group, e.ungroup, e.mask, '-', e.component, e.each, e.combine, e.addVariant, e.goMain, e.reset, e.push, e.detach, '-', e.layout, '-', e.front, e.forward, e.backward, e.back, '-', e.flipX, e.flipY, '-', e.hide, e.lock, e.cover],
  });
  function mainMenu(node) {
    const e = entries(), subs = Object.entries(parts(e)).map(([label, items]) => items && { label, items });
    Kit.menu(node, [e.home, '-', e.search, '-', ...subs, Engine.canEdit() && Engine.claude() && { label: 'Claude', items: claudeItems() }, '-', e.keys], { width: 256 });
  }
  /** Everything there is to do, found by typing. */
  function actions() {
    const e = entries(), items = [...(Engine.canEdit() ? Object.keys(TOOL) : ['move', 'comment']).map(toolItem), ...Object.values(parts(e)).flatMap((p) => p || []), e.home, e.keys].filter((m) => m && m !== '-' && !m.off);
    Kit.menu({ x: (innerWidth - 320) / 2, y: 72 }, items, { width: 320, search: 'Search for an action' });
  }
  const KIND = { rect: 'rectangle', circle: 'ellipse', path: 'pen', bool: 'boolean', svg: 'image' }, look = (r) => (r.component === 'main' || r.variants ? 'component' : r.head ? 'instance' : r.mask ? 'mask' : r.picture ? 'image' : KIND[r.type] ?? r.type);
  /** For the chosen layers. `under`: the layers below the pointer, the topmost first; `closed` runs when it is gone. */
  function layerMenu(at, { under = [], closed } = {}) {
    const e = entries(), chosen = Engine.selection(), rows = under.map(Engine.row).filter(Boolean);
    Kit.menu(at, [
      rows.length > 1 && { label: 'Select layer', closed: () => Engine.highlight(null), items: rows.slice(0, 40).map((r) => ({ label: r.name, icon: look(r), checked: chosen.includes(r.id) || null, over: () => Engine.highlight(r.id), run: () => Engine.select([r.id]) })) }, '-',
      e.copy, e.paste, e.duplicate, '-', e.front, e.forward, e.backward, e.back, '-', e.group, e.grouped && e.ungroup, e.layout, e.mask, '-', !(e.combine || e.addVariant) && e.component, e.each, e.combine, e.addVariant, e.goMain, e.reset, e.push, e.instance && e.detach, '-', e.rename, e.hide, e.lock, e.cover, '-', e.remove,
    ], { width: 256, closed });
  }
  /** While a text is being edited the menu is about its letters, never about the layer. */
  function textMenu(at, chosen, closed) { const does = (label, name, key, off) => ({ label, key, off, run: () => Engine.textAct(name) }); Kit.menu(at, [does('Cut', 'cut', 'mod+x', !chosen), does('Copy', 'copy', 'mod+c', !chosen), does('Paste', 'paste', 'mod+v'), '-', does('Select all', 'all', 'mod+a')], { width: 200, closed }); }
  function canvasMenu(at, closed) { const e = entries(); Kit.menu(at, [e.paste, e.all, '-', e.fit, '-', Engine.canEdit() && Engine.guides.list().length > 0 && { label: 'Remove all guides', run: () => Engine.guides.clear() }, '-', e.hidePanels], { width: 256, closed }); }
  function zoomMenu(node) {
    const e = entries(), to = (n) => ({ label: `Zoom to ${n}%`, run: () => Engine.zoomTo(n / 100) });
    const field = () => Kit.text({ id: 'zoom', class: 'find', title: 'Zoom in percent', value: Math.round(Engine.zoom() * 100) + '%', focus: true, onset: (t) => { const n = Kit.sum(t.replace(/%/g, '')); if (n > 0) Engine.zoomTo(n / 100); }, onkey: (e) => { if (e.key === 'Enter') Kit.close(); } });
    Kit.menu(node, [e.zoomIn, e.zoomOut, e.fit, e.near, '-', to(50), e.full, to(200), '-', e.pixels, e.guides], { width: 256, right: true, top: field });
  }

  // A right click on the canvas is seen by the engine, which knows what is under it and chooses that layer. Its own menu
  // is hidden by the shell: ours opens in its place, and tells the engine when it is gone.
  let shown = null;
  function rightClick() {
    const m = Engine.menu(); if (!m) { if (shown) { shown = null; Kit.close(); } return; }
    const me = {}, closed = () => { if (shown === me) { shown = null; Engine.showMenu(false); } };
    if (m.kind === 'shape' && Engine.selection().length) { shown = me; layerMenu(m, { under: m.under, closed }); } else if (m.kind === 'text') { shown = me; textMenu(m, m.chosen, closed); } else if (m.kind === 'viewport' || m.kind === 'shape') { shown = me; canvasMenu(m, closed); } else { shown = me; if (!Grid.menu(m, closed)) closed(); } // a column, a row or cells of the grid that is being edited
  }

  // ---- Shortcuts ---------------------------------------------------------------------------------------------------
  const arrows = '← ↑ → ↓', SHEET = [
    ['Tools', [...Object.values(TOOL).map(([, label, key]) => [label, key]), ['Place image', 'mod+shift+k'], globalThis.EyeDropper && ['Pick a color', 'i'], ['Move around', '', 'Space + drag']].filter(Boolean)],
    ['Zoom', [['Zoom in, out', '', '+  -'], ['Zoom to fit', 'shift+1'], ['Zoom to selection', 'shift+2'], ['Zoom to 100%', 'shift+0']]],
    ['Edit', [['Undo', 'mod+z'], ['Redo', 'mod+shift+z'], ['Cut', 'mod+x'], ['Copy', 'mod+c'], ['Paste', 'mod+v'], ['Duplicate', 'mod+d'], ['Delete', 'del'], ['Select all', 'mod+a'], ['Next layer', '', 'Tab'], ['Go into a layer', 'enter'], ['Go to its parent', 'shift+enter'], ['Rename', 'mod+r'], ['Find layers', 'mod+f'], ['Actions', 'mod+k'], ['New file', 'mod+n'], ['Export', 'mod+shift+e']]],
    ['Arrange', [['Frame selection', 'mod+alt+g'], ['Group', 'mod+g'], ['Ungroup', 'mod+shift+g'], ['Create component', 'mod+alt+k'], ['Detach instance', 'mod+alt+b'], ['Auto layout', 'shift+a'], ['Use as mask', 'mod+m'], ['Bring to front', ']'], ['Bring forward', 'mod+]'], ['Send backward', 'mod+['], ['Send to back', '['], ['Flip', '', `${Kit.keyName('shift+h')}, V`], ['Hide or show', 'mod+shift+h'], ['Lock or unlock', 'mod+shift+l'], ['Use as file picture', 'shift+t'], ['Opacity', '', '1 to 9, 0'], ['Move by 1', '', arrows], ['Move by 10', '', `${Kit.keyName('shift')} ${arrows}`]]],
    ['Align', [['Left', 'alt+a'], ['Horizontal centers', 'alt+h'], ['Right', 'alt+d'], ['Top', 'alt+w'], ['Vertical centers', 'alt+v'], ['Bottom', 'alt+s']]],
    ['Window', [['Hide panels', 'mod+\\'], ['Layers', 'alt+1'], ['Assets', 'alt+2'], ['Tokens', 'alt+3'], ['Design', 'alt+8'], ['Prototype', 'alt+9'], ['Inspect', 'alt+0'], ['Rulers', 'shift+r'], ['Show comments', 'shift+c'], ['Pixel grid', "shift+'"], ['Layout guides', 'shift+g'], ['Light or dark theme', 'alt+m']]],
  ];
  let book = null;
  /** The list of shortcuts. It stays open while they are tried. */
  function sheet() {
    if (book) return book.close();
    const group = (i) => h('section', null, h('b', null, SHEET[i][0]), SHEET[i][1].map(([label, key, shown]) => h('p', null, h('span', null, label), h('kbd', null, shown ?? Kit.keyName(key)))));
    book = Kit.popover({ at: panel.node, title: 'Keyboard shortcuts', width: 760, view: () => h('div', { class: 'sheet' }, [[0, 1], [2], [3], [4, 5]].map((col) => h('div', null, col.map(group)))), closed: () => { book = null; } });
    const n = book.node; n.style.left = Math.max(8, (innerWidth - n.offsetWidth) / 2) + 'px'; n.style.top = Math.max(48, (innerHeight - n.offsetHeight) / 2) + 'px';
  }
  /** Typing 4 and 5 makes 45%, 0 is 100% and 00 is 0%. The digits of one number are one step of undo. */
  let typed = '', calm = 0, whose = '';
  const settle = () => { if (calm) { clearTimeout(calm); calm = 0; typed = ''; Engine.end(true); } };
  function opacity(digit) {
    const ids = Engine.selection().filter((id) => !Engine.row(id)?.locked); if (!ids.length || !Engine.canEdit()) return true;
    if (ids.join() !== whose) { settle(); whose = ids.join(); }
    if (calm) clearTimeout(calm); else Engine.begin(); calm = setTimeout(settle, 600); typed = typed.length > 1 ? digit : typed + digit; Engine.set(ids, { opacity: typed === '0' ? 1 : typed.length === 1 ? typed / 10 : typed / 100 }); return true;
  }
  /** Takes a colour from anywhere on the screen for the first fill. */
  async function pick() {
    const ids = Engine.selection().filter((id) => Engine.row(id).type !== 'group'); if (!ids.length) return; let color; try { color = (await new EyeDropper().open()).sRGBHex; } catch { return; } // closed without choosing
    Engine.together(() => { for (const id of ids) { const f = Engine.shape(id)?.fills; Engine.set(id, { fills: [{ type: 'solid', color, opacity: 1, library: null }, ...(Array.isArray(f) ? f.slice(1) : [])] }); } });
  }
  const layers = () => Left.show('file'), assets = () => Left.show('assets'), tokens = () => Left.show('tokens'), nothing = () => {}, rename = () => Left.rename?.(), press = (name) => () => { const m = entries()[name]; if (m && !m.off) m.run(); }, find = () => Left.find?.(), toggle = (name) => () => Engine.setOption(name, !Engine.option(name));

  // The keys of ours. `edits`: needs the right to edit. `always`: also while a path or a grid is being edited, when all
  // other keys belong to the engine. `again`: goes on while the key is held.
  const KEYS = {}, keys = (o, list) => { for (const [k, run] of Object.entries(list)) KEYS[k] = { ...o, run }; };
  keys({}, { v: use('move'), c: use('comment'), "shift+'": toggle('show-pixel-grid'), 'shift+g': toggle('display-guides'), 'shift+r': () => Rulers.toggle(), 'shift+c': toggle('display-comments'), 'mod+shift+c': toggle('display-comments'), "mod+shift+'": toggle('snap-pixel-grid'), 'shift+0': act('zoom100'), 'shift+1': act('zoomFit'), 'shift+2': act('zoomSelection') });
  keys({ edits: true }, { f: use('frame'), r: use('rect'), o: use('ellipse'), e: use('ellipse'), l: use('line'), 'shift+l': use('arrow'), p: use('pen'), 'shift+p': use('pencil'), t: use('text'), k: use('scale'), 'mod+shift+k': placeImage, 'shift+k': placeImage, 'alt+n': rename, 'mod+alt+k': press('component'), 'mod+alt+b': press('detach'), 'mod+shift+g': press('ungroup'), ']': press('front'), '[': press('back') });
  keys({ edits: true }, { i: globalThis.EyeDropper ? pick : nothing, 'shift+t': press('cover') });
  keys({}, { g: nothing, 'mod+alt+enter': nothing }); // the engine's own for I, and what it does after G or with these three, opens pages and windows of Penpot
  keys({ edits: true, again: true }, { 'mod+]': press('forward'), 'mod+[': press('backward') });
  keys({ always: true, again: true }, { 'mod+=': act('zoomIn'), 'mod+shift+=': act('zoomIn'), 'mod+-': act('zoomOut') }); // the browser would make our panels bigger
  keys({ always: true }, { 'mod+0': act('zoom100'), 'mod+shift+e': () => Export.open(), 'mod+\\': () => Shell.toggle(), 'mod+n': () => Engine.canEdit() && Tabs.create(), 'mod+w': () => Tabs.close(), 'mod+f': find, 'mod+h': find, 'mod+k': actions, 'mod+/': actions, 'mod+p': actions, '?': sheet, 'mod+shift+/': sheet,
    'mod+s': () => Kit.toast(Engine.saveState() === 'error' ? 'Not saved yet. Check your connection.' : 'Your work is saved as you go'), 'alt+1': layers, 'alt+l': layers, 'alt+2': assets, 'alt+i': assets, 'alt+3': tokens, 'alt+t': tokens, 'alt+8': () => Right.show('design'), 'alt+9': () => Right.show('prototype'), 'alt+0': () => Right.show('inspect') });
  keys({ always: true }, { '\\': nothing, 'mod+shift+\\': nothing, 'alt+p': nothing, 'mod+alt+p': nothing, 'mod+alt+h': nothing, 'mod+shift+r': nothing }); // the engine would open panels of its own, which are hidden
  const CODES = { BracketLeft: '[', BracketRight: ']', Backslash: '\\', IntlBackslash: '\\', Quote: "'", Slash: '/', Equal: '=', Minus: '-', NumpadAdd: '=', NumpadSubtract: '-' }, MAC = /Mac/.test(navigator.platform);
  /** 'mod+shift+k'. Letters are what is written on the key; signs and digits go by their place, which Shift does not change. */
  function named(e) {
    if (MAC ? e.ctrlKey : e.metaKey) return ''; if (e.key === '?' && !e.altKey && !(MAC ? e.metaKey : e.ctrlKey)) return '?';
    const digit = /^Digit(\d)$/.exec(e.code)?.[1] ?? /^\d$/.exec(e.key)?.[0], place = /^Key([A-Z])$/.exec(e.code)?.[1].toLowerCase(), sign = e.key.toLowerCase(), k = digit ?? CODES[e.code] ?? (/^[a-z]$/.test(sign) ? sign : place ?? sign);
    return [(MAC ? e.metaKey : e.ctrlKey) && 'mod', e.altKey && 'alt', e.shiftKey && 'shift', k].filter(Boolean).join('+');
  }
  /** Called for every key that is not typed into a field. True: it was ours, and the engine does not see it. */
  function key(e) {
    if (/^(Shift|Control|Alt|Meta|AltGraph|CapsLock)$/.test(e.key)) return false; const k = named(e), its = KEYS[k];
    if (Handles.key(k) || Rulers.key(k)) return true; // for a stop of a gradient or a guide that was touched last
    if (k === 'escape') { settle(); if (!Kit.float) return !Engine.editing() && (Pins.escape() || Versions.escape()); Kit.float.close(); return true; }
    const digit = /^\d$/.test(k); if (!digit) settle();
    if (Grid.key(k)) return true; if (Engine.editing()) { if (k === 'mod+r' || k === 'f') return true; if (!its?.always) return false; } // Ctrl+R would load the page again, and F would hide everything else
    if (digit) return e.repeat || opacity(k); if (k === 'mod+r') { rename(); return true; }
    if (!its || (Engine.tool() === 'pen' && /^[ckpv]$/.test(k))) return false; // the pen has a use of its own for these
    if ((!e.repeat || its.again) && (!its.edits || Engine.canEdit())) its.run(); return true;
  }

  let stop = null;
  return { ...panel, key, mainMenu, layerMenu, zoomMenu, start() { stop ??= Engine.on('menu', rightClick); panel.start(); }, stop() { stop?.(); stop = shown = null; settle(); panel.stop(); } };
})();
