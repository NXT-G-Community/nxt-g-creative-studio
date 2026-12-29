// The versions of the file, in the place of the right panel. Clicking one shows it on the canvas; until that ends nothing
// can be changed (Engine.canEdit() is false), and a bar in the place of the toolbar says what is shown.
const Versions = (() => {
  const { iconButton, button, cls } = Kit, V = Engine.versions, unfolded = new Set(), strip = document.createElement('div'); strip.className = 'viewing'; strip.setAttribute('role', 'status');
  let state = 'loading', busy = false, wish = null; // wish: the version that was clicked, until it is there

  // ---- When ------------------------------------------------------------------------------------------------------------
  const midnight = (t) => new Date(t).setHours(0, 0, 0, 0), clock = Kit.time;
  const date = (t) => Kit.date(t), day = (t) => { const n = Math.round((midnight(Date.now()) - midnight(t)) / 864e5); return n === 0 ? 'Today' : n === 1 ? 'Yesterday' : date(t); };
  /** Inside a sentence: 'today 14:20', '12 March, 14:20'. */
  const when = (t) => { const d = day(t); return d === date(t) ? `${d}, ${clock(t)}` : `${d.toLowerCase()} ${clock(t)}`; }, exact = (t) => `${date(t)}, ${clock(t)}`;
  const called = (v) => (v.auto ? v.name ?? 'Autosave' : v.name || 'Without a name'), of = (id) => V.list()?.find((v) => v.id === id) ?? null;

  // ---- What can be done ----------------------------------------------------------------------------------------------------
  const WHY = { offline: 'The server did not answer. Try again.', unsaved: 'Your last changes are not saved yet. Check your connection and try again.', 'snapshot-is-locked': 'Someone has locked this version.', 'file-modified': 'Someone changed the file at this moment. Try again.', 'max-quote-reached': 'There are as many versions as the server allows. Delete one first.', 'snapshot-not-found': 'This version is no longer there.', 'object-not-found': 'This version is no longer there.', late: 'The restored file did not arrive yet. Check your connection.' };
  function failed(e, no) { console.warn('[Studio]', e?.message ?? e); Kit.toast(WHY[e?.code] ?? no, { bad: true }); if (/not-found$/.test(e?.code)) load(); }
  /** Does one thing at a time, and says when it did not work. */
  async function does(fn, no) { if (busy) return false; busy = true; redraw(); try { return (await fn()) !== false; } catch (e) { failed(e, no); return false; } finally { busy = false; redraw(); } }
  async function load() { try { await V.fetch(); state = 'ready'; } catch (e) { console.warn('[Studio]', e?.message ?? e); state = 'failed'; } panel.redraw(); }
  async function save() { const name = await Kit.line({ title: 'Save a version', label: 'Name', value: exact(Date.now()), yes: 'Save' }); if (name && (await does(() => V.save(name), 'The version was not saved. Try again.'))) Kit.toast('Version saved'); }
  async function rename(v) { const name = await Kit.line({ title: 'Rename version', label: 'Name', value: v.name ?? '', yes: 'Rename' }); if (name && name !== v.name) does(() => V.rename(v.id, name), 'The version was not renamed. Try again.'); }
  /** The server deletes what it saved by itself after some time. With a name it stays. */
  async function keep(v) { const name = await Kit.line({ title: 'Keep this version', label: 'Name', value: exact(v.at), yes: 'Keep' }); if (name && (await does(() => V.rename(v.id, name), 'The version was not kept. Try again.'))) Kit.toast('This version stays until you delete it'); }
  async function remove(v) { if (!(await Kit.ask({ title: 'Delete this version?', body: `"${called(v)}" will be gone for everybody. The file itself stays as it is.`, yes: 'Delete', danger: true }))) return; if (V.looking()?.id === v.id) back(); does(() => V.remove(v.id), 'The version was not deleted. Try again.'); }
  /** It may take a while until the last changes are saved, so the newest click counts and none has to wait for another. */
  async function look(v) { wish = v.id; redraw(); try { await V.look(v.id); } catch (e) { failed(e, 'This version could not be shown. Try again.'); } finally { if (wish === v.id) wish = null; redraw(); } }
  const back = () => { wish = null; V.done(); redraw(); };
  async function restore(v) {
    if (!(await Kit.ask({ title: 'Restore this version?', body: `The file goes back to how it was ${when(v.at)}, for everybody. How it is now is kept first, as an autosave in this list.`, yes: 'Restore' }))) return; // the server does that itself, before it restores
    if (await does(() => V.restore(v.id), 'The version was not restored. Nothing was changed.')) Kit.toast('Version restored');
  }
  const menuOf = (v) => [v.auto ? { label: 'Keep forever', run: () => keep(v) } : { label: 'Rename', run: () => rename(v) }, { label: 'Restore this version', run: () => restore(v) }, '-', !v.auto && { label: 'Delete', danger: true, off: v.locked, note: v.locked ? 'Locked' : null, run: () => remove(v) }];

  // ---- The list --------------------------------------------------------------------------------------------------------------
  function row(v, on) {
    const note = [clock(v.at), v.who?.name].filter(Boolean).join(', '); return h('div', { key: v.id, class: cls('version', on && 'on', v.auto && 'auto'), oncontextmenu: (e) => V.can() && !busy && Kit.menu({ x: e.clientX, y: e.clientY }, menuOf(v), { width: 184 }) },
      h('button', { key: 'what', type: 'button', class: 'grow', 'aria-current': on ? 'true' : null, 'data-tip': v.until ? `Kept until ${date(v.until)}` : null, onclick: () => look(v) }, !v.auto && Kit.face(v.who), h('span', { key: 'text', class: 'grow' }, !v.auto || v.name ? [h('b', { class: 'cut' }, called(v)), h('span', { class: 'soft cut' }, note)] : h('span', { class: 'cut' }, note))),
      V.can() && iconButton('more', 'More', (n) => Kit.menu(n, menuOf(v), { right: true, width: 184 }), { off: busy, tone: 'late' }));
  }
  function days(on) {
    const all = V.list(); if (!all) return state === 'failed' ? h('div', { key: 'nothing', class: 'blank' }, Kit.icon('history', 24), h('b', null, 'The versions did not arrive'), button('Try again', () => { state = 'loading'; load(); })) : h('p', { key: 'wait', class: 'soft wait' }, 'Loading versions…');
    if (!all.length) return h('div', { key: 'nothing', class: 'blank' }, Kit.icon('history', 24), h('b', null, 'No versions yet'), V.can() && h('p', { class: 'soft' }, 'Save one with the plus above. The file is also saved by itself while you work.'));
    const by = new Map(); for (const v of all) { const d = midnight(v.at); if (by.has(d)) by.get(d).push(v); else by.set(d, [v]); }
    return [...by].map(([d, its]) => {
      const own = its.filter((v) => !v.auto), auto = its.filter((v) => v.auto), out = unfolded.has(d) || auto.some((v) => v.id === on); return h('section', { key: d }, h('h3', null, day(d)), own.map((v) => row(v, v.id === on)),
        auto.length > 0 && h('button', { key: 'fold', type: 'button', class: 'fold', 'aria-expanded': String(out), onclick: () => { unfolded.has(d) ? unfolded.delete(d) : unfolded.add(d); panel.redraw(); } }, Kit.icon(out ? 'chevron-down' : 'chevron-right', 12), `${auto.length} ${auto.length === 1 ? 'autosave' : 'autosaves'}`), out && auto.map((v) => row(v, v.id === on)));
    });
  }
  const panel = Kit.panel({ name: 'versions', on: 'file versions preview rights members', view: () => {
    const on = wish ?? V.looking()?.id ?? null; return [h('header', { key: 'head', class: 'aside' }, h('b', { class: 'grow' }, 'Version history'), V.can() && iconButton('plus', 'Save a version', save, { off: busy || !!on }), iconButton('close', 'Close', () => Right.aside(null))),
      h('div', { key: 'list', class: 'scroll grow' }, h('div', { key: 'now', class: cls('version', !on && 'on') }, h('button', { type: 'button', class: 'grow', 'aria-current': on ? null : 'true', onclick: back }, h('span', { class: 'grow' }, h('b', { class: 'cut' }, 'Current version'), h('span', { class: 'soft cut' }, 'Now')))), days(on))];
  } });
  panel.node.addEventListener('keydown', (e) => { if ((e.key === 'Enter' || e.key === ' ') && !Kit.isField(e.target)) e.stopPropagation(); }); // it presses the button; the canvas would go into a layer

  // ---- The bar ----------------------------------------------------------------------------------------------------------------
  const DOING = { opening: 'Opening', restoring: 'Restoring', leaving: 'Going back to the current version' };
  function bar() {
    const now = V.looking(), v = now && of(now.id); Shell.ui.classList.toggle('looks', !!now); if (!now) return strip.remove(); const still = now.state === 'shown', name = v && !v.auto && v.name ? `"${v.name}", ` : '';
    Kit.draw(strip, [h('span', { key: 'what', class: 'cut' }, still ? ['Viewing ', name, v ? when(v.at) : 'an earlier version'].join('') : DOING[now.state] + '…'), h('span', { key: 'does', class: 'does' }, V.can() && v && button('Restore', () => restore(v), { kind: 'primary', off: !still || busy }), button('Done', back, { off: !still && now.state !== 'opening' }))]);
    if (!strip.isConnected) Shell.ui.append(strip);
  }
  const redraw = () => { panel.redraw(); bar(); };
  Engine.on('preview versions file rights', bar);

  let off = null;
  function start() { off ??= Engine.on('file', () => { state = 'loading'; unfolded.clear(); if (Engine.file().id) load(); }); panel.start(); load(); }
  /** Whatever takes the place of the list, or leaves the file, also ends the look at a version. */
  function stop() { off?.(); off = null; panel.stop(); back(); }
  return { ...panel, start, stop, open() { if (Shell.closed()) Shell.toggle(); Right.aside(Versions); }, escape() { const s = V.looking()?.state; if (s !== 'shown' && s !== 'opening') return false; back(); return true; } };
})();
