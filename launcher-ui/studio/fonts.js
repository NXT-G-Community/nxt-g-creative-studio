// The page Fonts: the families of the team, a place to drop font files, and the fonts of this computer, which font-bridge.js puts into the same
// answer of the server. What the server does not say is looked after here: it takes a style that is there already a second time and then uses one
// of the two by luck, so before anything is sent the list is read again and the person says what happens to such a style.
const Fonts = (() => {
  const { icon, button, iconButton, cls } = Kit, KINDS = '.ttf,.otf,.woff,.woff2', LONG = 8, MANY = 14, MOST = 300; // so many families of this computer are shown at once; so many styles in a line; so many files are taken at once
  const say = (e) => console.warn('[Studio]', e?.message ?? e), redraw = () => Home.redraw(), wait = (ms) => new Promise((r) => setTimeout(r, ms)), low = (s) => s.trim().toLowerCase(), some = (n, one, more = one + 's') => `${Kit.count(n)} ${n === 1 ? one : more}`;
  const byName = (a, b) => a.name.localeCompare(b.name, undefined, { numeric: true, sensitivity: 'base' }), app = () => typeof globalThis.__TAURI_INTERNALS__?.invoke === 'function', here = () => Route.kind() === 'home' && Route.read().view === 'fonts';
  /** crypto.randomUUID exists only on https; a server in the office may have none. */
  const newId = () => { const b = crypto.getRandomValues(new Uint8Array(16)); b[6] = (b[6] & 15) | 64; b[8] = (b[8] & 63) | 128; const x = [...b].map((n) => n.toString(16).padStart(2, '0')).join(''); return [x.slice(0, 8), x.slice(8, 12), x.slice(12, 16), x.slice(16, 20), x.slice(20)].join('-'); };

  // ---- Names -----------------------------------------------------------------------------------------------------------------
  const WEIGHTS = [[100, 'Thin'], [200, 'Extra Light'], [300, 'Light'], [400, 'Regular'], [500, 'Medium'], [600, 'Semi Bold'], [700, 'Bold'], [800, 'Extra Bold'], [900, 'Black'], [950, 'Extra Black']];
  // As the engine reads the name of a style: the first of these that is in it, so “Extra Bold” stands before “Bold”.
  const WORDS = [['hairline|thin', 100], ['(?:extra|ultra)[-_\\s]*light', 200], ['light', 300], ['normal|regular', 400], ['medium', 500], ['(?:semi|demi)[-_\\s]*bold', 600], ['(?:extra|ultra)[-_\\s]*bold', 800], ['bold', 700], ['(?:extra|ultra)[-_\\s]*black', 950], ['black|heavy|solid', 900]].map(([w, n]) => [new RegExp(`(?:^|[-_\\s])(?:${w})(?=[-_\\s]|$)`, 'i'), n]);
  const GLUED = /(black|bold|heavy|solid|medium|light|thin|hairline|regular|normal|[1-9]00|950)(italic|oblique)(?=[-_\s]|$)/gi, TAIL = /(?:[-_\s]+(?:vf|v\d+)|\[[^\]]*\]|\s*\(\d+\)|\s+copy)+$/i, NUMBER = /(?:^|[-_\s])([1-9]00|950)(?=[-_\s]|$)/, SLANT = /(?:^|[-_\s])(?:italic|oblique)(?=[-_\s]|$)/i;
  const plain = (s) => s.replace(TAIL, '').replace(GLUED, '$1 $2'), weightIn = (s) => WORDS.find(([w]) => w.test(plain(s)))?.[1] ?? (+NUMBER.exec(plain(s))?.[1] || null), slanted = (s) => SLANT.test(plain(s));
  /** The family in the name of a file: what is left without the words for the style. */
  const familyIn = (s) => { let t = plain(s); for (const [w] of [...WORDS, [NUMBER], [SLANT]]) t = t.replace(w, ' '); return t.replace(/[-_\s]+/g, ' ').trim(); };
  const nearest = (n) => (n > 0 ? WEIGHTS.map(([w]) => w).reduce((a, b) => (Math.abs(b - n) < Math.abs(a - n) ? b : a)) : null); // what the file says about its weight can be any number
  const styleName = (weight, italic) => { const w = WEIGHTS.find(([n]) => n === weight)?.[1] ?? String(weight); return !italic ? w : weight === 400 ? 'Italic' : `${w} Italic`; };
  // The server takes only these letters in the name of a family.
  const ODD = /[^\p{L}\d _.-]+/gu, RULE = 'Use only letters, digits, spaces, dots, hyphens and underscores.', clean = (s) => s.replace(ODD, ' ').replace(/\s+/g, ' ').trim().slice(0, 250);
  const wrongName = (s) => (!s.trim() ? 'Give the family a name.' : s.replace(ODD, '') !== s ? RULE : null);

  // ---- What the server says ----------------------------------------------------------------------------------------------------
  const BUSY = 'The server is busy. Try again in a moment.', NOT_YOURS = 'Your role in this team does not allow that any more.', BROKEN = 'The file is damaged, or your server cannot read it.', WHY = {
    offline: 'The server did not answer. Try again in a moment.', 'object-not-found': 'It is not there any more, or your role in this team has changed.', 'insufficient-permissions': NOT_YOURS, 'params-validation': RULE, 'max-quote-reached': 'This is as much as your server allows. Ask the person who runs it.',
  }, SENDING = { 'object-not-found': NOT_YOURS, gone: 'The file cannot be read any more. Choose it again.', 'media-type-not-allowed': BROKEN, 'invalid-font-upload': BROKEN, 'invalid-woff-file': BROKEN, 'invalid-woff2-file': BROKEN, 'unexpected-data': BROKEN, 'font-max-file-size-reached': 'The file is larger than your server allows.', 'missing-chunks': 'A part of the file got lost on the way.', 'params-validation': 'Your server does not take this name.', 'no canvas': 'Your server could not prepare it for the canvas, so it was not added. Look for a .ttf of it.' };
  const why = (e, own = {}) => (e.status === 429 || [502, 503, 504].includes(e.status) || /^nitrate/.test(e.type ?? '') ? BUSY : e.status === 413 ? SENDING['font-max-file-size-reached'] : own[e.code] ?? WHY[e.code] ?? 'That did not work. Try again in a moment.');
  const turns = new Map(), next = (id) => { const n = (turns.get(id) ?? 0) + 1; turns.set(id, n); return n; }, fontsOf = (id) => Home.D.more.fonts?.[id] ?? null;
  function sorted(rows) {
    const make = (own) => { const all = new Map(); for (const v of rows) if (!!v.createdAt === own) { if (!all.has(v.fontId)) all.set(v.fontId, { id: v.fontId, name: v.fontFamily, styles: [] }); const s = { id: v.id, weight: v.fontWeight, italic: v.fontStyle === 'italic', file: v.woff1FileId ?? v.ttfFileId ?? v.otfFileId ?? v.woff2FileId, ok: !!v.ttfFileId }; all.get(v.fontId).styles.push({ ...s, name: v.variantName?.trim() || styleName(s.weight, s.italic) }); }
      return [...all.values()].map((f) => { f.styles.sort((a, b) => a.weight - b.weight || a.italic - b.italic); return { ...f, face: f.styles.reduce((a, b) => (Math.abs(b.weight - 400) + (b.italic ? 900 : 0) < Math.abs(a.weight - 400) + (a.italic ? 900 : 0) ? b : a)) }; }).sort(byName); };
    return { team: make(true), here: make(false) }; // only a font of the team has the day it was added
  }
  /** Asks, also while an older question is on its way; the older answer is not kept then, and none of somebody who has logged out meanwhile. */
  async function read(id) { const n = next(id), more = Home.D.more, l = sorted((await Server.call('get-font-variants', { 'team-id': id })) ?? []); if (turns.get(id) === n) { (more.fonts ??= {})[id] = l; Home.bad.delete('fonts ' + id); redraw(); } return l; }
  const put = (id, fn) => { next(id); const l = fontsOf(id); if (l) Home.D.more.fonts[id] = { ...l, team: fn(l.team).filter((f) => f.styles.length) }; redraw(); };
  /** After every change: the list as the server has it, and a file of this team that is open somewhere gets the new fonts. */
  const changed = (id) => { if (Engine.loaded()) Engine.fontFiles.fresh(id); return read(id).catch(say); };
  // The app may still be looking for the fonts of this computer while the first answer comes, so a list without any is asked for twice more.
  let looked = 0; const lookAgain = (id) => { if (app() && looked < 2 && fontsOf(id) && !fontsOf(id).here.length) setTimeout(() => { if (here() && shown()?.id === id) read(id).then(() => lookAgain(id), say); }, [4000, 15000][looked++]); };
  let was = null; // the team whose page was shown last, null on every other page
  const load = (id) => { const p = Home.place(); was ??= p.team ?? ''; if (!p.team || p.team === id) Home.ask('fonts ' + id, () => read(id)).then(() => lookAgain(id)); };

  const busy = new Set();
  /** One thing at a time to a family: a second click while the first is on its way does nothing. Null when it did not work, and then it is said why and looked at how things are now. */
  async function work(key, run) { if (busy.has(key)) return null; busy.add(key); redraw(); try { return (await run()) ?? true; } catch (e) { say(e); Kit.toast(why(e), { bad: true }); if ([0, 400, 403, 404].includes(e.status)) Home.refetch(); return null; } finally { busy.delete(key); redraw(); } }

  // ---- What can be done to a font ------------------------------------------------------------------------------------------------
  const rename = (t, f) => Kit.form({ title: 'Rename font', yes: 'Rename', view: () => Kit.entry('Name', { name: 'name', value: f.name, maxlength: 250, autocomplete: 'off' }, { note: 'Texts with this font keep it.' }), send: async (v) => {
    const name = v.name.trim().replace(/\s+/g, ' '), no = wrongName(name); if (no) return no; if (name === f.name) return null; if (fontsOf(t.id)?.team.some((x) => x.id !== f.id && low(x.name) === low(name))) return 'There is a family with that name already.';
    try { await Server.call('update-font', { 'team-id': t.id, id: f.id, name }); } catch (e) { say(e); return why(e); } put(t.id, (l) => l.map((x) => (x.id === f.id ? { ...x, name } : x)).sort(byName)); changed(t.id); return null;
  } });
  const LOST = 'Texts with it are shown in another font from then on, in every file of this team. This cannot be undone.', gone = (e) => { if (e.code !== 'object-not-found') throw e; }; // somebody else was faster
  async function remove(t, f, s) {
    const all = !s || f.styles.length === 1, name = all ? f.name : `${f.name} ${s.name}`; if (!(await Kit.ask({ title: `Delete “${name}”?`, body: all ? LOST : `Texts with this style are shown in another one from then on, in every file of this team. This cannot be undone.`, yes: all ? 'Delete font' : 'Delete style', danger: true }))) return;
    if (await work(f.id, async () => { try { await (!s ? Server.call('delete-font', { 'team-id': t.id, id: f.id }) : Server.call('delete-font-variant', { 'team-id': t.id, id: s.id })); } catch (e) { gone(e); if ((await read(t.id)).team.some((x) => x.id === f.id && (!s || x.styles.some((y) => y.id === s.id)))) throw Object.assign(e, { code: 'insufficient-permissions' }); } })) { put(t.id, (l) => (!s ? l.filter((x) => x.id !== f.id) : l.map((x) => (x.id === f.id ? { ...x, styles: x.styles.filter((y) => y.id !== s.id) } : x)))); Kit.toast(`“${name}” is deleted`); changed(t.id); }
  }
  function save(blob, name) { const a = document.createElement('a'), url = URL.createObjectURL(blob); a.href = url; a.download = name.replace(/[\\/:*?"<>|\u0000-\u001f]+/g, ' ').trim(); a.click(); setTimeout(() => URL.revokeObjectURL(url), 60000); }
  /** One style as the file the server keeps, a whole family as a .zip. */
  const download = (f, s = f.styles.length === 1 ? f.styles[0] : null) => work('get ' + (s?.id ?? f.id), async () => {
    if (!s) Kit.toast('Preparing the download'); const r = await Server.call(s ? 'download-font' : 'download-font-family', s ? { id: s.id } : { 'font-id': f.id }), a = await fetch(Server.picture(r.id)).catch(() => null); if (!a?.ok) throw new Server.Refused('font file', a?.status ?? 0);
    save(await a.blob(), s ? `${f.name} ${s.name}${/\.\w+$/.exec(r.name ?? '')?.[0] ?? '.ttf'}` : `${f.name}.zip`);
  });

  // ---- “Ag” in the font itself -----------------------------------------------------------------------------------------------------
  // Only for lines that can be seen, a few at a time. They get names of their own, so that they do not mix with the fonts of the canvas, and go when the page is left.
  const Samples = (() => {
    const AT_ONCE = 4, KEPT = 80, faces = new Map(), near = new Set(), line = []; let going = 0, era = 0; // faces: id of a style → its FontFace, 'coming', or 'none' when there is nothing to show
    const seen = new IntersectionObserver((all) => { for (const e of all) { if (e.isIntersecting) { near.add(e.target); want(e.target); } else near.delete(e.target); } }, { root: Home.board.node, rootMargin: '240px 0px' });
    const dress = (n) => { const f = faces.get(n.face.id), there = f && typeof f === 'object'; n.style.fontFamily = there ? `'nx-font-${n.face.id}'` : ''; n.classList.toggle('there', !!there); n.classList.toggle('none', f === 'none'); };
    function want(n) { if (!n.face) return; dress(n); if (!faces.has(n.face.id) && !line.includes(n)) { line.push(n); more(); } }
    function more() { while (going < AT_ONCE && line.length) { const n = line.pop(); if (n.isConnected && near.has(n) && !faces.has(n.face.id)) get(n.face); } } // the last one that came into view is looked at now
    async function get(s) {
      const now = era; going++; faces.set(s.id, 'coming'); let face = 'none';
      try { const a = await fetch(Server.picture(s.file)); if (!a.ok) throw new Error(`font ${a.status}`); face = await new FontFace(`nx-font-${s.id}`, await a.arrayBuffer()).load(); } catch { /* the line has its name, that is enough */ }
      going--; if (now === era) { faces.set(s.id, face); if (typeof face === 'object') { document.fonts.add(face); tidy(); } for (const n of near) if (n.face.id === s.id) dress(n); } more();
    }
    /** Hundreds of fonts are a lot of memory: those that were scrolled away longest ago go first. */
    function tidy() { const seenNow = new Set([...near].map((n) => n.face.id)); let over = [...faces.values()].filter((f) => typeof f === 'object').length - KEPT; for (const [id, f] of faces) if (over > 0 && typeof f === 'object' && !seenNow.has(id)) { document.fonts.delete(f); faces.delete(id); over--; } }
    const use = (n) => { n.textContent = 'Ag'; n.sync = (s) => { n.face = s; if (near.has(n)) want(n); }; seen.observe(n); };
    const clear = () => { era++; for (const f of faces.values()) if (typeof f === 'object') document.fonts.delete(f); faces.clear(); line.length = 0; setTimeout(() => { if (here()) for (const n of near) want(n); }, 100); }; // some lines may still be there, when only the address has changed
    return { use, clear };
  })();
  const sample = (s) => h('span', { class: 'fontag', key: 'ag', 'aria-hidden': 'true', use: Samples.use, data: s });

  // ---- The window “Add fonts” --------------------------------------------------------------------------------------------------------
  // A job is one visit to the window, and goes on when the window is closed by something else than the person. In it `groups` are families {key, name, pick: what
  // happens to styles the team has} and `list` the styles {group, files: [{name, size, type, get: () => Blob}], label, weight, italic, state: new|wait|work|done|bad, note, share}.
  let job = null, over = false, overDue = 0, serial = 0; const STOP = new Error('stopped'), draw = (j) => { j.firsts = null; j.box?.redraw(); };
  const SIGNS = { '4f54544f': 'font/otf', '00010000': 'font/ttf', '774f4646': 'font/woff', '774f4632': 'font/woff2' }, REFUSED = { 74746366: 'Several fonts in one file (.ttc) do not work. Use the single files.', 74727565: 'This old kind of font does not work. Look for a .ttf or .otf of it.', '504b0304': 'Unpack it first, then choose the fonts in it.' };
  const bytes = async (blob) => [...new Uint8Array(await blob.slice(0, 4).arrayBuffer())].map((b) => b.toString(16).padStart(2, '0')).join('');
  const failure = (code) => Object.assign(new Error(code), { code }), size = (n) => (n >= 1e6 ? `${(n / 1e6).toFixed(1)} MB` : `${Math.max(1, Math.round(n / 1e3))} KB`);
  const index = new WeakMap(), byLow = (l, key) => new Map([...l].reverse().map((x) => [key(x), x])); // the first one of a name counts
  const inTeam = (j, name) => { const l = fontsOf(j.team.id)?.team; if (!l) return null; if (j.into) return l.find((f) => f.id === j.into.id) ?? null; if (!index.has(l)) index.set(l, byLow(l, (f) => low(f.name))); return index.get(l).get(low(name)) ?? null; }, mark = (i) => [low(i.group.name), i.weight, i.italic].join('|'), label = (i) => i.label || styleName(i.weight, i.italic);
  const olds = (j, i) => (inTeam(j, i.group.name)?.styles ?? []).filter((s) => s.weight === i.weight && s.italic === i.italic), twin = (j, i) => (j.firsts ??= byLow(j.list, mark)).get(mark(i)) ?? null; // draw() forgets j.firsts, and so does everything that changes the list without it
  /** What will happen to a style: 'add', 'replace', 'skip' (the team has it), or 'twin' (the list has it twice; the first one counts). */
  const plan = (j, i) => (twin(j, i) !== i ? 'twin' : !olds(j, i).length ? 'add' : i.group.pick), toSend = (j) => j.list.filter((i) => i.state !== 'done' && ['add', 'replace'].includes(plan(j, i)));
  function groupFor(j, name) { const key = low(name); if (!j.groups.has(key)) j.groups.set(key, { key, name: inTeam(j, name)?.name ?? name, pick: 'skip' }); return j.groups.get(key); }

  /** Finds out what a file is, and puts it into the list. */
  async function look(j, file) {
    const sign = await bytes(file).catch(() => { throw failure('gone'); }), type = SIGNS[sign]; if (!type) throw Object.assign(failure('no font'), { text: REFUSED[sign] ?? 'This is not a font file.' });
    let says = null; if (type !== 'font/woff2') { const all = await file.arrayBuffer().catch(() => { throw failure('gone'); }); try { says = await Engine.fontFiles.read(all); } catch (e) { say(e); throw Object.assign(failure('broken'), { text: 'The file is damaged.' }); } } // nothing here can read the names in a woff2, so those come from the name of the file
    const stem = file.name.replace(/\.[^.]+$/, ''), words = says?.style || stem, own = clean(says?.family || familyIn(stem)) || clean(stem) || 'Font', group = j.into ? groupFor(j, j.into.name) : groupFor(j, own);
    const i = { key: ++serial, group, label: says?.style?.slice(0, 250) || null, weight: weightIn(words) ?? nearest(says?.weight) ?? 400, italic: slanted(words) || !!says?.italic, state: 'new', files: [{ name: file.name, size: file.size, type, get: async () => file }], hint: says?.variable ? 'Variable font, only this style is used' : j.into && says?.family && low(clean(says.family)) !== low(j.into.name) ? `Calls itself ${says.family}` : null }, first = twin(j, i);
    if (first && first.state === 'new' && !first.files.some((f) => f.type === type) && low(label(first)) === low(label(i))) { first.files.push(...i.files); first.label ??= i.label; } else { j.list.push(i); j.firsts = null; } // the same style as .ttf and .woff is one style for the server
  }
  async function take(j, files) {
    if (files.length > MOST) { j.bad.push({ key: ++serial, name: some(files.length - MOST, 'file'), why: `These are too many at once. The first ${MOST} are here.` }); files = files.slice(0, MOST); }
    let last = 0; j.reading += files.length; draw(j); for (const f of files) { if (j.gone) return; try { await look(j, f); } catch (e) { j.bad.push({ key: ++serial, name: f.name, why: e.text ?? SENDING[e.code] ?? 'It could not be read.' }); } j.reading--; if (performance.now() - last > 120) { draw(j); last = performance.now(); } await wait(0); } // a large font takes a moment, and the window has to stay alive between them
    j.list.sort((a, b) => a.weight - b.weight || a.italic - b.italic || a.key - b.key); draw(j);
  }

  /** Waits, but not longer than the person wants to. */
  const pause = async (j, ms) => { for (const end = Date.now() + ms; Date.now() < end && !j.stop; ) await wait(Math.min(250, end - Date.now())); };
  /** Asks the server, and waits when it has had enough for the moment; then both files that are on their way wait. `sure`: it is safe to ask twice. `must`: this belongs to what is done already. */
  async function patient(j, i, run, { sure, must } = {}) {
    for (let n = 0; ; n++) { while (j.calm && !(j.stop && !must)) await j.calm; if (j.stop && !must) throw STOP; try { return await run(); } catch (e) {
      const full = e.status === 429; if (n >= (full ? 9 : 2) || !(full || (sure && Server.passing(e)))) throw e; const was = i.note; i.note = full ? 'The server needs a pause, it goes on by itself' : 'The connection was lost, trying again'; draw(j);
      const s = full ? Math.min(40, e.wait ?? 5 * 1.6 ** n) : 2 + 3 * n, calm = pause(must ? {} : j, s * 1000); if (full) { j.calm = calm; calm.then(() => { if (j.calm === calm) j.calm = null; }); } await calm; i.note = was; draw(j);
    } }
  }
  /** The answer got lost, not always the font: it may be there a moment later. */
  async function arrived(j, i, p) { for (const s of [2, 5, 12]) { await pause({}, s * 1000); try { const l = await read(j.team.id); const x = l.team.find((f) => f.id === p['font-id'])?.styles.find((x) => x.weight === i.weight && x.italic === i.italic && !j.known.has(x.id)); if (x) return { id: x.id, ttfFileId: x.ok }; } catch (e) { say(e); } } return false; }
  async function send(j, i) {
    const uploads = {}, name = i.group.name.trim(), step = (note, share) => { i.note = note; i.share = share; draw(j); }; step('Sending', 0);
    for (const [k, f] of i.files.entries()) {
      const blob = await f.get().catch((e) => { say(e); throw failure('gone'); }), type = f.type ?? SIGNS[await bytes(blob)]; if (!type) throw failure('invalid-font-upload');
      uploads[type] = await patient(j, i, () => Server.upload(blob.size, async (from, n) => { if (j.stop) throw STOP; return blob.slice(from, from + n); }, (s) => step('Sending', ((k + s) / i.files.length) * 0.8)), { sure: true });
    }
    step('The server is preparing it', 0.9); const id = inTeam(j, name)?.id ?? j.ids.get(low(name)) ?? newId(); j.ids.set(low(name), id); // files of one family share one id, also when it is a new one
    const p = { 'team-id': j.team.id, 'font-id': id, 'font-family': inTeam(j, name)?.name ?? name, 'font-weight': i.weight, 'font-style': i.italic ? 'italic' : 'normal', 'variant-name': label(i), uploads };
    let made; try { made = await patient(j, i, () => Server.call('create-font-variant', p)); } catch (e) { made = [0, 502, 504].includes(e.status) && (await arrived(j, i, p)); if (!made) throw e; }
    if (made?.id && !made.ttfFileId) { await patient(j, i, () => Server.call('delete-font-variant', { 'team-id': j.team.id, id: made.id }).catch(gone), { sure: true, must: true }).catch(say); throw failure('no canvas'); } // the canvas draws only from the ttf, which the server could not make
    let left = false; for (const s of i.old) try { await patient(j, i, () => Server.call('delete-font-variant', { 'team-id': j.team.id, id: s.id }).catch(gone), { sure: true, must: true }); } catch (e) { say(e); left = true; } return left;
  }
  async function start(j) {
    if (j.going || !toSend(j).length || wrongs(j).length) return; Object.assign(j, { going: true, stop: false, wrong: null, all: null }); draw(j); hold(j);
    try { await read(j.team.id); } catch (e) { say(e); Object.assign(j, { going: false, wrong: why(e) }); if (!j.box) end(j); return draw(j); } // somebody may have added the same font since the window was opened
    if (j.into) for (const g of j.groups.values()) g.name = fontsOf(j.team.id)?.team.find((f) => f.id === j.into.id)?.name ?? g.name; for (const i of j.list) if (i.state === 'bad') Object.assign(i, { state: 'new', note: null }); j.firsts = null; j.all = toSend(j); if (!j.all.length) { j.all = null; j.going = false; return j.box ? draw(j) : end(j); } j.known = new Set(fontsOf(j.team.id)?.team.flatMap((f) => f.styles.map((s) => s.id))); for (const i of j.all) Object.assign(i, { state: 'wait', note: 'Waiting', share: null, old: plan(j, i) === 'replace' ? olds(j, i) : [] }); draw(j); // what goes away is decided now, not by a list that comes later
    const lane = async () => { for (let i; !j.stop && (i = j.all.find((x) => x.state === 'wait')); ) { i.state = 'work'; try { const left = await send(j, i); Object.assign(i, { state: 'done', share: null, note: left ? 'Added. The old one is still there, delete it on the page.' : 'Added', left }); } catch (e) { if (e === STOP) Object.assign(i, { state: 'new', share: null, note: null }); else { say(e); if (e.type === 'authentication') j.stop = true; Object.assign(i, { state: 'bad', share: null, note: why(e, SENDING) }); } } draw(j); if (j === job) redraw(); } };
    await Promise.all([lane(), lane()]); for (const i of j.all) if (i.state === 'wait') Object.assign(i, { state: 'new', note: null }); j.going = false; j.asking = false; end(j);
  }
  addEventListener('beforeunload', (e) => { if (job?.going) e.preventDefault(); });
  /** Everything has had its turn. When all went well the window closes; what did not work stays to be read. */
  function end(j) {
    const done = j.list.filter((i) => i.state === 'done'), bad = j.list.filter((i) => i.state === 'bad' || i.left), to = j.team.isDefault ? 'your fonts' : j.team.name; if (done.length) changed(j.team.id);
    const is = done.length === 1 ? `“${done[0].group.name.trim()} ${label(done[0])}” is in ${to}` : `${some(done.length, 'style')} are in ${to}`;
    if (j.stop || !(done.length + bad.length) && !j.wrong) { j.box?.close(); if (job === j) job = null; Kit.toast(done.length ? `Stopped. ${is}, the rest is not.` : 'Stopped. Nothing was added.'); } else if (!bad.length && !j.wrong) { j.box?.close(); if (job === j) job = null; Kit.toast(is); } else if (!j.box) { if (job === j) job = null; Kit.toast(j.wrong ?? (bad.some((i) => i.state === 'bad') ? `${done.length} of ${some(j.all.length, 'style')} are in ${to}. ${bad.find((i) => i.state === 'bad').note}` : `${is}. ${bad[0].note}`), { bad: true }); } else { draw(j); hold(j); }
    redraw();
  }
  /** The button that had the keyboard may be gone: the window takes it, so that Escape and Tab still work there. */
  const hold = (j) => setTimeout(() => { const n = j.box?.node; if (n?.isConnected && !n.contains(n.getRootNode().activeElement)) n.focus(); });

  const wrongs = (j) => [...j.groups.values()].filter((g) => !j.into && j.list.some((i) => i.group === g) && wrongName(g.name)), STYLES = WEIGHTS.flatMap(([w]) => [false, true].map((italic) => ({ value: `${w} ${italic}`, label: styleName(w, italic) })));
  const discard = (j, i) => { j.list = j.list.filter((x) => x !== i); draw(j); hold(j); };
  function styleLine(j, i) {
    const what = plan(j, i), busyNow = j.going || i.state === 'done', idle = i.state === 'new', names = i.files.map((f) => f.name).join(', ');
    const note = !idle ? (i.share != null ? `${i.note}, ${Math.round(i.share * 100)}%` : i.note) : what === 'twin' ? `Same style as ${twin(j, i).files[0].name}. Choose another one, or it stays out.` : what === 'skip' ? 'Is there already, stays as it is' : what === 'replace' ? 'Takes the place of the old one' : i.hint ?? (i.files[0].size ? size(i.files.reduce((n, f) => n + f.size, 0)) : '');
    return h('div', { class: cls('fontline', ['done', 'bad'].includes(i.state) && i.state, idle && ['twin', 'skip'].includes(what) && 'out'), key: i.key }, h('i', { class: 'state' }, i.state === 'work' ? h('i', { class: 'turn' }) : icon(i.state === 'done' ? 'check' : i.state === 'bad' || (idle && what === 'twin') ? 'warning' : 'font')),
      busyNow ? h('b', { class: 'cut', key: 'style' }, label(i)) : Kit.select({ id: 'style', title: 'Style', value: `${i.weight} ${i.italic}`, shown: label(i), options: STYLES, onset: (v) => { const [w, slant] = v.split(' '); Object.assign(i, { weight: +w, italic: slant === 'true', label: null, state: 'new', note: null }); draw(j); } }),
      h('div', { class: 'names', key: 'names' }, h('span', { class: 'cut', 'data-tip': names.length > 40 ? names : null }, names), note && h('small', { class: cls(i.state === 'bad' && 'bad', idle && what === 'twin' && 'warn') }, note), i.share != null && h('span', { class: 'track' }, h('i', { style: `width:${Math.round(i.share * 100)}%` }))),
      !busyNow && iconButton('close', 'Take it out', () => discard(j, i)));
  }
  function familyPart(j, g) {
    const own = j.list.filter((i) => i.group === g), there = !j.into && inTeam(j, g.name), both = own.filter((i) => i.state !== 'done' && twin(j, i) === i && olds(j, i).length).length, no = !j.into && wrongName(g.name);
    return h('section', { class: 'family', key: g.key }, !j.into && h('div', { class: 'pair', key: 'name' }, j.going || own.some((i) => i.state === 'done') ? h('b', { class: 'grow cut' }, g.name) : Kit.text({ id: 'family', class: 'big', title: 'Name of the family', value: g.name, ontype: (s) => { g.name = s; draw(j); }, onkey: (e) => { if (e.key === 'Enter' || e.key === 'Escape') hold(j); } }), h('small', { class: 'soft' }, some(own.length, 'style'))),
      no ? h('p', { class: 'told bad', key: 'no', role: 'alert' }, no) : there && h('p', { class: 'told', key: 'there' }, 'This family is there already. New styles are added to it.'),
      both > 0 && !j.going && h('div', { class: 'twice', key: 'twice' }, h('span', { class: 'grow' }, both === 1 ? '1 style is there already' : `${both} styles are there already`), Kit.segments([{ value: 'skip', label: 'Skip' }, { value: 'replace', label: 'Replace' }], g.pick, (v) => { g.pick = v; draw(j); }, { title: 'Styles that are there already' })), own.map((i) => styleLine(j, i)));
  }
  function view(j) {
    const waiting = j.reading > 0; return [j.local && h('p', { class: 'soft lead', key: 'local' }, j.team.isDefault ? 'It moves with your files to every computer. Texts that have it already look for it on this one: choose the font once more in them.' : 'Everybody in the team can use it then. Texts that have it already look for it on this computer: choose the font once more in them.'),
      [...j.groups.values()].filter((g) => j.list.some((i) => i.group === g)).map((g) => familyPart(j, g)), waiting && h('p', { class: 'soft reading', key: 'reading', role: 'status' }, h('i', { class: 'turn' }), `Reading ${some(j.reading, 'file')}`),
      j.bad.length > 0 && h('section', { class: 'family', key: 'bad' }, h('b', null, `${some(j.bad.length, 'file')} left out`), j.bad.slice(0, 20).map((b) => h('div', { class: 'fontline bad', key: b.key }, h('i', { class: 'state' }, icon('warning')), h('div', { class: 'names' }, h('span', { class: 'cut' }, b.name), h('small', null, b.why)))), j.bad.length > 20 && h('p', { class: 'told' }, `and ${j.bad.length - 20} more`)),
      j.list.length > 0 && h('p', { class: 'law', key: 'law' }, 'Add only fonts you are allowed to share. Their license says so.'), j.wrong && h('p', { class: 'wrong', key: 'wrong', role: 'alert' }, icon('warning'), h('span', null, j.wrong))];
  }
  function foot(j) {
    const n = toSend(j).length, done = j.list.filter((i) => i.state === 'done').length, bad = j.list.some((i) => i.state === 'bad'), space = (text) => h('span', { class: 'grow soft', key: 'said', role: 'status' }, text);
    if (j.asking) return [space('Stop? What is in stays in.'), button('Keep going', () => { j.asking = false; draw(j); hold(j); }), button('Stop', () => { j.stop = true; j.asking = false; draw(j); hold(j); }, { kind: 'danger' })];
    if (j.going) return [space(j.stop ? 'Stopping' : j.all ? `${j.all.filter((i) => i.state === 'done').length} of ${j.all.length} added` : 'Looking at what is there'), button('Stop', () => j.box.close(), { off: j.stop })];
    if (done) return [space(''), button('Done', () => j.box.close(), { kind: n ? 'secondary' : 'primary' }), n > 0 && button(bad ? 'Try again' : `Add ${some(n, 'style')}`, () => start(j), { kind: 'primary' })];
    return [!j.local && button(j.list.length ? 'Choose more files' : 'Choose files', () => choose(j.team, j.into)), space(''), button('Cancel', () => j.box.close()), (j.list.length > 0 || j.reading > 0) && button(bad ? 'Try again' : n ? `Add ${some(n, 'style')}` : 'Add fonts', () => start(j), { kind: 'primary', off: !n || j.reading > 0 || wrongs(j).length > 0 })];
  }
  function show(j) {
    const box = Kit.dialog({ title: j.into ? `Add styles to ${j.into.name}` : j.team.isDefault ? 'Add fonts' : `Add fonts to ${j.team.name}`, width: 560, stay: true, closed: () => { if (j.box === box) j.box = null; if (!j.going) { j.gone = true; if (job === j) job = null; } redraw(); }, view: () => view(j), foot: () => foot(j) }), shut = box.close;
    box.close = () => { if (j.going && !j.stop) { j.asking = true; draw(j); hold(j); } else shut(); }; j.box = box; box.redraw();
  }
  function make(t, more) { job = { team: t, groups: new Map(), list: [], bad: [], reading: 0, ids: new Map(), known: new Set(), into: null, local: false, box: null, going: false, ...more }; show(job); return job; }
  /** Fonts that are on their way are shown first: the server takes one after the other. */
  const engaged = () => { if (!job?.going) return false; if (!job.box) show(job); Kit.toast('These fonts first. Add more when they are in.'); return true; };
  /** Opens the window with these files, or puts them into the one that is open. `into`: a family of the team that all of them belong to. */
  async function add(t, files, into = null) {
    if (!files.length || engaged()) return; if (!fontsOf(t.id)) try { await read(t.id); } catch (e) { say(e); return Kit.toast(why(e), { bad: true }); } // without the list nobody knows what is there already
    if (engaged()) return; const j = job?.box && !job.local && job.team.id === t.id && job.into?.id === into?.id ? job : make(t, { into }); return take(j, files);
  }
  const choose = async (t, into) => add(t, await Kit.files({ accept: KINDS, multiple: true }), into);
  /** A family of this computer, as files for the server. font-bridge.js answers for them. */
  function addOwn(t, f) {
    if (engaged()) return; const j = make(t, { local: true }), group = groupFor(j, clean(f.name) || 'Font');
    j.list = f.styles.map((s) => ({ key: ++serial, group, label: null, weight: s.weight, italic: s.italic, state: 'new', files: [{ name: `${f.name} ${s.name}`, type: null, get: async () => { const a = await fetch(Server.picture(s.file)); if (!a.ok) throw new Error(`font ${a.status}`); return a.blob(); } }] })); draw(j);
  }

  // ---- Dropping files, anywhere on the page --------------------------------------------------------------------------------------------
  const FONT = /\.(?:ttf|otf|woff2?|ttc|otc)$/i;
  /** The files that were let go of, also those inside folders; there only what looks like a font. */
  async function dropped(data) {
    const entries = [...(data.items ?? [])].map((i) => i.webkitGetAsEntry?.()).filter(Boolean), files = [...data.files]; if (!entries.some((e) => e.isDirectory)) return files; const out = [];
    const walk = async (e, inside) => { if (out.length >= 500) return; if (e.isFile) { const f = await new Promise((yes) => e.file(yes, () => yes(null))); if (f && (!inside || FONT.test(f.name))) out.push(f); return; } const r = e.createReader(); for (let some_; (some_ = await new Promise((yes) => r.readEntries(yes, () => yes([])))).length; ) for (const x of some_) await walk(x, true); };
    for (const e of entries) await walk(e, false); return out;
  }
  const hover = (yes) => { clearTimeout(overDue); if (yes) overDue = setTimeout(() => hover(false), 700); if (over !== yes) { over = yes; redraw(); } }; // while something is held over the page this is said again and again
  for (const type of ['dragenter', 'dragover', 'drop']) document.addEventListener(type, (e) => {
    if (!here() || ![...(e.dataTransfer?.types ?? [])].includes('Files')) return; e.preventDefault(); const t = shown(), can = !!t && Home.may(t.id); e.dataTransfer.dropEffect = can ? 'copy' : 'none'; // without this the window would open the file
    if (type !== 'drop') return hover(can); hover(false); if (can) dropped(e.dataTransfer).then((l) => (l.length ? add(t, l) : Kit.toast('There are no font files in that folder.', { bad: true })), say);
  }, true);

  // ---- The page --------------------------------------------------------------------------------------------------------------------------
  let find = '', open = null, wide = false; const long = new Set(); // open: the line whose menu is shown; wide: all fonts of this computer are shown; long: families that show every style
  const shown = () => { const p = Home.place(), t = Home.team(); return t && (!p.team || p.team === t.id) ? t : null; };
  function menu(key, at, items, right) { open = key; redraw(); Kit.menu(at, items, { right, closed: () => { if (open === key) { open = null; redraw(); } } }); }
  function line(t, f, can) {
    const off = busy.has(f.id) || (!!job?.going && [...job.groups.values()].some((g) => inTeam(job, g.name)?.id === f.id)), items = () => [can && { label: 'Rename', off, run: () => rename(t, f) }, can && { label: 'Add styles', off, run: () => choose(t, f) }, { label: 'Download', off: busy.has('get ' + f.id), run: () => download(f) }, '-', can && { label: 'Delete', off, danger: true, run: () => remove(t, f) }], all = f.styles.length > MANY + 1 && !long.has(f.id) ? f.styles.slice(0, MANY) : f.styles;
    return h('div', { key: f.id, class: cls('font', open === f.id && 'on', off && 'busy'), role: 'listitem', oncontextmenu: (e) => { if (!e.target.closest('.fontcut')) menu(f.id, { x: e.clientX, y: e.clientY }, items()); } }, sample(f.face), h('div', { class: 'names', key: 'names' }, h('b', { class: 'cut', 'data-tip': f.name.length > 28 ? f.name : null }, f.name), h('small', null, some(f.styles.length, 'style'))),
      h('div', { class: 'fontcuts', key: 'cuts' }, all.map((s) => h('button', { type: 'button', key: s.id, class: 'fontcut', 'aria-haspopup': 'menu', 'data-tip': s.ok ? null : 'The server could not prepare this style for the canvas. Add it again from another file.', onclick: (e) => menu(f.id, e.currentTarget, [{ label: 'Download', off: busy.has('get ' + s.id), run: () => download(f, s) }, '-', can && { label: 'Delete style', off, danger: true, run: () => remove(t, f, s) }]) }, !s.ok && icon('warning', 12), h('span', { class: 'cut' }, s.name))),
        all.length < f.styles.length && h('button', { type: 'button', key: 'more', class: 'fontcut more', onclick: () => { long.add(f.id); redraw(); } }, `${f.styles.length - all.length} more`)), iconButton('more', 'More', (n) => menu(f.id, n, items(), true), { tone: 'fontmore' }));
  }
  const ownLine = (t, f, can) => h('div', { key: f.id, class: 'font own', role: 'listitem' }, sample(f.face), h('div', { class: 'names', key: 'names' }, h('b', { class: 'cut' }, f.name), h('small', null, some(f.styles.length, 'style'))), h('span', { class: 'soft cut grow', key: 'cuts' }, f.styles.map((s) => s.name).join(', ')), can && button(t.isDefault ? 'Add to my fonts' : 'Add to the team', () => addOwn(t, f)));
  function zone(t) {
    const going = job?.going && !job.box, note = `OTF, TTF or WOFF. ${t.isDefault ? 'They work in your files on every computer.' : 'Everybody in the team can use them.'}${app() ? ' Fonts of this computer work without this.' : ''}`;
    return h('div', { class: cls('fontzone', over && 'aimed'), key: 'zone' }, h('i', { class: 'tile' }, icon('font', 20)), h('div', { class: 'names' }, h('b', { class: 'cut' }, over ? 'Let go to add them' : going ? 'Adding fonts' : 'Drop font files here'), h('small', null, going && job.all ? `${job.all.filter((i) => i.state === 'done').length} of ${job.all.length} added` : note)), going ? button('Show', () => job?.going && show(job)) : button('Choose files', () => choose(t)));
  }
  const ghosts = () => h('div', { key: 'ghosts', 'aria-busy': 'true' }, [0, 1, 2, 3].map((i) => h('div', { class: 'font ghost', key: i }, h('i'), h('i'))));
  function page(t) {
    const key = 'fonts ' + t.id, all = fontsOf(t.id), can = Home.may(t.id); if (!all) return [Home.top('Fonts'), can && zone(t), Home.bad.has(key) ? Home.answer([key], null) : ghosts()];
    const word = low(find), fits = (f) => !word || low(f.name).includes(word), team = all.team.filter(fits), own = all.here.filter(fits), few = all.here.length <= LONG, unfold = few || wide || !!word, seek = Kit.text({ id: 'find font', title: 'Find a font', placeholder: 'Find a font', lead: icon('search', 14), value: find, ontype: (s) => { find = s; redraw(); }, onkey: (e) => { if (e.key === 'Escape' && find) { find = ''; redraw(); } } });
    return [Home.top('Fonts'), can && zone(t), all.team.length + all.here.length > 0 && h('div', { class: 'files-bar', key: 'bar' }, h('span', { class: 'grow cut' }, !all.team.length ? '' : `${some(all.team.length, 'family', 'families')}${t.isDefault ? '' : ` in ${t.name}`}`), seek),
      !word && !all.team.length && h('div', { class: cls('nofonts', all.here.length > 0 && 'low'), key: 'none' }, Home.words('font', 'No fonts yet', !can ? 'Somebody who can edit in this team can add them.' : t.isDefault ? 'Drop font files on this page to have them in all your files.' : 'Drop font files on this page, and everybody in the team can use them.')),
      word && !team.length && !own.length && Home.words('search', 'No such font', `Nothing here is called “${find.trim()}”.`), team.length > 0 && h('div', { key: 'team', role: 'list', 'aria-label': 'Fonts of the team' }, team.map((f) => line(t, f, can))),
      own.length > 0 && [h('div', { class: 'files-bar here', key: 'here' }, few || word ? h('h2', null, 'On this computer') : h('button', { type: 'button', class: 'fontfold', 'aria-expanded': String(unfold), onclick: () => { wide = !wide; redraw(); } }, icon(unfold ? 'chevron-down' : 'chevron-right', 12), h('h2', null, 'On this computer')), h('small', { class: 'grow' }, some(own.length, 'family', 'families'))),
        h('p', { class: 'about', key: 'about' }, t.isDefault ? 'They work in every file you open on this computer.' : 'They work in every file you open here. Others see another font in their place, until you add it to the team.'), unfold && h('div', { key: 'own', role: 'list', 'aria-label': 'Fonts of this computer' }, own.map((f) => ownLine(t, f, can)))]];
  }
  Home.page('fonts', { title: 'Fonts', team: true, load, view: () => { const t = shown(); return t ? page(t) : [Home.top('Fonts'), Home.bad.has('teams') ? Home.answer(['teams'], null) : ghosts()]; } });
  Route.on(() => { const now = here() ? Route.read().team ?? '' : null; if (was != null && now !== was) { Samples.clear(); find = ''; wide = false; open = null; long.clear(); } was = now; });
  return { add };
})();
