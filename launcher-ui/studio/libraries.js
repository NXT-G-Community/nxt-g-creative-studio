// The window "Libraries": what this file takes from other files, what the team has to offer, and whether this file is a
// library itself. What was started goes on when the window is closed.
const Libraries = (() => {
  const L = Engine.library, { icon, button } = Kit, count = (n, one) => `${Kit.count(n)} ${one}${n === 1 ? '' : 's'}`, say = (e) => console.warn('[Studio]', e);
  let box = null, part = 'here', find = '', team = null, asked = null; const busy = new Map(); // team: the list, or 'bad' when it did not come; asked: for which file; busy: id → what is going on with it
  const redraw = () => box?.redraw(), bad = (text) => Kit.toast(text, { bad: true });
  /** Shows what is being done with a library, and tells when it did not work. */
  async function work(id, doing, run, failed) { if (busy.has(id)) return false; busy.set(id, doing); redraw(); try { return (await run()) !== false; } catch (e) { say(e); bad(typeof failed === 'function' ? failed(e) : failed); return false; } finally { busy.delete(id); redraw(); } }

  const holds = (l) => { const all = [l.components && count(l.components, 'component'), l.colors && count(l.colors, 'color'), l.texts && count(l.texts, 'text style')].filter(Boolean); return all.length ? all.join(', ') : 'Nothing in it yet'; };
  async function add(f) { if (await work(f.id, 'Adding...', () => L.add(f.id), (e) => (e.code === 'circular-library-reference' ? `“${f.name}” uses this file as a library itself, so it cannot be added here.` : `“${f.name}” could not be added. Check your connection.`))) Kit.toast(`Added “${f.name}”. You find it under Assets.`); }
  /** Takes over the newest version. The work is done in one go, so the message has to be there before it begins. */
  async function update(id) {
    const name = L.libraries().find((l) => l.id === id)?.name ?? 'Library';
    if (await work(id, 'Updating...', async () => { Kit.toast(`Updating “${name}”...`, { stay: true }); await new Promise((r) => setTimeout(r, 60)); if (!L.update(id)) throw new Error('not updated'); }, `“${name}” could not be updated`)) Kit.toast(`Updated “${name}”`);
  }
  /** Questions take the place of the window, so it is opened again after them. */
  async function remove(l) {
    const back = !!box, yes = await Kit.ask({ title: `Remove “${l.name}”?`, body: 'Everything that uses it stays as it looks now. Instances and styles from it get no more updates, and it leaves Assets.', yes: 'Remove', danger: true }); if (back) open(part);
    if (yes && (await work(l.id, 'Removing...', () => L.disconnect(l.id), `“${l.name}” could not be removed. Check your connection.`))) Kit.toast(`Removed “${l.name}”`);
  }
  async function publish(yes) {
    const id = Engine.file().id; let sure = true;
    if (!yes) {
      let used = null; try { used = await L.users(); } catch (e) { say(e); }
      const names = used?.slice(0, 3).map((f) => `“${f.name}”`).join(', '), body = used?.length ? `${count(used.length, 'file')} ${used.length === 1 ? 'uses' : 'use'} it: ${names}${used.length > 3 ? ' and more' : ''}. They keep what they have, but get no more updates.` : used ? 'No file uses it yet. You can publish it again at any time.' : 'Files that use it keep what they have, but get no more updates.';
      if (!box) return; sure = await Kit.ask({ title: 'Unpublish this library?', body, yes: 'Unpublish', danger: true }); open('here');
    }
    if (sure && Engine.file().id === id && (await work(id, yes ? 'Publishing...' : 'Unpublishing...', () => L.publish(yes), 'That did not work. Check your connection.'))) Kit.toast(yes ? 'Published. Your team can now add this file as a library.' : 'This file is no longer a library');
  }

  // ---- The two lists ----------------------------------------------------------------------------------------------------
  const item = (key, name, sub, picture, ...does) => h('div', { class: 'item', key }, h('i', { class: 'tile' }, icon(picture)), h('div', { class: 'grow' }, h('b', { class: 'cut' }, name), h('small', null, sub)), busy.has(key) ? h('span', { class: 'soft', role: 'status' }, busy.get(key)) : does);
  function here() {
    const [me, ...all] = L.libraries(), edit = Engine.canEdit(), waiting = all.filter((l) => l.update); if (!me) return h('div', { class: 'none', key: 'none' }, 'Open a file first.');
    return h('div', { class: 'of scroll', key: 'here' },
      item(me.id, 'This file', me.shared ? 'Published. Other files of your team can use its components and styles.' : 'Publish it, and other files of your team can use its components and styles.', 'file', edit && button(me.shared ? 'Unpublish' : 'Publish as library', () => publish(!me.shared), { kind: me.shared ? 'secondary' : 'primary' })),
      all.map((l) => item(l.id, l.name, !l.ready ? 'Loading...' : l.via != null ? `${holds(l)}. ${l.via ? `Comes with “${l.via}”.` : 'Comes with another library.'}` : l.update ? `A newer version is ready. ${holds(l)}` : holds(l), 'library', edit && l.update && button('Update', () => update(l.id), { kind: 'primary' }), edit && l.via == null && button('Remove', () => remove(l), { kind: 'quiet' }))),
      edit && waiting.length > 1 && !busy.size && h('div', { class: 'item', key: 'all' }, h('span', { class: 'grow soft' }, `${waiting.length} libraries have a newer version.`), button('Update all', async () => { for (const l of waiting) await update(l.id); })),
      !all.length && h('div', { class: 'item', key: 'add' }, h('span', { class: 'grow soft' }, edit ? 'This file uses no libraries yet.' : 'This file uses no libraries.'), edit && button('Add a library', () => turn('team'))));
  }
  async function ask() { const id = (asked = Engine.file().id); team = null; redraw(); try { const l = await L.team(); if (asked === id) team = l; } catch (e) { say(e); if (asked === id) team = 'bad'; } redraw(); }
  function offers() {
    const none = (text, ...more) => h('div', { class: 'none', key: 'none' }, h('span', null, text), more); if (!team) return none('Looking for libraries...'); if (team === 'bad') return none('The libraries of your team did not load.', button('Try again', ask));
    if (!team.length) return none('No other file of your team is a library yet. Open a file, come back here and choose “Publish as library”.');
    const has = new Set(L.libraries().filter((l) => l.via == null).map((l) => l.id)), words = find.toLowerCase().split(/\s+/).filter(Boolean), some = team.filter((f) => words.every((w) => `${f.name} ${f.project}`.toLowerCase().includes(w))), shown = some.slice(0, 200);
    return [Kit.text({ id: 'find', class: 'big', title: 'Search libraries', placeholder: 'Search libraries', lead: icon('search', 14), value: find, ontype: (t) => { find = t; redraw(); }, onkey: (e) => { if (e.key === 'Escape' && find) { e.preventDefault(); find = ''; redraw(); } } }),
      some.length ? h('div', { class: 'of scroll', key: 'team' }, shown.map((f) => item(f.id, f.name, f.drafts ? 'Drafts' : f.project, 'library', has.has(f.id) ? h('span', { class: 'soft' }, 'Added') : Engine.canEdit() && button('Add', () => add(f)))), some.length > shown.length && h('p', { class: 'soft', key: 'rest' }, `${some.length - shown.length} more. Type to find them.`)) : none(`Nothing found for “${find}”.`)];
  }
  function turn(next) { part = next; find = ''; if (part === 'team' && (team === 'bad' || asked !== Engine.file().id)) ask(); redraw(); }
  /** Opens the window; part: 'here' (in this file) or 'team' (what can be added). */
  function open(next = 'here') {
    if (box) return turn(next); let off = null; asked = null; // others may have published something since the last time
    box = Kit.dialog({ title: 'Libraries', width: 560, closed: () => { off?.(); box = null; }, view: () => h('div', { class: 'libraries' }, Kit.segments([{ value: 'here', label: 'In this file' }, { value: 'team', label: 'Your team' }], part, turn, { title: 'Libraries' }), part === 'here' ? here() : offers()) });
    off = Engine.on('library rights file', redraw); turn(next);
  }
  return { open, update, remove };
})();
