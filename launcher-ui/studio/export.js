// Saving. Layers as pictures: from the panel, or many at once in the window "Export", as one zip, as files or as one PDF. How a layer
// is saved stands on the layer itself (`exports` of Engine.shape), so everybody who opens the file has it. And a whole file as a copy.
const Export = (() => {
  const { icon, button } = Kit, say = (e) => console.warn('[Studio] export', e?.message ?? e), rest = (ms) => new Promise((r) => setTimeout(r, ms)), some = (n, one) => `${Kit.count(n)} ${one}${n === 1 ? '' : 's'}`;
  const TYPES = [['png', 'PNG'], ['jpeg', 'JPG'], ['webp', 'WebP'], ['svg', 'SVG'], ['pdf', 'PDF']].map(([value, label]) => ({ value, label })), SCALES = [0.5, 0.75, 1, 1.5, 2, 3, 4, 6].map((value) => ({ value, label: value + 'x' })), raster = (type) => type !== 'svg' && type !== 'pdf';
  /** The scales to choose from. A colleague may have set another one, and that is shown too. */
  const scales = (now) => (SCALES.some((s) => s.value === now) ? SCALES : [...SCALES, { value: now, label: now + 'x' }].sort((a, b) => a.value - b.value));

  // ---- Files -----------------------------------------------------------------------------------------------------------
  /** A name that every computer takes. */
  const clean = (name, other = '') => String(name ?? '').replace(/[\\/:*?"<>|\u0000-\u001f]+/g, '-').trim().slice(0, 120) || other;
  /** What stands behind the name: what the layer says, otherwise its scale. */
  const tail = (o) => clean(o.suffix) || (raster(o.type) && o.scale !== 1 ? `@${o.scale}x` : ''), ending = (o) => `${tail(o)}.${o.type === 'jpeg' ? 'jpg' : o.type}`;
  /** Two files never get the same name. */
  function naming() { const used = new Set(); return (name, end) => { let file = name + end; for (let n = 2; used.has(file.toLowerCase()); n++) file = `${name} ${n}${end}`; used.add(file.toLowerCase()); return file; }; }
  const fetchIt = (href, name) => { const a = Object.assign(document.createElement('a'), { href, download: name }); document.body.append(a); a.click(); a.remove(); };
  function save(blob, name) { const url = URL.createObjectURL(blob); fetchIt(url, name); setTimeout(() => URL.revokeObjectURL(url), 60000); }
  let table = null;
  /** The check number a zip has for every file (CRC-32). */
  function sum(bytes) { table ??= Uint32Array.from({ length: 256 }, (_, n) => { for (let i = 0; i < 8; i++) n = n & 1 ? 0xedb88320 ^ (n >>> 1) : n >>> 1; return n; }); let c = -1; for (let i = 0; i < bytes.length; i++) c = table[(c ^ bytes[i]) & 255] ^ (c >>> 8); return (c ^ -1) >>> 0; }
  /** One zip of [{name, blob}]. Nothing is squeezed: pictures and PDFs are small already. */
  async function zip(files) {
    const d = new Date(), time = (d.getHours() << 11) | (d.getMinutes() << 5) | (d.getSeconds() >> 1), day = ((d.getFullYear() - 1980) << 9) | ((d.getMonth() + 1) << 5) | d.getDate(), parts = [], index = []; let at = 0;
    const words = (l) => { const v = new DataView(new ArrayBuffer(l.reduce((n, [size]) => n + size, 0))); let i = 0; for (const [size, value] of l) { size === 2 ? v.setUint16(i, value, true) : v.setUint32(i, value, true); i += size; } return new Uint8Array(v.buffer); }; // [bytes, number], the way a zip wants them
    for (const f of files) {
      const name = new TextEncoder().encode(f.name), bytes = new Uint8Array(await f.blob.arrayBuffer()), n = bytes.length, both = [[2, 20], [2, 0x800], [2, 0], [2, time], [2, day], [4, sum(bytes)], [4, n], [4, n], [2, name.length], [2, 0]]; // 0x800: the names are UTF-8
      parts.push(words([[4, 0x04034b50], ...both]), name, f.blob); index.push(words([[4, 0x02014b50], [2, 20], ...both, [2, 0], [2, 0], [2, 0], [4, 0], [4, at]]), name); at += 30 + name.length + n;
    }
    return new Blob([...parts, ...index, words([[4, 0x06054b50], [2, 0], [2, 0], [2, files.length], [2, files.length], [4, index.reduce((n, b) => n + b.length, 0)], [4, at], [2, 0]])], { type: 'application/zip' });
  }
  /**
   * Draws layers and saves them. list: [{id, name, type, scale, suffix}]; {zipped, name: of the zip, onturn(done), stopped()}. Answers with those that
   * did not work, or with null when it was stopped.
   */
  async function layers(list, { zipped = list.length > 1, name = 'Export', onturn, stopped } = {}) {
    const called = naming(), made = [], failed = [];
    for (const [i, o] of list.entries()) {
      if (stopped?.()) return null; onturn?.(i); await rest(0); // so that the window can say how far it is, and hears Stop
      try { const blob = await Engine.picture(o.id, o.type, raster(o.type) ? o.scale : 1); if (!blob.size) throw new Error('an empty picture'); const file = called(clean(o.name, 'Layer'), ending(o)); zipped ? made.push({ name: file, blob }) : save(blob, file); } catch (e) { failed.push(o); say(e); }
    }
    if (stopped?.()) return null; if (made.length) save(await zip(made), `${clean(name, 'Export')}.zip`); return failed;
  }

  // ---- The window "Export" ----------------------------------------------------------------------------------------------
  const MOST = 300; let box = null, usual = { type: 'png', scale: 1, suffix: '' }, how = 'zip'; // usual: for layers that do not say how they are saved; how: 'zip', 'files' or 'pdf', as it was chosen last
  /** Frames as people read them: row by row, from left to right. A frame is in a row when the middle of either lies beside the other. */
  function read(all) { const left = [...all].sort((a, b) => a.y - b.y || a.x - b.x), out = [], mid = (f) => f.y + f.h / 2; while (left.length) { const top = left[0], row = left.filter((f) => f === top || mid(f) <= top.y + top.h || mid(top) >= f.y); out.push(...row.sort((a, b) => a.x - b.x || a.y - b.y)); for (const f of row) left.splice(left.indexOf(f), 1); } return out; }
  /** What there is to save: all that is chosen when one of them says how, else the chosen frames, else all that is chosen. With nothing chosen the layers of the page that say how, else its frames. pages: what one PDF would hold. */
  function gather() {
    const chosen = Engine.selection().map(Engine.forExport).filter(Boolean), told = (chosen.length ? chosen : Engine.exporting().map(Engine.forExport)).filter((l) => l.exports.length), frames = (chosen.length ? chosen : Engine.children().map(Engine.forExport)).filter((l) => l?.frame && (chosen.length || !l.hidden));
    const all = told.length ? (chosen.length ? chosen : told) : frames.length ? frames : chosen; return { told: all.every((l) => l.exports.length > 0), all, pages: frames.length > 1 && Engine.canBooklet() ? read(frames) : [] };
  }

  /** The small pictures of the rows. One is drawn at a time, and only for what is in view. */
  function shots() {
    const done = new Map(), wanted = new Set(), sight = new IntersectionObserver((l) => { for (const { target: n, isIntersecting: yes } of l) if (yes) { wanted.add(n); put(n); } else wanted.delete(n); work(); }, { rootMargin: '120px 0px' }); let busy = false, over = false;
    const put = (n) => { const src = done.get(n.its.id); if (!src || n.src === src) return; n.src = src; const img = Object.assign(document.createElement('img'), { alt: '', src, draggable: false }); n.replaceChildren(img); };
    async function work() {
      if (busy) return; busy = true;
      for (let n; !over && (n = [...wanted].find((x) => x.isConnected && !done.has(x.its.id))); ) { const { id, w, h: high } = n.its; await rest(16); if (over) break; let src = null; try { const blob = await Engine.picture(id, 'png', Math.max(0.01, Math.min(2, 96 / Math.max(w, high, 1)))); if (blob.size) src = URL.createObjectURL(blob); } catch (e) { say(e); } if (over) { if (src) URL.revokeObjectURL(src); break; } done.set(id, src); for (const x of wanted) put(x); }
      busy = false;
    }
    return { use(n) { Kit.draw(n, icon('image')); n.sync = (its) => { n.its = its; if (done.has(its.id)) put(n); }; sight.observe(n); }, end() { over = true; sight.disconnect(); for (const src of done.values()) if (src) URL.revokeObjectURL(src); } };
  }

  function open() {
    if (box || !Engine.ready()) return; const { told, all, pages } = gather(); if (!all.length) return Kit.toast('There is nothing to export on this page yet.');
    const off = new Set(), bad = new Set(), pics = shots(), name = Engine.file().name; let turn = null, wrong = null, stop = null, drawn = 0; // off: rows without a tick; bad: rows that did not work; turn: {done, all} while it is at work
    if (how === 'pdf' && !pages.length) how = 'zip';
    /** One row for every file, or for every page of the PDF. */
    const rows = () => (how === 'pdf' ? pages.map((l, i) => ({ ...l, key: l.id, note: `Page ${i + 1}` })) : all.flatMap((l) => (l.exports.length ? l.exports : [usual]).map((o, i) => { const by = raster(o.type) ? o.scale : 1; return { id: l.id, name: l.name, w: l.w, h: l.h, ...o, key: `${l.id} ${i}`, size: raster(o.type) ? `${Kit.count(Math.max(1, Math.round(l.w * by)))} × ${Kit.count(Math.max(1, Math.round(l.h * by)))} px` : `${Kit.count(Math.round(l.w))} × ${Kit.count(Math.round(l.h))}`, note: TYPES.find((t) => t.value === o.type)?.label + (raster(o.type) ? ` ${o.scale}x` : '') }; })));
    const ticked = () => rows().filter((r) => !off.has(r.key)), flip = (key) => { off.has(key) ? off.delete(key) : off.add(key); wrong = null; draw(); }, draw = () => { drawn = performance.now(); box?.redraw(); };
    async function go() {
      const list = ticked(); if (turn || !list.length) return; const end = (stop = new AbortController()).signal, step = (done) => { turn = { done, all: list.length }; if (performance.now() - drawn > 120) draw(); }; bad.clear(); wrong = null; turn = { done: 0, all: list.length }; draw();
      let failed = list; try { if (how === 'pdf') { save(await Engine.booklet(list.map((l) => l.id), step, end), `${clean(name, 'Export')}.pdf`); failed = []; } else failed = await layers(list, { zipped: how === 'zip' && list.length > 1, name, onturn: step, stopped: () => end.aborted }); } catch (e) { if (!end.aborted) say(e); }
      turn = stop = null; if (end.aborted) return draw(); if (!failed.length) { box?.close(); return Kit.toast(how === 'pdf' ? `Exported ${some(list.length, 'page')} as one PDF` : `Exported ${some(list.length, 'file')}`); }
      if (how !== 'pdf') { for (const l of failed) bad.add(l.key); for (const r of rows()) bad.has(r.key) ? off.delete(r.key) : off.add(r.key); } // what is left to try again
      wrong = failed.length < list.length ? `${Kit.count(failed.length)} of ${some(list.length, 'file')} did not work. ${failed.length === 1 ? 'It is' : 'They are'} still ticked, so you can try again.` : how === 'pdf' ? 'The PDF did not work. Try again, or export the frames one by one.' : 'That did not work. A smaller scale may help.'; draw();
    }
    const row = (r) => h('button', { type: 'button', role: 'checkbox', class: 'check item', key: r.key, 'aria-checked': String(!off.has(r.key)), disabled: !!turn, onclick: () => flip(r.key) }, h('span', { class: 'box', key: 'box' }, off.has(r.key) ? null : icon('check', 12)), h('i', { class: 'tile', key: 'pic', use: pics.use, data: r }),
      h('span', { class: 'names', key: 'names' }, h('b', { class: 'cut' }, r.name || 'Layer'), h('small', { class: 'cut' }, [r.size ?? `${Kit.count(Math.round(r.w))} × ${Kit.count(Math.round(r.h))}`, r.suffix && `ends with ${r.suffix}`].filter(Boolean).join(', '))), h('span', { class: bad.has(r.key) ? 'bad' : 'soft', key: 'note' }, bad.has(r.key) ? 'Did not work' : r.note));
    const view = () => {
      const l = rows(), n = ticked().length, every = n === l.length;
      return h('div', { class: 'saves' }, h('div', { class: 'top', key: 'top' }, h('span', { class: 'grow' }, Kit.check(every ? `All ${Kit.count(l.length)}` : `${Kit.count(n)} of ${Kit.count(l.length)}`, every ? true : n ? Engine.MIXED : false, () => { wrong = null; if (every) for (const r of l) off.add(r.key); else off.clear(); draw(); }, { off: !!turn })),
        how !== 'pdf' && !told && [raster(usual.type) && h('div', { class: 'scale', key: 'scale' }, Kit.select({ title: 'Scale', value: usual.scale, off: !!turn, options: SCALES, onset: (scale) => { usual = { ...usual, scale }; draw(); } })), h('div', { class: 'type', key: 'type' }, Kit.select({ title: 'File type', value: usual.type, off: !!turn, options: TYPES, onset: (type) => { usual = { ...usual, type }; draw(); } }))]),
        h('div', { class: 'of scroll', key: 'of' }, l.slice(0, MOST).map(row), l.length > MOST && h('p', { class: 'soft', key: 'rest' }, `And ${Kit.count(l.length - MOST)} more`)), wrong && h('p', { class: 'wrong', role: 'alert', key: 'wrong' }, icon('warning'), h('span', null, wrong)));
    };
    const foot = () => {
      const l = rows(), n = ticked().length; if (turn) return [h('div', { class: 'grow saving', key: 'turn', role: 'status' }, h('span', { class: 'soft' }, how === 'pdf' ? `Page ${turn.done} of ${turn.all}` : `${Math.min(turn.done + 1, turn.all)} of ${turn.all}`), h('span', { class: 'track' }, h('i', { style: `width:${Math.round((turn.done / turn.all) * 100)}%` }))), button('Stop', () => stop?.abort())];
      const ways = [{ value: 'zip', label: 'One zip' }, { value: 'files', label: 'Files' }, pages.length > 0 && { value: 'pdf', label: 'One PDF' }].filter(Boolean);
      return [h('div', { class: 'grow', key: 'ways' }, (l.length > 1 || pages.length > 0) && h('div', { class: 'ways', style: `width:${ways.length * 72}px` }, Kit.segments(ways, how, (v) => { how = v; off.clear(); bad.clear(); wrong = null; draw(); }, { title: 'Save as' }))), button('Cancel', () => box?.close()), h('div', { key: 'go' }, button(how === 'pdf' ? `Export ${some(n, 'page')}` : `Export ${some(n, 'file')}`, go, { kind: 'primary', off: !n }))];
    };
    box = Kit.dialog({ title: 'Export', width: 520, stay: true, closed: () => { stop?.abort(); pics.end(); box = null; }, view, foot }); box.node.querySelector('.btn.primary')?.focus();
  }

  // ---- A copy of the whole file --------------------------------------------------------------------------------------------
  const PACKS = [['include-libraries', 'With its libraries', 'They come along as files of their own and stay connected.'], ['merge-libraries', 'All in one file', 'The components and styles it uses become its own.'], ['detach-libraries', 'Without libraries', 'Instances become plain layers. It looks the same, but nothing is connected.']], busy = new Set(); // busy: files that are being made
  const why = (e) => (e?.code === 'offline' ? 'The server did not answer. Try again in a moment.' : e?.code === 'late' ? 'The server needs very long for this file. Try again later.' : e?.status === 429 ? 'That was a lot at once. Wait a minute and try again.' : /quote/.test(e?.code ?? '') ? 'Other downloads are still being made. Try again when they are done.' : [502, 503, 504].includes(e?.status) ? 'The server is busy. Try again in a moment.' : e?.type === 'not-found' || /not-found/.test(e?.code ?? '') ? 'This file is not there any more, or you may not open it.' : 'The server could not make this file. Try again in a moment.');
  /** Downloads a file as one .penpot file, which Import takes back: the open one, or {id, name}. With libraries it asks what happens to them. The window can be closed, the work goes on. */
  async function file(it) {
    const here = !it; if (here && !Engine.ready()) return; const { id, name } = it ?? Engine.file(); if (busy.has(id)) return Kit.toast(`“${name}” is being made already.`);
    let state = 'look', pack = PACKS[0][0], share = null, wrong = null, job = null, stopped = false, gone = false; const draw = () => { if (!gone) me.redraw(); }; busy.add(id); // state: 'look' (has it libraries?), 'ask', 'work'
    const stop = () => { stopped = true; if (job) Server.call('cancel-job', { id: job }).catch(() => {}); me.close(); }, over = () => { stopped = true; me.close(); };
    async function go() {
      state = 'work'; wrong = share = null; draw();
      try {
        if (here && Engine.file().id === id && !(await Engine.sendAll())) { if (stopped) return; wrong = 'Your last changes did not reach the server yet, so the copy would not have them. Check your connection and try again.'; state = 'ask'; return gone ? tell() : draw(); }
        if (stopped) return; const made = await Server.call('create-export-binfile-job', { params: { 'file-ids': [id], 'export-type': pack } }); job = made.id; if (stopped) return stop();
        const r = await Server.job(made, (n) => { if (stopped) throw new Error('stopped'); share = n; draw(); }), what = /by-id\/([0-9a-f-]{36})/.exec(r.resourceUri ?? '')?.[1]; if (!what) throw new Error('no file came back'); if (stopped) return;
        fetchIt(Server.picture(what), `${clean(name, 'Untitled')}.penpot`); busy.delete(id); stopped = true; me.close(); Kit.toast(`“${name}” is downloaded`);
      } catch (e) { if (stopped) return; say(e); wrong = why(e); state = 'ask'; gone ? tell() : draw(); }
    }
    const tell = () => { busy.delete(id); Kit.toast(`“${name}” was not downloaded. ${wrong}`, { bad: true }); };
    const pick = ([value, label, note]) => h('button', { type: 'button', role: 'radio', key: value, class: 'item', 'aria-checked': String(value === pack), onclick: () => { pack = value; draw(); } }, h('span', { class: 'radiodot' }), h('span', { class: 'names' }, h('b', null, label), h('small', null, note)));
    const view = () => (state === 'ask' ? [asks && [h('p', { class: 'soft', key: 'lead' }, 'This file uses libraries. How should they come along?'), h('div', { class: 'packs', key: 'packs', role: 'radiogroup', 'aria-label': 'Libraries' }, PACKS.filter(([v]) => v !== 'merge-libraries' || !CONFIG.offline).map(pick))], wrong && h('p', { class: 'wrong', role: 'alert', key: 'wrong' }, icon('warning'), h('span', null, wrong))]
      : h('div', { class: 'item', key: 'work', role: 'status' }, h('i', { class: 'tile' }, h('i', { class: 'turn' })), h('div', { class: 'names' }, h('b', { class: 'cut' }, name), h('small', null, state === 'look' ? 'Looking at the file' : share != null ? `The server is making the copy, ${Math.round(share * 100)}%` : 'The server is making the copy'), state === 'work' && h('span', { class: 'track' }, h('i', { style: `width:${Math.round((share ?? 0) * 100)}%` })))));
    const foot = () => (state === 'work' ? [button('Stop', stop), button('Hide', () => me.close(), { kind: 'primary' })] : [button('Cancel', over), state === 'ask' && h('div', { key: 'go' }, button(wrong ? 'Try again' : 'Download copy', go, { kind: 'primary' }))]);
    let asks = false; const me = Kit.dialog({ title: 'Download a copy', width: 440, stay: true, closed: () => { gone = true; if (state !== 'work' || stopped) { stopped = true; busy.delete(id); } }, view, foot });
    const has = await Server.call('has-file-libraries', { 'file-id': id }).catch((e) => { say(e); return null; }); if (gone) return; asks = has !== false; if (!asks) return go(); state = 'ask'; draw(); me.node.querySelector('.btn.primary')?.focus();
  }
  return { open, file, layers, TYPES, scales, raster, tail };
})();
