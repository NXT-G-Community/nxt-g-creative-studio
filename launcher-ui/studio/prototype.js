// The Prototype tab: where the presentation starts, and what a layer does when somebody clicks it.
const Prototype = (() => {
  const ib = Kit.iconButton, MANY = 300; // of more layers it is not asked what they share
  const TRIGGER = { click: ['On click', 'Click'], press: ['While pressing', 'Press'], hover: ['While hovering', 'Hover'], enter: ['Mouse enter', 'Enter'], leave: ['Mouse leave', 'Leave'], delay: ['After delay', 'Delay'] };
  const ACTION = { navigate: 'Navigate to', overlay: 'Open overlay', toggle: 'Toggle overlay', close: 'Close overlay', back: 'Back', link: 'Open link' };
  const POSITION = [['center', 'Centered'], ['top-left', 'Top left'], ['top-center', 'Top center'], ['top-right', 'Top right'], ['bottom-left', 'Bottom left'], ['bottom-center', 'Bottom center'], ['bottom-right', 'Bottom right'], '-', ['manual', 'By hand']];
  const ANIMATION = [['none', 'Instant'], ['dissolve', 'Dissolve'], '-', ['move-in', 'Move in'], ['move-out', 'Move out'], ['slide-in', 'Slide in'], ['slide-out', 'Slide out'], ['push', 'Push']], ABOVE = [['none', 'Instant'], ['dissolve', 'Dissolve'], ['move-in', 'Slide']];
  const EASING = [['linear', 'Linear'], ['ease', 'Ease'], ['ease-in', 'Ease in'], ['ease-out', 'Ease out'], ['ease-in-out', 'Ease in and out']], WAYS = [['left', 'To the left'], ['up', 'Up'], ['down', 'Down'], ['right', 'To the right']];
  const pairs = (l) => l.map((o) => (o === '-' ? o : { value: o[0], label: o[1] })), nameOf = (id) => Engine.row(id)?.name ?? null, over = (i) => i.action === 'overlay' || i.action === 'toggle';
  const part = (label, buttons, ...rows) => h('section', { key: label, class: 'part' }, h('header', null, h('b', { class: 'cut' }, label), buttons), rows), note = (text) => h('p', { class: 'soft', key: 'note' }, text);

  // ---- The pop-up of one connection ------------------------------------------------------------------------------------
  let pop = null;
  const field = (id, label, control) => h('div', { class: 'named', key: id }, h('span', { class: 'soft' }, label), control), tick = (id, label, value, run, off) => h('div', { class: 'named', key: id }, Kit.check(label, value, run, { off }));
  /** `ids`: the layers, `i`: one of what they all do. Everything changes that one in all of them. */
  function fields(ids, i) {
    const off = !Engine.canEdit(), put = (v) => Engine.flow.set(ids, i.at, v), above = over(i), goes = above || i.action === 'navigate' || i.action === 'close', a = i.animation, who = ids.join() + i.at[0], one = ids.length === 1;
    const pick = (id, title, value, options, onset, more) => Kit.select({ id, title, value, options, onset, off, ...more }), num = (id, title, value, onset, more) => Kit.number({ id, title, value, onset, ids: who, digits: 0, off, ...more });
    const frames = ids.every((id) => Engine.row(id)?.type === 'frame'), triggers = Object.entries(TRIGGER).map(([value, [label]]) => { const why = value === i.trigger ? null : (value === 'press' || value === 'hover') && !above ? 'overlays only' : value === 'delay' && !frames ? 'frames only' : null; return { value, label, off: !!why, note: why }; });
    const link = (t) => { const url = t.trim() ? Engine.flow.address(t) : ''; url == null ? Kit.toast('This is not the address of a web page', { bad: true }) : put({ url }); };
    /** The frames of the page. The one under the pointer is marked on the canvas. */
    const choose = (node) => { const all = Engine.flow.targets(ids); Kit.menu(node, [i.action === 'close' && { label: 'The one it is in', checked: !i.to, run: () => put({ to: null }) }, i.action === 'close' && '-', ...all.map((f) => ({ label: f.name || 'Frame', note: f.inside ? `in ${f.inside.slice(0, 16)}` : null, checked: f.id === i.to, over: () => Engine.highlight(f.id), run: () => put({ to: f.id }) })), !all.length && { label: 'There is no other frame on this page', off: true }], { search: 'Find a frame', width: 240, closed: () => Engine.highlight(null) }); };
    const around = one ? Engine.parents(ids[0]).filter((id) => Engine.row(id)?.type === 'frame').map((id) => ({ value: id, label: nameOf(id), icon: 'frame' })) : [], near = [{ value: '', label: 'Screen' }, ...around, { value: 'self', label: one ? 'This layer' : 'The layer itself' }];
    return [field('trigger', 'Trigger', pick('trigger', 'Trigger', i.trigger, triggers, (trigger) => put({ trigger }))), i.trigger === 'delay' && field('delay', 'Delay', num('delay', 'Delay', i.delay, (delay) => put({ delay }), { unit: 'ms', min: 0, max: 60000, step: 100 })),
      field('action', 'Action', pick('action', 'Action', i.action, pairs(Object.entries(ACTION)), (action) => put({ action }))),
      goes && field('to', i.action === 'navigate' ? 'To' : 'Overlay', pick('to', i.action === 'navigate' ? 'Destination' : 'Overlay', i.to, [], null, { shown: i.to ? nameOf(i.to) ?? 'A frame that is gone' : i.action === 'close' ? 'The one it is in' : 'Choose a frame', open: choose })),
      i.action === 'link' && field('url', 'Address', Kit.text({ id: 'url', title: 'Address', placeholder: 'example.com', value: i.url, off, focus: !i.url && !off, onset: link })),
      i.action === 'navigate' && tick('scroll', 'Keep scroll position', i.keepScroll, (keepScroll) => put({ keepScroll }), off),
      above && [field('position', 'Position', pick('position', 'Position', i.position, pairs(POSITION), (position) => put({ position }))),
        i.position === 'manual' ? field('spot', 'Place', [num('x', 'X in the frame', i.x, (x) => put({ x }), { label: 'X' }), num('y', 'Y in the frame', i.y, (y) => put({ y }), { label: 'Y' })]) : field('near', 'Relative to', pick('near', 'Relative to', near.some((o) => o.value === i.relative) ? i.relative : '', near, (v) => put({ relative: v || null }))),
        i.position === 'manual' && i.to && one && !off && h('p', { class: 'soft tiny', key: 'hint' }, 'You can also drag it on the canvas.'),
        tick('outside', 'Close when clicking outside', i.closeOutside, (closeOutside) => put({ closeOutside }), off), tick('behind', 'Darken what is behind it', i.background, (background) => put({ background }), off)],
      goes && [h('hr', { key: 'line' }), field('animation', 'Animation', pick('animation', 'Animation', !a ? 'none' : i.action !== 'navigate' && a.type !== 'dissolve' ? 'move-in' : a.type, pairs(i.action === 'navigate' ? ANIMATION : ABOVE), (type) => put({ animation: type === 'none' ? null : { type } }))),
        a && a.type !== 'dissolve' && field('way', 'Direction', Kit.segments(WAYS.map(([value, title]) => ({ value, title, icon: 'arrow-' + value })), a.direction, (direction) => put({ animation: { direction } }), { off, title: 'Direction' })),
        a && field('easing', 'Curve', pick('easing', 'Curve', a.easing, pairs(EASING), (easing) => put({ animation: { easing } }))), a && field('duration', 'Duration', num('duration', 'Duration', a.duration, (duration) => put({ animation: { duration } }), { unit: 'ms', min: 0, max: 10000, step: 10 }))]];
  }
  /** Opens the `n`th connection of these layers next to its row. It closes when others are chosen, or when one came or went. */
  function open(at, ids, n, keyed) {
    if (Kit.float?.at === at) return Kit.float.close(); const key = Engine.selection().join(), count = Engine.flow.of(ids).all.length; let me = null;
    const view = () => { const all = Engine.selection().join() === key ? Engine.flow.of(ids).all : []; if (all.length === count && all[n]) return fields(ids, all[n]); queueMicrotask(() => me?.close()); return null; };
    me = Kit.popover({ at, title: 'Interaction', width: 256, view, closed: () => { if (pop === me) pop = null; Engine.highlight(null); panel.redraw(); if (keyed && at.isConnected) at.focus(); } }); pop = me; panel.redraw(); if (keyed) me.node.querySelector('.body button, .body input')?.focus();
  }

  // ---- What the chosen layers do ------------------------------------------------------------------------------------------
  function result(i) {
    if (i.action === 'back') return 'Back'; if (i.action === 'link') return i.url.replace(/^https?:\/\/(www\.)?/, '') || 'No address yet'; if (i.action === 'close') return 'Close overlay';
    return i.to ? nameOf(i.to) ?? 'A frame that is gone' : 'Nowhere yet';
  }
  function row(ids, i, n, edit) {
    const when = i.trigger === 'delay' ? `After ${i.delay}ms` : TRIGGER[i.trigger][1], what = result(i), none = (over(i) || i.action === 'navigate') && !i.to || i.action === 'link' && !i.url;
    return h('div', { class: 'prop', key: 'wire' + n }, h('button', { type: 'button', class: Kit.cls('wire', pop && n === pop.n && 'on'), 'aria-haspopup': 'dialog', 'aria-label': `${when}: ${ACTION[i.action]}${/^(Back|Close)/.test(what) ? '' : ' ' + what}`, 'data-tip': `${ACTION[i.action]}${/^(Back|Close)/.test(what) ? '' : ' ' + what}`, onclick: (e) => openRow(e.currentTarget, ids, n, e.detail === 0) }, h('span', null, when), Kit.icon('arrow-right', 12), h('span', { class: Kit.cls('cut', 'grow', none && 'soft') }, what)),
      edit && h('div', { class: 'end' }, ib('minus', 'Remove', () => Engine.flow.remove(ids, i.at))));
  }
  const openRow = (at, ids, n, keyed) => { open(at, ids, n, keyed); if (pop) { pop.n = n; panel.redraw(); } };
  /** Makes "On click, Navigate to" and asks where to. */
  function add(ids) {
    const n = Engine.flow.of(ids).all.length; if (!Engine.flow.add(ids)) return;
    (function look(times) { panel.now(); const at = panel.node.querySelectorAll('.wire')[n]; if (at) openRow(at, ids, n); else if (times) requestAnimationFrame(() => look(times - 1)); })(10);
  }
  function interactions(ids, edit) {
    const able = ids.filter(Engine.flow.can); if (!able.length) return part('Interactions', null, note(ids.length === 1 ? 'Only layers in a frame can do something in the presentation. Put this one in a frame.' : 'Only layers in a frame can do something in the presentation.'));
    const { all, more } = Engine.flow.of(able), one = ids.length === 1;
    return part('Interactions', edit && ib('plus', 'Add interaction', () => add(able)), all.map((i, n) => row(able, i, n, edit)),
      more ? note(all.length ? 'Some of these layers do more than this. Choose one to see it.' : 'These layers do different things. Choose one to see it.') : !all.length && note(!edit ? 'Nothing happens here.' : one ? 'Press +, or drag the arrow at its side to a frame.' : 'Press + to let all of them do the same.'));
  }

  // ---- Flows ------------------------------------------------------------------------------------------------------------------
  const nameField = (f, edit) => Kit.text({ id: 'name ' + f.id, title: 'Flow name', value: f.name, off: !edit, onset: (t) => t.trim() && Engine.flow.rename(f.id, t) }), play = (f) => Engine.can('present') && f.title != null && ib('play', 'Present from here', () => Engine.flow.play(f.frame)), remove = (f) => ib('minus', 'Remove flow', () => Engine.flow.stop(f.id));
  const visit = (id) => { Engine.select([id]); Engine.act('zoomSelection'); };
  function flowOf(id, edit) {
    const f = Engine.flow.flows().find((x) => x.frame === id); if (f) return part('Flow starting point', edit && remove(f), h('div', { class: 'prop', key: f.id }, nameField(f, edit), h('div', { class: 'end' }, play(f)))); if (!edit || Engine.parents(id).length) return null;
    const start = () => Engine.flow.start(id); return h('section', { key: 'Flow starting point', class: 'part empty', onclick: start }, h('header', null, h('b', null, 'Flow starting point'), ib('plus', 'Start a flow here', () => {})));
  }
  /** Nothing is chosen: the whole page. */
  function page(edit) {
    const flows = Engine.flow.flows();
    return [part('Flows', null, flows.map((f) => h('div', { class: 'prop', key: f.id }, nameField(f, edit), h('button', { type: 'button', key: 'frame', class: 'visit cut soft', disabled: f.title == null, 'data-tip': f.title == null ? null : 'Go to this frame', onclick: () => visit(f.frame) }, f.title ?? 'Its frame is gone'), h('div', { class: 'end' }, play(f), edit && remove(f)))), !flows.length && note(edit ? 'A flow is where the presentation starts. Choose a frame to start one.' : 'This page has no flows.')),
      part('Interactions', null, note(edit ? 'Choose a layer in a frame and drag the arrow at its side to another frame.' : 'Choose a layer to see what it does.'))];
  }

  function view() {
    if (!Engine.ready()) return null; if (pop) queueMicrotask(() => pop?.redraw());
    const ids = Engine.selection(), edit = Engine.canEdit(), fixed = ids.length && ids.length <= MANY ? Engine.flow.fixed(ids) : null;
    return h('div', { class: 'props scroll grow' }, !ids.length ? page(edit) : ids.length > MANY ? part('Interactions', null, note(`Choose at most ${MANY} layers to see what they do.`)) : [ids.length === 1 && Engine.row(ids[0])?.type === 'frame' && flowOf(ids[0], edit), interactions(ids, edit),
      fixed != null && part('Scrolling', null, h('div', { class: 'prop one', key: 'fixed' }, Kit.check('Fixed when scrolling', fixed, (yes) => Engine.flow.setFixed(ids, yes), { off: !edit })))]);
  }
  const panel = Kit.panel({ name: 'prototype', on: 'file page shapes selection flows rights', view });
  return { ...panel, stop() { pop?.close(); panel.stop(); } };
})();
