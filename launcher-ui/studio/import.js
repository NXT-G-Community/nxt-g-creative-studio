// Bringing designs in. The person picks them in the system's own window; the app reads a .fig file, makes a Penpot file
// of it on this computer, and this page sends that to the server. The page never learns where a file is kept.
const Import = (() => {
  const app = () => (typeof globalThis.__TAURI_INTERNALS__?.invoke === 'function' ? globalThis.__TAURI_INTERNALS__ : null), invoke = (name, args) => app().invoke(name, args);
  const BITE = 4 * 1024 * 1024; // how much of a file the app hands over at once
  let list = [], to = null, box = null, working = false, fresh = 0; // to: the project that files picked now go to
  const draw = () => box?.redraw(), left = () => list.filter((f) => f.state === 'wait' || f.state === 'work').length;
  const WHY = [[/^offline$/, 'The server did not answer.'], [/^late$/, 'The server may still finish this file. Look in the project before you import it again.'], [/too-large|too-many|max-file-size|max-quote/, 'The file is too large for your server.'], [/invalid|inconsistent|manifest|mismatch|unexpected|unsupported-version|not-supported/, 'This is not a Penpot file, or it is damaged.']];
  /** What went wrong, in one sentence. The app writes `FIG_UNSUPPORTED: …`. */
  const why = (e) => (typeof e === 'string' ? (/^[A-Z_]+: (.+)$/s.exec(e)?.[1] ?? e).replace(/^./, (c) => c.toUpperCase()).slice(0, 160) : WHY.find(([of]) => of.test(e?.code ?? ''))?.[1] ?? (e?.status ? 'The server could not take this file.' : 'This file could not be read.'));

  /** A channel of the app without its library: messages arrive with a number and may overtake each other. */
  function hear(fn) { let next = 0; const id = app().transformCallback((m) => { if (m?.end) app().unregisterCallback?.(id); else if (m.index >= next) { next = m.index + 1; fn(m.message); } }); return `__CHANNEL__:${id}`; }
  async function pick() {
    try {
      if (app()) { const found = await invoke('pick_designs'); add(found.map((f) => ({ id: f.id, name: f.name, size: f.size, fig: f.kind === 'fig' }))); return; }
      const input = Object.assign(document.createElement('input'), { type: 'file', multiple: true, accept: '.penpot' }); input.onchange = () => add([...input.files].map((file) => ({ id: String(++fresh), name: file.name, size: file.size, file }))); input.click();
    } catch (e) { console.warn('[Studio]', e); Kit.toast(typeof e === 'string' ? why(e) + '.' : 'The files could not be opened.', { bad: true }); }
  }
  function add(files) { if (!files.length) return; list = [...list, ...files.map((f) => ({ ...f, to, state: 'wait', note: 'Waiting', share: null }))]; if (!box) show(); draw(); work(); }
  const step = (f, note, share = null) => { if (f.gone) throw new Error('stopped'); f.state = 'work'; f.note = note; f.share = share; draw(); };
  /** The app forgets the file. A finished one is kept until the whole list is, because files after it may use it as their library. */
  const drop = (f) => { if (app() && !f.file) invoke('drop_design', { id: f.id }).catch(() => {}); }, clear = () => { list.forEach(drop); list = []; };
  /** Out of the list, also in the middle of the work. */
  function remove(f) { f.gone = true; list = list.filter((x) => x !== f); f.stop?.(new Error('stopped')); if (f.job && f.state === 'work') Server.call('cancel-job', { id: f.job }).catch(() => {}); drop(f); draw(); }
  async function one(f) {
    const stem = f.name.replace(/\.(fig|penpot)$/i, '').trim().slice(0, 250) || 'Untitled'; 
    if (f.fig && !f.ready) { step(f, 'Reading the file', 0); f.ready = await invoke('convert_design', { id: f.id, channel: hear((m) => { if (!f.gone && !f.ready && f.state === 'work' && typeof m?.share === 'number') step(f, m.step || 'Reading the file', m.share * 0.6); }) }); }
    const size = f.ready?.size ?? f.size, missing = f.ready?.missingFonts ?? [];
    const base = f.fig ? 0.6 : 0, read = f.file ? async (from, n) => f.file.slice(from, from + n) : async (from, n) => { const some = []; for (let i = 0; i < n; i += BITE) { if (f.gone) throw new Error('stopped'); const d = await invoke('read_design', { id: f.id, from: from + i, size: Math.min(BITE, n - i) }); some.push(d instanceof ArrayBuffer ? d : new Uint8Array(d)); } return new Blob(some); };
    step(f, 'Sending to the server', base); const id = await Server.upload(size, read, (s) => step(f, 'Sending to the server', base + s * (0.95 - base)));
    step(f, 'The server is making the file', 0.96); const made = await Server.call('create-import-binfile-job', { params: { 'project-id': f.to.id, name: stem }, 'upload-id': id }).catch((e) => { throw e.code === 'offline' ? new Server.Refused('import', 0, { code: 'late' }) : e; });
    f.job = made.id; const r = await Server.job(made, () => { if (f.gone) throw new Error('stopped'); });
    const fonts = missing.length && `Add ${missing.length === 1 ? 'this font' : 'these fonts'} for the right look: ${missing.slice(0, 3).join(', ')}${missing.length > 3 ? ` and ${missing.length - 3} more` : ''}.`, needs = f.ready?.orphans && 'Some components belong to another file. Import both together, that one first.';
    Object.assign(f, { state: 'done', share: null, made: r.fileIds?.[0] ?? null, stem, note: ['Ready', fonts, needs].filter(Boolean).join('. ').replace('..', '.') });
  }
  async function work() {
    if (working) return; working = true;
    for (let f; (f = list.find((x) => x.state === 'wait')); ) { try { await Promise.race([one(f), new Promise((_, no) => { f.stop = no; })]); } catch (e) { if (!f.gone) { console.warn('[Studio] import:', e?.message ?? e); Object.assign(f, { state: 'bad', share: null, note: why(e), again: typeof e !== 'string' && !!Server.passing(e) }); } } draw(); Home.refresh(); }
    working = false; if (!box) { const good = list.filter((f) => f.state === 'done').length, no = list.length - good; if (list.length) Kit.toast(no ? `${good} of ${list.length} files are in. ${list.find((f) => f.state === 'bad').note}` : good === 1 ? `“${list[0].stem}” is in` : `${good} files are in`, { bad: !!no }); clear(); }
  }

  const item = (f) => h('div', { class: 'item', key: f.id }, h('i', { class: Kit.cls('tile', f.state) }, f.state === 'work' ? h('i', { class: 'turn' }) : Kit.icon(f.state === 'done' ? 'check' : f.state === 'bad' ? 'warning' : 'file')), h('div', { class: 'names' }, h('b', { class: 'cut' }, f.name), h('small', null, f.share != null ? `${f.note}, ${Math.round(f.share * 100)}%` : f.note), f.share != null && h('span', { class: 'track' }, h('i', { style: `width:${Math.round(f.share * 100)}%` }))),
    f.state === 'done' && f.made && Kit.button('Open', () => { box?.close(); Tabs.show({ team: f.to.teamId, project: f.to.id, file: f.made, name: f.stem }); }), f.state === 'bad' && f.again && Kit.button('Try again', () => { Object.assign(f, { state: 'wait', note: 'Waiting' }); draw(); work(); }), f.state !== 'done' && Kit.iconButton('close', f.state === 'work' ? 'Stop' : 'Remove from the list', () => remove(f)));
  function show() {
    const kinds = app() ? '.fig and .penpot files' : '.penpot files';
    box = Kit.dialog({ title: app() ? 'Import from Figma' : 'Import', width: 480, stay: true, closed: () => { box = null; if (!working) clear(); }, view: () => [h('p', { class: 'soft' }, list.length ? `Files go to ${to.isDefault ? 'Drafts' : to.name}. You can keep working while they come in.` : `Choose ${kinds}. They go to ${to.isDefault ? 'Drafts' : to.name}.`), list.length ? h('div', { class: 'items' }, list.map(item)) : app() && h('p', { class: 'soft' }, 'In Figma: File, then Save local copy.')],
      foot: () => (list.length ? [Kit.button('Choose more files', pick), Kit.button(left() ? 'Hide' : 'Done', () => box?.close(), { kind: 'primary' })] : [Kit.button('Cancel', () => box?.close()), Kit.button('Choose files', pick, { kind: 'primary' })]) });
  }
  /** Opens the window; files picked there go to this project. Files that are still coming in stay in the list. */
  function open(project) { if (!project) return; if (!working) clear(); to = project; show(); }
  return { open };
})();
