// The setup window: install, update, repair and remove. `src-tauri/src/setup` does the work.
(() => {
'use strict';
const $ = (id) => document.getElementById(id);
const tauri = window.__TAURI__;
const invoke = (command, args) => tauri.core.invoke(command, args);

function h(tag, attributes, ...children) {
  const node = document.createElement(tag);
  for (const [name, value] of Object.entries(attributes ?? {})) {
    if (name.startsWith('on')) node.addEventListener(name.slice(2), value);
    else if (value === true) node.setAttribute(name, '');
    else if (value !== false && value != null) node.setAttribute(name, value);
  }
  node.append(...children.flat(Infinity).filter((child) => child != null && child !== false));
  return node;
}
function icon(name) {
  const svg = document.createElementNS('http://www.w3.org/2000/svg', 'svg'), use = document.createElementNS('http://www.w3.org/2000/svg', 'use');
  svg.setAttribute('class', 'icon'); svg.setAttribute('aria-hidden', 'true'); use.setAttribute('href', `#i-${name}`); svg.append(use);
  return svg;
}
const button = (label, className, onclick) => h('button', { type: 'button', class: `btn ${className}`, onclick }, label);
const plural = (count, one) => `${count} ${one}${count === 1 ? '' : 's'}`;
const PARTS = ['App', 'Editor', 'Text engine', 'Figma import', 'Fonts', 'Claude connection', 'Shortcuts'];

/** What the app knows: { mode, version, size_mb, folder, installed, older, options, windows } */
let info = null;
let options = { folder: null, open_files: true, claude: true, autostart: false };
let art = null;
let working = false;

let busy = false;
/** One thing at a time: a second click does nothing while the first one is still being worked on. */
async function once(work) {
  if (busy) return;
  busy = true;
  try {
    await work();
  } catch (error) {
    failed(error);
  } finally {
    busy = false;
  }
}

const quit = () => invoke('setup_quit');
/** What the X does on this page while nothing is being worked on. */
let onClose = quit;
/** The main button of every page is in the same place, so the second click of a double-click would press the next one. */
let shownAt = 0;
$('actions').addEventListener('click', (event) => {
  if (event.detail > 0 && event.timeStamp - shownAt < 450) event.stopPropagation();
}, true);

/** Shows one step. `ink` is the dark stage; `scene` is what the bars do meanwhile. */
function show({ ink, scene, lit, title, lead, body = [], actions, focus = null }) {
  onClose = quit;
  shownAt = performance.now();
  $('frame').classList.toggle('on-ink', ink);
  const look = { stage: ink ? 'ink' : 'paper', ...scene };
  const place = info?.mode === 'apply' ? { view: 38, x: 0.694, y: 0.5 } : { view: 37.5, x: 0.7065, y: 0.4833 };
  if (art) art.show(look);
  else art = Stage.play($('stage'), { ...place, pointer: document.body, ...look });
  [...$('bars').children].forEach((bar, index) => bar.classList.toggle('on', index < lit));
  const heading = h('h1', { tabindex: '-1' }, title);
  $('content').replaceChildren(heading, ...[lead && h('p', { class: 'lead' }, lead), ...body].filter(Boolean));
  $('actions').replaceChildren(...actions.filter(Boolean));
  (focus ?? heading).focus();
}

// ---------- installing ----------

function welcome() {
  const go = button('Set up', 'primary', choose);
  show({
    ink: true, scene: { scene: 'idle' }, lit: 0, focus: go,
    title: 'Design files that stay yours', lead: 'A design studio for your computer and your own server.',
    actions: [button('Read the license', 'quiet', readLicense), go],
  });
}

function olderFound() {
  const older = info.older, same = older.version === info.version;
  const go = same ? button('Repair', 'primary', install) : button('Update', 'primary', install);
  show({
    ink: true, scene: { scene: 'update', from: 0 }, lit: same ? 7 : 3, focus: go,
    title: same ? 'This version is already here' : 'Update what you have',
    lead: same ? 'A repair puts every part back in place. Your workspaces, sign-ins and local files stay as they are.' : 'Your workspaces, sign-ins and local files stay as they are.',
    body: [!same && h('div', { class: 'versions' }, h('div', null, h('span', null, 'Installed'), h('strong', null, older.version)), icon('arrow'), h('div', null, h('span', null, 'This one'), h('strong', null, info.version)))],
    actions: [same && button('Open the studio', 'quiet', () => finish(false)), go],
  });
}

function newerFound() {
  const go = button('Open the studio', 'primary', () => finish(false));
  show({
    ink: true, scene: { scene: 'idle' }, lit: 7, focus: go, title: 'You have a newer version',
    lead: `Version ${info.older.version} is installed. This installer brings ${info.version}, so there is nothing to do.`,
    actions: [button('Close', 'quiet', quit), go],
  });
}

function choose() {
  const row = (symbol, title, text, control, tag = 'label') => h(tag, { class: 'option' }, icon(symbol), h('div', null, h('strong', null, title), text), control);
  const toggle = (name) => h('input', { type: 'checkbox', role: 'switch', class: 'switch', checked: options[name], onchange: (event) => { options[name] = event.target.checked; } });
  const folder = h('small');
  const paint = () => { folder.textContent = options.folder ?? 'Only for you, no administrator needed'; folder.title = options.folder ?? info.folder; };
  const pick = async () => {
    try {
      const path = await tauri.dialog.open({ directory: true, multiple: false, title: 'Folder for NXT-G Creative Studio', defaultPath: options.folder ?? undefined });
      if (typeof path === 'string') options.folder = await invoke('setup_folder', { path });
      paint();
    } catch (error) {
      folder.textContent = String(error);
    }
  };
  paint();
  const go = button('Install', 'primary', install);
  show({
    ink: false, scene: { scene: 'install', at: 0.27 }, lit: 1, focus: go, title: 'Make it yours',
    body: [h('div', { class: 'options' },
      row('folder', 'Folder', folder, h('button', { type: 'button', class: 'link', onclick: pick }, 'Change'), 'div'),
      row('file', 'Open .fig files with this app', h('small', null, 'Double-click a file to import it'), toggle('open_files')),
      row('sparkle', 'Connect Claude', h('small', null, 'Lets Claude draw in your open files'), toggle('claude')),
      row('computer', 'Start with Windows', h('small', null, 'Ready in the background after you sign in'), toggle('autostart')))],
    actions: [h('span', { class: 'muted' }, `Needs ${info.size_mb} MB`), button('Back', 'quiet', back), go],
  });
}

const back = () => { if (!busy) begin(); };

function stillOpen(windows) {
  const go = button('Close it and continue', 'primary', () => once(async () => {
    for (const node of $('actions').children) node.setAttribute('aria-disabled', 'true');
    go.textContent = 'Closing';
    await invoke('setup_close_app');
    await work();
  }));
  show({
    ink: false, scene: { scene: 'connect', at: 0.28 }, lit: 6, focus: go, title: 'The app is still open',
    lead: 'It has to be closed for a moment. Nothing has been changed so far.',
    body: [h('div', { class: 'problem' }, icon('warn'), h('span', null, windows > 0 ? `${plural(windows, 'window')} will close. Let Penpot finish saving first.` : 'It is running in the background, next to the clock.'))],
    actions: [button('Back', 'quiet', back), go],
  });
}

const install = () => once(async () => {
  const windows = await invoke('setup_running');
  if (windows !== null) stillOpen(windows);
  else await work();
});

let rows = [], timeLeft = null, cancel = null, startedAt = 0;

async function work() {
  working = true;
  startedAt = performance.now();
  rows = PARTS.map((name, index) => {
    const state = h('code');
    const row = h('li', null, h('i'), h('span', null, name), state);
    row.style.setProperty('--part', getComputedStyle(document.documentElement).getPropertyValue(['--ochre', '--rose', '--brick', '', '--plum', '--steel', '--moss'][index] || '--none') || '#EFEBE1');
    return { row, state };
  });
  timeLeft = h('span', { class: 'muted', role: 'status' }, 'Less than a minute');
  cancel = button('Cancel', 'quiet', () => { cancel.setAttribute('aria-disabled', 'true'); invoke('setup_cancel'); });
  show({
    ink: true, scene: { scene: 'install', at: 0 }, lit: 0, title: info.older ? 'Updating' : 'Installing',
    body: [h('ul', { class: 'parts' }, rows.map((r) => r.row))],
    actions: [timeLeft, cancel],
  });
  try {
    const result = await invoke('setup_install', { options });
    progress({ part: 7, share: 0, total: 1 });
    done(result);
  } catch (error) {
    if (String(error).startsWith('CANCELLED')) begin();
    else failed(error);
  } finally {
    working = false;
  }
}

/** `part` is the one at work (0 to 6), `share` how much of it is done, `total` everything together. */
function progress({ part, share, total }) {
  // The files are in place. From here on there is no way back, only a few seconds more.
  if (part >= 6) cancel?.remove();
  rows.forEach(({ row, state }, index) => {
    row.className = index < part ? 'done' : index === part ? 'now' : '';
    if (index < part) { if (!state.firstElementChild) state.replaceChildren(icon('check')); }
    else state.textContent = index === part ? `${Math.floor(share * 100)}%` : '';
  });
  [...$('bars').children].forEach((bar, index) => bar.classList.toggle('on', index < (info.mode === 'apply' ? Math.floor(total * 7 + 0.001) : part)));
  art.progress(info.mode === 'uninstall' ? 1 - total : total);
  const seconds = (performance.now() - startedAt) / 1000, left = total > 0.05 ? (seconds / total) * (1 - total) : 0;
  if (timeLeft) timeLeft.textContent = left > 60 ? `About ${Math.ceil(left / 60)} minutes` : 'Less than a minute';
}

function done(result) {
  const shortcut = h('input', { type: 'checkbox', checked: true });
  const go = button('Open the studio', 'primary', () => finish(shortcut.checked));
  show({
    ink: false, scene: { scene: 'install', from: 1 }, lit: 7, focus: go, title: 'All seven parts are in place',
    lead: 'New versions arrive inside the app. You will not need this installer again.',
    body: result?.notes?.length ? [h('div', { class: 'problem calm' }, icon('info'), h('span', null, result.notes.join(' ')))] : [],
    actions: [h('label', { class: 'tick' }, shortcut, 'Add a shortcut to the desktop'), h('span', { class: 'muted' }), go],
  });
  onClose = () => invoke('setup_finish', { shortcut: shortcut.checked, open: false });
  if (matchMedia('(prefers-reduced-motion: no-preference)').matches) setTimeout(() => art.show({ scene: 'idle', stage: 'paper' }), 900);
}

const finish = (shortcut) => once(() => invoke('setup_finish', { shortcut, open: true }));

function failed(error) {
  const reason = String(error?.message ?? error), text = reason.replace(/^[A-Z_]+: /, '').replace(/([^.!?])$/, '$1.');
  // Everything is installed, and only its first start did not work.
  const notOpened = reason.startsWith('NOT_OPENED');
  const copy = button('Copy details', 'quiet', async () => {
    const details = await invoke('setup_details', { error: String(error) }).catch(() => String(error));
    await navigator.clipboard.writeText(details).then(() => { copy.textContent = 'Copied'; }, () => {});
  });
  const open = notOpened || info?.mode === 'apply';
  const again = open ? button('Open the studio', 'primary', () => finish(false)) : info ? button('Try again', 'primary', back) : button('Close', 'primary', quit);
  show({
    ink: false, scene: { scene: 'connect', at: 0.28 }, lit: 0, focus: again, title: 'That did not work',
    lead: notOpened ? 'The studio is installed, but it could not be opened.' : info?.mode === 'uninstall' ? 'Some parts could not be removed.' : 'Everything was put back the way it was.',
    body: [h('div', { class: 'problem', role: 'alert' }, icon('warn'), h('span', null, text))],
    actions: [copy, again],
  });
}

// ---------- removing ----------

function removeAsk() {
  const all = h('input', { type: 'checkbox' });
  // It closes the application first.
  const go = button('Remove', 'primary', () => once(() => remove(all.checked)));
  const keep = button('Keep it', 'quiet', () => { if (!busy) quit(); });
  show({
    ink: false, scene: { scene: 'install', at: 1 }, lit: 7, focus: keep, title: 'Remove the studio?',
    lead: 'The program leaves this computer. Designs on your servers are not touched.',
    body: [h('label', { class: 'tick keep' }, all, h('span', null, 'Also delete my data on this computer', h('small', null, 'Workspaces, sign-ins and the designs of the offline studio. This cannot be undone.')))],
    actions: [keep, go],
  });
}

async function remove(everything) {
  working = true;
  startedAt = performance.now();
  rows = [];
  timeLeft = null;
  show({ ink: false, scene: { scene: 'install', at: 1 }, lit: 7, title: 'Taking it apart', lead: 'This takes a few seconds.', actions: [] });
  try {
    await invoke('setup_uninstall', { everything });
    show({
      ink: false, scene: { scene: 'install', at: 0 }, lit: 0, title: 'It is gone',
      lead: everything ? 'The program and its data were removed from this computer.' : 'The program was removed. Your workspaces and offline designs are kept for the next time.',
      actions: [button('Close', 'primary', quit)],
    });
  } catch (error) {
    failed(error);
  } finally {
    working = false;
  }
}

// ---------- the small window of an update ----------

async function apply() {
  document.body.classList.add('small');
  show({ ink: true, scene: { scene: 'update', at: 0 }, lit: 0, title: `Updating to ${info.version.replace(/\.0$/, '')}`, lead: 'Your files stay where they are.', actions: [] });
  working = true;
  startedAt = performance.now();
  try {
    await invoke('setup_apply');
  } catch (error) {
    failed(error);
  } finally {
    working = false;
  }
}

// ---------- window ----------

async function readLicense() {
  $('license-text').textContent = await invoke('setup_license');
  $('license').showModal();
  $('license-text').scrollTop = 0;
}
$('license-close').addEventListener('click', () => $('license').close());

$('minimize').addEventListener('click', () => tauri.window.getCurrentWindow().minimize());
$('close').addEventListener('click', () => (working ? invoke('setup_cancel') : onClose()));
document.addEventListener('contextmenu', (event) => event.preventDefault());

function begin() {
  if (info.mode === 'uninstall') return removeAsk();
  if (info.mode === 'apply') return apply();
  if (!info.older) return welcome();
  return info.older.newer ? newerFound() : olderFound();
}

async function start() {
  await tauri.event.listen('setup://progress', (event) => progress(event.payload));
  info = await invoke('setup_info');
  options = { ...options, ...info.options };
  await document.fonts.ready;
  begin();
  invoke('setup_ready');
}
start().catch((error) => failed(error));
})();
