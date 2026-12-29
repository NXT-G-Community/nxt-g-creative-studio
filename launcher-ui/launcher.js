// The launcher: workspaces, .fig import, Claude, settings and updates.
(() => {
'use strict';

const $ = (id) => document.getElementById(id);
const tauri = window.__TAURI__;
const invoke = (command, args) => tauri.core.invoke(command, args);

// ---------- DOM helpers ----------

/** Builds an element. String children become text nodes, so data is never parsed as HTML. */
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

function icon(name, className = '') {
  const svg = document.createElementNS('http://www.w3.org/2000/svg', 'svg');
  svg.setAttribute('class', `icon ${className}`.trim());
  svg.setAttribute('aria-hidden', 'true');
  const use = document.createElementNS('http://www.w3.org/2000/svg', 'use');
  use.setAttribute('href', `#i-${name}`);
  svg.append(use);
  return svg;
}

const button = (label, className, onclick, iconName) => h('button', { type: 'button', class: `btn ${className}`, onclick }, iconName && icon(iconName), label);

/** A disabled button would drop the keyboard focus, so busy buttons stay focusable and ignore clicks. */
function setBusy(node, busy) {
  if (busy) node.setAttribute('aria-disabled', 'true');
  else node.removeAttribute('aria-disabled');
}
const isBusy = (node) => node.getAttribute('aria-disabled') === 'true';

function setText(node, text) {
  if (node.textContent !== text) node.textContent = text;
}

// ---------- text helpers ----------

const numbers = new Intl.NumberFormat('en');
const plural = (count, one, many = `${one}s`) => `${numbers.format(count)} ${count === 1 ? one : many}`;
const relativeTime = new Intl.RelativeTimeFormat('en', { numeric: 'auto' });
const fullTime = new Intl.DateTimeFormat('en', { dateStyle: 'medium', timeStyle: 'short' });
const isMac = /mac/i.test(navigator.platform);
const modifier = isMac ? '⌘' : 'Ctrl+';

const baseName = (path) => path.split(/[\\/]/).pop() || path;

/** Keeps the separator of a root folder: "C:" alone is not the same folder as "C:\". */
function folderOf(path) {
  const folder = path.slice(0, path.length - baseName(path).length);
  return /^([a-z]:)?[\\/]$/i.test(folder) ? folder : folder.slice(0, -1);
}

function timeAgo(value) {
  const time = Date.parse(value ?? '');
  if (Number.isNaN(time)) return { text: 'Not opened yet', title: '' };
  const seconds = Math.min(0, (time - Date.now()) / 1000);
  const steps = [['year', 31536000], ['month', 2592000], ['week', 604800], ['day', 86400], ['hour', 3600], ['minute', 60]];
  const step = steps.find(([, size]) => -seconds >= size);
  return {
    text: step ? relativeTime.format(Math.trunc(seconds / step[1]), step[0]) : 'just now',
    title: `Last opened ${fullTime.format(time)}`,
  };
}

function addressOf(url) {
  try {
    const parsed = new URL(url);
    return parsed.host + (parsed.pathname === '/' ? '' : parsed.pathname.replace(/\/$/, ''));
  } catch {
    return url ?? '';
  }
}

const sentence = (text) => text.charAt(0).toUpperCase() + text.slice(1);

const isHexColor = (value) => /^#[0-9a-f]{6}$/i.test(value ?? '');

/** Every workspace has a colored bar, like the rows of the logo. */
function paintMark(mark, color) {
  mark.style.setProperty('--accent-color', isHexColor(color) ? color : '#918E86');
}

// ---------- errors ----------

const ERROR_TEXT = new Map([
  ['WORKSPACE_NOT_FOUND', 'This workspace is no longer in the list.'],
  ['INVALID_INPUT', 'A value was not accepted.'],
  ['FIG_UNSUPPORTED', 'The file could not be read as a Figma design. It may be damaged, or saved in a format this app does not know yet.'],
  ['OFFLINE_ENGINE', 'The offline studio reported a problem.'],
  ['PROXY', 'The local proxy for this workspace did not start.'],
  ['IO', 'A file or folder could not be read or written.'],
  ['JSON', 'Saved data could not be read.'],
  ['DATABASE', 'The offline database reported a problem.'],
]);
const OS_ERROR_TEXT = new Map([
  [2, 'The file or folder does not exist. It may have been moved or deleted.'],
  [3, 'The folder does not exist. It may have been moved or deleted.'],
  [5, 'The system refused access to the file or folder.'],
  [13, 'The system refused access to the file or folder.'],
  [28, 'The disk is full.'],
  [32, 'Another program is using the file. Close it there and try again.'],
  [112, 'The disk is full.'],
]);

/** Commands fail with a string "CODE: text". */
function describeError(error) {
  const raw = (typeof error === 'string' ? error : error?.message) || String(error);
  const match = /^([A-Z][A-Z_]+): ([\s\S]+)$/.exec(raw);
  if (!match || !ERROR_TEXT.has(match[1])) return { code: null, message: 'The app reported an unexpected problem.', detail: raw };
  const [, code, detail] = match;
  const osError = code === 'IO' && /\(os error (\d+)\)/.exec(detail);
  return { code, message: (osError && OS_ERROR_TEXT.get(Number(osError[1]))) || ERROR_TEXT.get(code), detail };
}

function errorNote(title, error, ...actions) {
  const { message, detail } = describeError(error);
  return h('div', { class: 'note', 'data-tone': 'bad', role: 'alert' }, icon('error'),
    h('div', null, h('strong', null, title), h('p', null, message), h('p', { class: 'detail' }, detail), actions.length > 0 && h('div', null, actions)));
}

function note(tone, title, ...lines) {
  const symbol = { ok: 'check', warn: 'warn', bad: 'error' }[tone] ?? 'info';
  return h('div', { class: 'note', 'data-tone': tone }, icon(symbol), h('div', null, h('strong', null, title), lines.filter(Boolean).map((line) => h('p', null, line))));
}

// ---------- toasts ----------

const openDialogs = () => [...document.querySelectorAll('dialog[open]')];

/** Everything outside a modal dialog is inert, so the toasts and the window buttons move into the topmost dialog while one is open. */
function placeOnTop(node) {
  const host = openDialogs().at(-1) ?? document.body;
  if (node.parentNode !== host) host.append(node);
  if (node.matches(':popover-open')) node.hidePopover();
  node.showPopover();
}
const placeToasts = () => placeOnTop($('toasts'));

function toast(tone, title, { text, detail } = {}) {
  placeToasts();
  const symbol = { ok: 'check', warn: 'warn', bad: 'error' }[tone] ?? 'info';
  const item = h('div', { class: 'toast', 'data-tone': tone, role: tone === 'bad' ? 'alert' : null }, icon(symbol),
    h('div', null, h('strong', null, title), text && h('p', null, text), detail && h('p', { class: 'detail' }, detail)),
    h('button', { type: 'button', class: 'icon-btn', 'aria-label': 'Dismiss', onclick: () => item.remove() }, icon('x')));
  while ($('toasts').childElementCount > 3) $('toasts').firstElementChild.remove();
  $('toasts').append(item);
  // Problems stay until they are dismissed.
  if (tone === 'ok' || tone === 'info') setTimeout(() => item.remove(), 7000);
}

function toastError(title, error) {
  const { message, detail } = describeError(error);
  toast('bad', title, { text: message, detail });
}

function openDialog(dialog) {
  dialog.showModal();
  placeOnTop($('window-bar'));
  if ($('toasts').childElementCount > 0) placeToasts();
}

for (const dialog of document.querySelectorAll('dialog')) {
  dialog.addEventListener('close', () => {
    if (dialog.contains($('window-bar'))) placeOnTop($('window-bar'));
    if (dialog.contains($('toasts'))) placeToasts();
    startWaitingImports();
    if (offerWaiting && !installing && settings.update?.state === 'ready') offerUpdate();
  });
}

// ---------- popovers ----------

function placePopover(popover, anchor) {
  if (!popover.matches(':popover-open')) popover.showPopover();
  const { width, height } = popover.getBoundingClientRect();
  // A point (context menu) opens to the right, a button aligns with its right edge.
  const start = anchor.width > 0 ? anchor.right - width : anchor.left;
  const left = Math.min(Math.max(12, start), innerWidth - width - 12);
  const below = anchor.bottom + 6;
  const top = below + height <= innerHeight - 8 ? below : Math.max(44, anchor.top - height - 6);
  popover.style.left = `${left}px`;
  popover.style.top = `${top}px`;
}

window.addEventListener('resize', () => [$('menu'), $('mcp-panel')].forEach((p) => p.matches(':popover-open') && p.hidePopover()));

let menuOwner = null;
/** A press on the owner of an open popover closes it; the click that follows must not open it again. */
let pressedOwner = null;
document.addEventListener('pointerdown', (event) => {
  const owner = $('menu').matches(':popover-open') ? menuOwner : $('mcp-panel').matches(':popover-open') ? $('mcp-more') : null;
  pressedOwner = owner?.contains(event.target) ? owner : null;
}, true);

function onToggle(owner, open) {
  owner.addEventListener('click', () => {
    if (pressedOwner !== owner) open();
    pressedOwner = null;
  });
}

function openMenu(owner, label, items, anchor = owner.getBoundingClientRect()) {
  const menu = $('menu');
  if (menu.matches(':popover-open')) menu.hidePopover();
  menuOwner?.setAttribute('aria-expanded', 'false');
  menu.replaceChildren(...items.map((item) => item === null ? h('hr', { role: 'separator' }) : h('button', {
    type: 'button', role: 'menuitem', tabindex: '-1', class: item.destructive ? 'destructive' : null,
    onclick: () => {
      // Dialogs return the focus to where it was, so it has to leave the menu first.
      menu.hidePopover();
      owner.focus();
      item.run();
    },
  }, icon(item.icon), item.label)));
  menu.setAttribute('aria-label', label);
  menuOwner = owner;
  owner.setAttribute('aria-expanded', 'true');
  placePopover(menu, anchor);
  menu.querySelector('button').focus();
}

$('menu').addEventListener('toggle', (event) => {
  if (event.newState === 'closed') menuOwner?.setAttribute('aria-expanded', 'false');
});
$('menu').addEventListener('keydown', (event) => {
  const items = [...$('menu').querySelectorAll('button')];
  const at = items.indexOf(document.activeElement);
  const target = { ArrowDown: items[(at + 1) % items.length], ArrowUp: items.at(at - 1), Home: items[0], End: items.at(-1) }[event.key];
  if (target) {
    event.preventDefault();
    target.focus();
  } else if (event.key === 'Tab') {
    event.preventDefault();
    $('menu').hidePopover();
    menuOwner?.focus();
  }
});

// ---------- confirmation dialog ----------

/**
 * Resolves to true when the action was confirmed and finished. With `run`, the dialog stays open
 * until the work is done and shows its error.
 */
function confirmAction({ title, text, confirm, cancel = 'Cancel', danger = false, option = null, run = null, failure = '' }) {
  const dialog = $('confirm-dialog');
  const ok = $('confirm-ok');
  setText($('confirm-title'), title);
  $('confirm-text').replaceChildren(...text.map((line) => h('p', null, line)));
  $('confirm-option').hidden = !option;
  if (option) {
    setText($('confirm-option-label'), option.label);
    setText($('confirm-option-hint'), option.hint);
    $('confirm-check').checked = option.checked;
  }
  $('confirm-error').replaceChildren();
  setText($('confirm-cancel'), cancel);
  ok.replaceChildren(confirm);
  ok.className = `btn ${danger ? 'danger' : 'primary'}`;
  setBusy(ok, false);

  return new Promise((resolve) => {
    let confirmed = false;
    ok.onclick = async () => {
      if (isBusy(ok)) return;
      if (run) {
        setBusy(ok, true);
        setBusy($('confirm-cancel'), true);
        ok.replaceChildren(icon('spinner', 'spin'), confirm);
        $('confirm-error').replaceChildren();
        try {
          await run($('confirm-check').checked);
        } catch (error) {
          $('confirm-error').replaceChildren(errorNote(failure, error));
          ok.replaceChildren(confirm);
          return;
        } finally {
          setBusy(ok, false);
          setBusy($('confirm-cancel'), false);
        }
      }
      confirmed = true;
      dialog.close();
    };
    $('confirm-cancel').onclick = () => isBusy(ok) || dialog.close();
    dialog.addEventListener('close', () => resolve(confirmed), { once: true });
    openDialog(dialog);
    $('confirm-cancel').focus();
  });
}

/** Escape must not close a dialog while its work is running. */
function blockEscape(dialog, isBlocked) {
  dialog.addEventListener('keydown', (event) => {
    if (event.key === 'Escape' && isBlocked()) event.preventDefault();
  });
  dialog.addEventListener('cancel', (event) => {
    if (isBlocked()) event.preventDefault();
  });
}
blockEscape($('confirm-dialog'), () => isBusy($('confirm-ok')));

// ---------- server health ----------

const MAX_CHECKS = 4;
const STALE_AFTER = 120_000;
/** id -> { signature, ticket, checking, result, error, at } */
const health = new Map();
const waitingChecks = [];
let runningChecks = 0;

const signatureOf = (w) => JSON.stringify([w.server_url, Object.entries(w.custom_headers).sort()]);

const HEALTH = new Map([
  ['online', { tone: 'ok', label: 'Online' }],
  ['degraded', { tone: 'warn', label: 'Not ready', hint: 'Backend is starting' }],
  ['auth-wall', { tone: 'info', label: 'Sign-in required', hint: 'Sign in after opening' }],
  ['not-penpot', { tone: 'bad', label: 'Not a Penpot server', hint: 'Check the address' }],
  ['tls-error', { tone: 'bad', label: 'Certificate problem', hint: 'Not trusted' }],
  ['offline', { tone: 'bad', label: 'No answer', hint: 'Check the network' }],
]);
const healthOf = (status) => HEALTH.get(status) ?? { tone: 'idle', label: 'Unknown', hint: `Status “${status}”` };
const NEEDS_CONFIRMATION = new Set(['offline', 'tls-error', 'not-penpot']);

/** The health result in plain words: what happened, and what to do about it. */
function explainHealth(result) {
  const penpot = result.version ? `Penpot ${result.version}` : 'Penpot';
  const time = result.latency_ms == null ? '' : ` in ${numbers.format(result.latency_ms)} ms`;
  const detail = result.detail ? ` (${result.detail})` : '';
  switch (result.status) {
    case 'online':
      return [`Connected to ${penpot}`, `The server answered${time}.`];
    case 'degraded':
      return [`${penpot} was found, but it is not ready`, `The page answered${time}, but the backend did not. It may still be starting. You can save this workspace and open it in a minute.`];
    case 'auth-wall':
      return ['A sign-in page protects this server', `The request was stopped before it reached Penpot${detail}. This is normal with company single sign-on: save the workspace, then sign in inside its window. If your access proxy uses a service token, add it under Custom HTTP headers.`];
    case 'not-penpot':
      return ['This address does not lead to Penpot', `Something answered${time}, but it is not a Penpot server${detail}. Check the address, the port and the path.`];
    case 'tls-error':
      return ['The certificate of this server is not trusted', `The connection was stopped to protect your login. If your company uses its own certificate authority, install its certificate in the operating system, then test again.${detail && ` Reported problem: ${result.detail}`}`];
    case 'offline':
      return ['The server did not answer', `Check the spelling of the address, your network or VPN, and that the server is running.${detail && ` Reported problem: ${result.detail}`}`];
    default:
      return [healthOf(result.status).label, `The app reported the status “${result.status}”${detail}.`];
  }
}

const INSECURE_TEXT = 'This address uses plain HTTP. Your password and designs travel unencrypted over the network. Use https:// if the server offers it.';

function checkWorkspace(workspace) {
  if (!workspace.server_url) return;
  const previous = health.get(workspace.id);
  const signature = signatureOf(workspace);
  const entry = { signature, checking: true, result: previous?.signature === signature ? previous.result : null, error: null, at: 0 };
  health.set(workspace.id, entry);
  waitingChecks.push({ id: workspace.id, entry, url: workspace.server_url, customHeaders: workspace.custom_headers });
  updateCard(workspace.id);
  runChecks();
}

function runChecks() {
  while (runningChecks < MAX_CHECKS && waitingChecks.length > 0) {
    const { id, entry, url, customHeaders } = waitingChecks.shift();
    if (health.get(id) !== entry) continue;
    runningChecks += 1;
    invoke('check_server_health', { url, customHeaders })
      .then((result) => { entry.result = result; }, (error) => { entry.result = null; entry.error = error; })
      .then(() => {
        runningChecks -= 1;
        entry.checking = false;
        entry.at = Date.now();
        updateCard(id);
        runChecks();
      });
  }
  const busy = runningChecks > 0 || waitingChecks.length > 0;
  setBusy($('refresh'), busy);
  $('refresh').querySelector('.icon').classList.toggle('spin', busy);
}

// ---------- workspace list ----------

const SEARCH_FROM = 7;
const list = { items: [], active: null, open: new Map(), loaded: false, ticket: 0 };
const cards = new Map();
const opening = new Set();
const findWorkspace = (id) => list.items.find((w) => w.id === id);

async function loadWorkspaces() {
  const ticket = ++list.ticket;
  try {
    const data = await invoke('list_workspaces');
    if (ticket !== list.ticket) return;
    list.items = data.workspaces;
    list.active = data.active_workspace_id;
    list.open = new Map(Object.entries(data.open_windows));
    list.loaded = true;
    $('load-error').replaceChildren();
    if (data.damaged_copy) {
      $('load-error').replaceChildren(note('warn', 'The workspace list was damaged',
        'Entries that could not be read are missing below. The original file was kept:', data.damaged_copy));
    }
  } catch (error) {
    if (ticket !== list.ticket) return;
    $('load-error').replaceChildren(errorNote('The workspace list could not be loaded', error, button('Try again', 'small', loadWorkspaces)));
  }
  renderList();
  for (const workspace of list.items) {
    if (health.get(workspace.id)?.signature !== signatureOf(workspace)) checkWorkspace(workspace);
  }
}

function renderList() {
  const ids = new Set(list.items.map((w) => w.id));
  for (const [id, card] of cards) {
    if (ids.has(id)) continue;
    card.root.remove();
    cards.delete(id);
    health.delete(id);
  }
  const query = $('search').value.trim().toLowerCase();
  const searchable = list.items.length >= SEARCH_FROM || query !== '';
  let shown = 0;
  list.items.forEach((workspace, index) => {
    let card = cards.get(workspace.id);
    if (!card) {
      card = createCard(workspace.id);
      cards.set(workspace.id, card);
    }
    if ($('cards').children[index] !== card.root) $('cards').insertBefore(card.root, $('cards').children[index] ?? null);
    updateCard(workspace.id);
    const matches = `${workspace.name} ${workspace.server_url ?? ''}`.toLowerCase().includes(query);
    card.root.hidden = !matches;
    shown += matches ? 1 : 0;
  });

  const total = list.items.length;
  setText($('count'), total === 0 ? '' : query ? `${shown} of ${total} workspaces` : plural(total, 'workspace'));
  $('search-box').hidden = !searchable;
  $('refresh').hidden = !list.items.some((w) => w.server_url);
  $('no-match').hidden = !(query && shown === 0);
  setText($('no-match'), `No workspace matches “${$('search').value.trim()}”.`);
  const more = [
    list.loaded && !query && addCard,
    list.loaded && !query && !list.items.some((w) => w.is_local_offline) && offlineCard,
  ];
  [addCard, offlineCard].forEach((card) => { card.hidden = !more.includes(card); });
  $('cards').append(addCard, offlineCard);
}

/** The dashed cards after the workspaces. */
const extraCard = (id, symbol, title, text, run) => {
  const node = h('button', { type: 'button', class: 'add-card', id, onclick: () => isBusy(node) || run() }, icon(symbol), h('strong', null, title), h('span', null, text));
  return h('li', { hidden: true }, node);
};
const addCard = extraCard('add-card', 'plus', 'Add workspace', 'Your own server, or a team that invited you', () => openForm());
const offlineCard = extraCard('offline', 'computer', 'Work offline', 'Designs stay on this computer, no server needed', () => openOffline());

function createCard(id) {
  const mark = h('span', { class: 'mark', 'aria-hidden': 'true' });
  const open = h('button', { type: 'button', class: 'card-open', 'aria-describedby': `host-${id} status-${id}`, onclick: () => openWorkspace(id) });
  const host = h('div', { class: 'host', id: `host-${id}` });
  const key = h('kbd', { 'aria-hidden': 'true' });
  const menu = h('button', { type: 'button', class: 'icon-btn', 'aria-haspopup': 'menu', 'aria-expanded': 'false' }, icon('dots'));
  onToggle(menu, () => openCardMenu(id));
  const status = h('span', { class: 'badge', id: `status-${id}` });
  const root = h('li', {
    class: 'card',
    oncontextmenu: (event) => {
      event.preventDefault();
      const show = () => openCardMenu(id, new DOMRect(event.clientX, event.clientY, 0, 0));
      // Linux sends this event on press; the release would close the menu again at once.
      if (event.buttons === 0) show();
      else window.addEventListener('pointerup', () => setTimeout(show), { once: true });
    },
  }, mark, open, host, h('div', { class: 'card-tools' }, menu), h('div', { class: 'card-foot' }, status, key));
  return { root, mark, open, host, key, menu, status };
}

/** `badge`: tone, label, short hint, and the full explanation for the tooltip. */
function cardStatus(workspace) {
  if (workspace.is_local_offline) return { tone: 'ok', label: 'Ready', hint: '', title: 'No network needed' };
  const entry = health.get(workspace.id);
  if (!entry || (entry.checking && !entry.result)) return { tone: 'idle', label: 'Checking', hint: '', title: '', checking: true };
  if (entry.error) {
    const { message, detail } = describeError(entry.error);
    return { tone: 'bad', label: 'Check failed', hint: '', title: `${message} ${detail}` };
  }
  const { result } = entry;
  const { tone, label, hint } = healthOf(result.status);
  const speed = result.latency_ms == null ? null : `${numbers.format(result.latency_ms)} ms`;
  return {
    tone, label, checking: entry.checking,
    hint: hint ?? [result.version, speed].filter(Boolean).join(' · '),
    title: explainHealth(result).join('. '),
  };
}

function updateCard(id) {
  const [card, workspace] = [cards.get(id), findWorkspace(id)];
  if (!card || !workspace) return;
  const index = list.items.indexOf(workspace);
  paintMark(card.mark, workspace.accent_color);
  setText(card.open, workspace.name);
  card.menu.setAttribute('aria-label', `Actions for ${workspace.name}`);
  card.key.hidden = index > 8;
  setText(card.key, `${modifier}${index + 1}`);

  const status = cardStatus(workspace);
  const insecure = health.get(id)?.result?.insecure;
  card.host.replaceChildren(...[
    h('span', { title: workspace.server_url }, workspace.is_local_offline ? 'On this computer' : addressOf(workspace.server_url)),
    insecure && h('span', { title: INSECURE_TEXT }, icon('unlock'), h('span', { class: 'sr' }, 'Not encrypted')),
  ].filter(Boolean));

  const windows = list.open.get(id) ?? 0;
  const isActive = windows > 0 && list.active === id;
  const problem = status.tone === 'bad' || status.tone === 'warn';
  const { text, title } = timeAgo(workspace.last_opened);
  // An open window says more than the server check, unless the check found a problem.
  const label = opening.has(id) ? 'Opening' : problem ? status.label : windows > 0 ? `${plural(windows, 'window')} open` : status.label;
  card.root.classList.toggle('is-active', isActive);
  card.root.classList.toggle('is-away', status.tone === 'bad' && windows === 0);
  card.root.title = [workspace.name, title || text, isActive && 'Used last. Claude works in it.'].filter(Boolean).join('\n');
  card.status.dataset.tone = status.tone;
  card.status.title = [status.hint, status.title].filter(Boolean).join('\n');
  card.status.replaceChildren(status.checking || opening.has(id) ? icon('spinner', 'spin') : h('span', { class: 'dot' }), label,
    ...(problem && status.hint ? [h('span', null, `· ${status.hint}`)] : []));
}

async function openWorkspace(id) {
  const workspace = findWorkspace(id);
  if (!workspace || opening.has(id)) return;
  opening.add(id);
  updateCard(id);
  try {
    await invoke('open_workspace', { workspaceId: id });
  } catch (error) {
    toastError(`“${workspace.name}” could not be opened`, error);
  }
  opening.delete(id);
  await loadWorkspaces();
}

async function openOffline() {
  if (isBusy($('offline'))) return;
  setBusy($('offline'), true);
  try {
    await invoke('open_offline_studio');
  } catch (error) {
    toastError('The offline studio could not be opened', error);
  }
  setBusy($('offline'), false);
  // The entry is created before its window opens, so it can exist even after an error.
  await loadWorkspaces();
}

function openCardMenu(id, anchor) {
  const workspace = findWorkspace(id);
  const card = cards.get(id);
  if (!workspace || !card) return;
  openMenu(card.menu, `Actions for ${workspace.name}`, [
    { icon: 'window', label: 'Open', run: () => openWorkspace(id) },
    { icon: 'edit', label: 'Edit…', run: () => openForm(workspace) },
    ...(workspace.server_url ? [{ icon: 'refresh', label: 'Check connection', run: () => checkWorkspace(workspace) }] : []),
    null,
    { icon: 'signout', label: 'Sign out and clear session…', run: () => clearSession(workspace) },
    { icon: 'trash', label: 'Delete…', destructive: true, run: () => deleteWorkspace(workspace) },
  ], anchor);
}

const closesWindows = (workspace) => list.open.has(workspace.id) ? 'Its open windows close. Changes that Penpot has not saved yet are lost.' : null;

async function clearSession(workspace) {
  const done = await confirmAction({
    title: `Sign out of “${workspace.name}”?`,
    text: workspace.is_local_offline
      ? ['This deletes the browser data of the offline studio: its cache and view settings. Your offline design files are kept.', closesWindows(workspace)].filter(Boolean)
      : [`This deletes the login, cookies, cached files and view settings that this computer keeps for ${addressOf(workspace.server_url)}. You have to sign in again.`, 'Designs on the server and other workspaces are not affected.', closesWindows(workspace)].filter(Boolean),
    confirm: 'Sign out and clear', danger: true, failure: 'The session data could not be cleared',
    run: () => invoke('clear_workspace_data', { workspaceId: workspace.id }),
  });
  await loadWorkspaces();
  if (done) toast('ok', `Session of “${workspace.name}” cleared`);
}

async function deleteWorkspace(workspace) {
  const index = list.items.indexOf(findWorkspace(workspace.id));
  const done = await confirmAction({
    title: `Delete “${workspace.name}”?`,
    text: [
      workspace.is_local_offline
        ? 'This removes the entry from the list. Your offline design files stay on this computer and are there again when you open the offline studio the next time.'
        : `This removes ${addressOf(workspace.server_url)} from the list, with its label and custom headers. Designs on the server are not affected.`,
      closesWindows(workspace),
    ].filter(Boolean),
    option: { label: 'Also clear session and cache', hint: 'Deletes its login, cookies and cached files. Otherwise they stay in the data folder of this app.', checked: true },
    confirm: 'Delete workspace', danger: true, failure: 'The workspace could not be deleted',
    run: (clearData) => invoke('delete_workspace', { workspaceId: workspace.id, clearData }),
  });
  await loadWorkspaces();
  if (!done) return;
  toast('ok', `“${workspace.name}” was deleted`);
  const next = list.items[Math.min(index, list.items.length - 1)];
  (next ? cards.get(next.id).open : $('add')).focus();
}

// ---------- add and edit form ----------

const SWATCHES = [
  ['Ochre', '#bd8e45'], ['Rose', '#b07389'], ['Brick', '#a8574a'], ['Plum', '#73659e'],
  ['Steel', '#4c7c95'], ['Moss', '#5e8770'], ['Indigo', '#3a4db5'], ['Stone', '#918e86'],
];
const form = { workspace: null, tested: null, ticket: 0 };

const customColor = h('input', { type: 'color', 'aria-label': 'Custom color', hidden: true, oninput: () => paintForm() });
const customRadio = h('input', { type: 'radio', name: 'color', value: 'custom' });
$('f-colors').append(
  ...SWATCHES.map(([name, value]) => {
    const radio = h('input', { type: 'radio', name: 'color', value, 'aria-label': name, title: name });
    radio.style.setProperty('--accent-color', value);
    return h('label', null, radio);
  }),
  h('label', { class: 'custom' }, customRadio, 'Custom'), customColor,
);
$('f-colors').addEventListener('change', () => paintForm());

function selectedColor() {
  const value = $('form').elements.color.value;
  return value === 'custom' ? customColor.value : value;
}

function paintForm() {
  customColor.hidden = !customRadio.checked;
  paintMark($('f-tile'), selectedColor());
}

function fieldError(field, message) {
  const text = $(`${field.id}-error`);
  setText(text, message);
  text.hidden = !message;
  if (message) field.setAttribute('aria-invalid', 'true');
  else field.removeAttribute('aria-invalid');
}

function addHeaderRow(name = '', value = '') {
  const nameField = h('input', { class: 'field header-name', placeholder: 'CF-Access-Client-Id', 'aria-label': 'Header name', autocomplete: 'off', spellcheck: 'false' });
  const valueField = h('input', { class: 'field header-value', type: 'password', placeholder: 'Value', 'aria-label': 'Header value', autocomplete: 'off', spellcheck: 'false' });
  nameField.value = name;
  valueField.value = value;
  const reveal = h('button', {
    type: 'button', class: 'icon-btn', 'aria-label': 'Show value', 'aria-pressed': 'false',
    onclick: () => {
      const show = valueField.type === 'password';
      valueField.type = show ? 'text' : 'password';
      reveal.setAttribute('aria-pressed', String(show));
    },
  }, icon('eye'));
  const remove = h('button', {
    type: 'button', class: 'icon-btn', 'aria-label': 'Remove header',
    onclick: () => {
      row.remove();
      serverChanged();
      $('f-add-header').focus();
    },
  }, icon('x'));
  const row = h('div', { class: 'header-row' }, nameField, valueField, reveal, remove);
  $('f-header-rows').append(row);
  return nameField;
}

const headerRows = () => [...$('f-header-rows').children].map((row) => {
  const [name, value] = row.querySelectorAll('input');
  return { field: name, name: name.value.trim(), value: value.value.trim() };
}).filter((row) => row.name || row.value);

const serverKey = () => JSON.stringify([$('f-url').value.trim(), headerRows().map(({ name, value }) => [name, value])]);

/** A result belongs to one address and one set of headers; any edit makes it outdated. */
function serverChanged() {
  form.ticket += 1;
  setBusy($('f-test'), false);
  setText($('f-test'), 'Test');
  form.tested = null;
  $('f-health').replaceChildren();
  $('f-error').replaceChildren();
  fieldError($('f-url'), '');
  headersError('');
  const count = headerRows().length;
  setText($('f-headers-count'), count ? plural(count, 'header') : 'None');
  const before = form.workspace;
  $('f-open-note').hidden = !(before && !before.is_local_offline && list.open.has(before.id) && !isSameServer(before));
}

function headersError(message, field) {
  setText($('f-headers-error'), message);
  $('f-headers-error').hidden = !message;
  $('f-header-rows').querySelectorAll('[aria-invalid]').forEach((node) => node.removeAttribute('aria-invalid'));
  if (!message) return;
  $('f-headers').open = true;
  field?.setAttribute('aria-invalid', 'true');
  field?.focus();
}

/** Address and headers as typed, or null after showing what is wrong. */
function readServer() {
  const url = $('f-url').value.trim();
  if (!url) {
    fieldError($('f-url'), 'Enter the address of your Penpot server.');
    $('f-url').focus();
    return null;
  }
  const seen = new Set();
  const rows = headerRows();
  for (const { field, name } of rows) {
    const problem = !name ? 'Every header needs a name.'
      : !/^[!#$%&'*+.^_`|~0-9a-z-]+$/i.test(name) ? `“${name}” is not a valid header name. Use letters, digits and dashes.`
      : seen.has(name.toLowerCase()) ? `The header “${name}” is listed twice.` : '';
    if (problem) {
      headersError(problem, field);
      return null;
    }
    seen.add(name.toLowerCase());
  }
  return { url, headers: Object.fromEntries(rows.map(({ name, value }) => [name, value])) };
}

function isSameServer(workspace) {
  const headers = Object.fromEntries(headerRows().map(({ name, value }) => [name, value]));
  return signatureOf(workspace) === signatureOf({ server_url: $('f-url').value.trim(), custom_headers: headers });
}

function renderHealth(result) {
  const [title, text] = explainHealth(result);
  const tone = { idle: 'bad' }[healthOf(result.status).tone] ?? healthOf(result.status).tone;
  const found = result.status === 'online' || result.status === 'degraded';
  $('f-health').replaceChildren(h('div', { class: 'block' }, ...[
    note(tone, title, text, found && !result.mcp_available && 'Claude cannot edit designs on this server until its administrator adds the flag enable-mcp.'),
    result.insecure && note('warn', 'Not encrypted', INSECURE_TEXT),
  ].filter(Boolean)));
  $('f-health').scrollIntoView({ block: 'nearest' });
}

/** Returns the health result, or null when the input is invalid or was changed meanwhile. */
async function testConnection() {
  const server = readServer();
  if (!server) return null;
  const ticket = ++form.ticket;
  $('f-error').replaceChildren();
  setBusy($('f-test'), true);
  $('f-test').replaceChildren(icon('spinner', 'spin'), 'Testing');
  $('f-health').replaceChildren(h('p', { class: 'hint' }, 'Contacting the server…'));
  let result = null;
  let failure = null;
  try {
    result = await invoke('check_server_health', { url: server.url, customHeaders: server.headers });
  } catch (error) {
    failure = error;
  }
  if (ticket !== form.ticket) return null;
  setBusy($('f-test'), false);
  setText($('f-test'), 'Test');
  $('f-health').replaceChildren();
  if (failure !== null) {
    const { code, detail } = describeError(failure);
    if (code === 'INVALID_INPUT' && detail.startsWith('header ')) headersError(`This was not accepted: ${detail}.`);
    else if (code === 'INVALID_INPUT') {
      fieldError($('f-url'), `This address cannot be used: ${detail}.`);
      $('f-url').focus();
    } else $('f-error').replaceChildren(errorNote('The connection could not be tested', failure));
    return null;
  }
  $('f-url').value = result.url;
  form.tested = { key: serverKey(), result };
  renderHealth(result);
  return result;
}

function openForm(workspace = null) {
  form.workspace = workspace;
  const offline = Boolean(workspace?.is_local_offline);
  setText($('form-title'), workspace ? `Edit “${workspace.name}”` : 'Add workspace');
  $('f-name').value = workspace?.name ?? '';
  $('f-url').value = workspace?.server_url ?? '';
  const used = new Set(list.items.map((w) => w.accent_color.toLowerCase()));
  const color = (workspace?.accent_color ?? SWATCHES.find(([, value]) => !used.has(value))?.[1] ?? SWATCHES[0][1]).toLowerCase();
  const known = SWATCHES.some(([, value]) => value === color);
  $('form').elements.color.value = known ? color : 'custom';
  customColor.value = known || !isHexColor(color) ? '#8a8a99' : color;
  $('f-header-rows').replaceChildren();
  Object.entries(workspace?.custom_headers ?? {}).forEach(([name, value]) => addHeaderRow(name, value));
  $('f-headers').open = false;
  $('f-headers').hidden = offline;
  $('f-server').hidden = offline;
  fieldError($('f-name'), '');
  serverChanged();
  setSaving(false);
  paintForm();
  openDialog($('form-dialog'));
  $('f-name').focus();
  $('f-name').select();
}

function setSaving(busy) {
  setBusy($('f-save'), busy);
  $('f-save').replaceChildren(...(busy ? [icon('spinner', 'spin')] : []), form.workspace ? 'Save changes' : 'Save workspace');
}

/** The URL to store, or null when saving has to stop. */
async function confirmedUrl() {
  if (form.workspace && isSameServer(form.workspace)) return form.workspace.server_url;
  const result = form.tested?.key === serverKey() ? form.tested.result : await testConnection();
  if (!result) return null;
  if (!NEEDS_CONFIRMATION.has(result.status)) return result.url;
  const [title] = explainHealth(result);
  const save = await confirmAction({
    title: 'Save this workspace anyway?',
    text: [`${title}: ${addressOf(result.url)}.`, 'You can save it now and open it once the server can be reached.'],
    confirm: 'Save anyway', cancel: 'Keep editing',
  });
  return save ? result.url : null;
}

async function saveForm() {
  if (isBusy($('f-save'))) return;
  const name = $('f-name').value.trim();
  fieldError($('f-name'), name ? '' : 'Enter a name for this workspace.');
  if (!name) return $('f-name').focus();
  const before = form.workspace;
  const server = before?.is_local_offline ? { headers: {} } : readServer();
  if (!server) return;
  setSaving(true);
  try {
    const url = before?.is_local_offline ? '' : await confirmedUrl();
    if (url === null || !$('form-dialog').open) return;
    const tested = form.tested?.result;
    const workspace = { name, server_url: url, accent_color: selectedColor(), custom_headers: server.headers };
    if (before) workspace.id = before.id;
    const saved = await invoke('save_workspace', { workspace });
    if (tested) health.set(saved.id, { signature: signatureOf(saved), checking: false, result: tested, error: null, at: Date.now() });
    $('search').value = '';
    $('form-dialog').close();
    await loadWorkspaces();
    cards.get(saved.id)?.open.focus();
    const title = before ? `“${saved.name}” was saved` : `“${saved.name}” was added`;
    if (tested?.insecure) toast('warn', title, { text: INSECURE_TEXT });
    else toast('ok', title);
  } catch (error) {
    $('f-error').replaceChildren(errorNote('The workspace could not be saved', error));
    $('f-error').scrollIntoView({ block: 'nearest' });
  } finally {
    setSaving(false);
  }
}

$('form').addEventListener('submit', (event) => {
  event.preventDefault();
  saveForm();
});
$('form-dialog').addEventListener('close', () => { form.ticket += 1; });
$('f-name').addEventListener('input', () => fieldError($('f-name'), ''));
$('f-url').addEventListener('input', serverChanged);
$('f-header-rows').addEventListener('input', serverChanged);
$('f-test').addEventListener('click', () => isBusy($('f-test')) || testConnection());
$('f-add-header').addEventListener('click', () => addHeaderRow().focus());
$('f-headers').addEventListener('toggle', () => {
  if ($('f-headers').open && !$('f-header-rows').childElementCount) addHeaderRow();
});
for (const id of ['form-close', 'f-cancel']) $(id).addEventListener('click', () => $('form-dialog').close());

// ---------- import ----------

const LONG_LIST = 8;
const queue = [];
const progress = { position: 0, total: 0 };
/** The file on screen: { path, name, busy, finished, outputDir, analysis, report, added } */
let job = null;
let nextButton = null;

function importFiles(paths) {
  const usable = paths.filter((path) => /\.(fig|penpot)$/i.test(path));
  const others = paths.filter((path) => !usable.includes(path));
  if (others.length > 0) toast('warn', 'Only .fig and .penpot files can be imported', { text: `Skipped: ${others.map(baseName).slice(0, 4).join(', ')}${others.length > 4 ? ` and ${others.length - 4} more` : ''}` });
  const known = new Set([...queue, ...(job && !job.finished ? [job.path] : [])]);
  const fresh = [...new Set(usable)].filter((path) => !known.has(path));
  if (fresh.length === 0) return;
  queue.push(...fresh);
  progress.total += fresh.length;
  if (job) {
    renderQueue();
    toast('info', `${plural(fresh.length, 'file')} added to the queue`);
  } else if (openDialogs().length > 0) {
    toast('info', `${plural(fresh.length, 'file')} waiting`, { text: 'The import starts when you close this dialog.' });
  } else nextFile();
}

function startWaitingImports() {
  if (!job && queue.length > 0 && openDialogs().length === 0) nextFile();
}

function nextFile() {
  const path = queue.shift();
  if (!path) return closeImport();
  progress.position += 1;
  job = { path, name: baseName(path), busy: false, finished: false, outputDir: null, analysis: null, report: null, added: null };
  if (/\.penpot$/i.test(path)) showPenpotFile();
  else analyzeFile();
}

function closeImport() {
  if (job?.busy) return;
  const skipped = queue.length + (job && !job.finished ? 1 : 0);
  const several = progress.total > 1;
  queue.length = 0;
  Object.assign(progress, { position: 0, total: 0 });
  job = null;
  importStage?.stop();
  importStage = null;
  $('import-dialog').close();
  if (several && skipped > 0) toast('info', `${plural(skipped, 'file')} not imported`);
}

function renderQueue() {
  setText($('import-subtitle'), [progress.total > 1 && `File ${progress.position} of ${progress.total}`, folderOf(job.path)].filter(Boolean).join(' · '));
  if (nextButton) setText(nextButton, queue.length > 0 ? 'Next file' : 'Done');
}

function showImport(title, body, footer, focus = null) {
  setText($('import-title'), title);
  $('import-body').replaceChildren(...body.filter(Boolean));
  $('import-footer').replaceChildren(...footer.filter(Boolean));
  $('import-footer').hidden = footer.length === 0;
  $('import-close').hidden = job.busy;
  $('import-body').scrollTop = 0;
  renderQueue();
  if (!$('import-dialog').open) openDialog($('import-dialog'));
  showStage(job.finished ? { from: 1 } : job.busy ? { at: 0 } : null);
  (focus ?? $('import-title')).focus();
}

let importStage = null;
/** null: the layers stream in once; `at`: they follow the real progress. */
function showStage(next) {
  importStage ??= Stage.play($('import-stage'), { scene: 'import', stage: 'ink', view: 36, x: 0.52, y: 0.5, pointer: $('import-dialog') });
  if (next) importStage.show({ scene: 'import', ...next });
}

/** The seven bars. `job.show(fraction, text)` fills them as soon as the app reports how far it is. */
function working(text) {
  const line = h('strong', null, text);
  const elapsed = h('span', { class: 'muted' });
  const bars = h('div', { class: 'bars wide waiting', role: 'progressbar', 'aria-label': 'Progress', 'aria-valuemin': 0, 'aria-valuemax': 7 }, Array.from({ length: 7 }, () => h('i')));
  const started = Date.now();
  const tick = () => {
    if (!elapsed.isConnected && Date.now() - started > 1500) return clearInterval(timer);
    const seconds = Math.floor((Date.now() - started) / 1000);
    setText(elapsed, `${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, '0')}`);
  };
  const timer = setInterval(tick, 1000);
  tick();
  job.show = (fraction, label) => {
    const full = Math.min(7, Math.floor(fraction * 7 + 0.001));
    bars.classList.remove('waiting');
    [...bars.children].forEach((bar, index) => bar.classList.toggle('on', index < full));
    bars.setAttribute('aria-valuenow', full);
    setText(line, label);
    importStage?.progress(fraction);
  };
  return h('div', { class: 'working' }, h('div', { class: 'line' }, line, elapsed), bars);
}

function importProgress({ path, fraction, step }) {
  if (job?.busy && job.path === path) job.show?.(fraction, step);
}

const skipButton = () => button(queue.length > 0 ? 'Skip this file' : 'Cancel', 'quiet', nextFile);

function figures(entries) {
  return h('dl', { class: 'figures' }, entries.map(([label, count]) => h('div', null, h('dt', null, label), h('dd', null, numbers.format(count)))));
}

/** Files can hold thousands of entries; the rest is added on request. */
function longList(items, renderItem, className = 'rows') {
  const node = h('ul', { class: className, role: 'list' }, items.slice(0, LONG_LIST).map(renderItem));
  if (items.length <= LONG_LIST) return node;
  const more = button(`Show all ${numbers.format(items.length)}`, 'small', () => {
    const rest = items.slice(LONG_LIST).map(renderItem);
    rest[0].tabIndex = -1;
    node.append(...rest);
    rest[0].focus();
    more.remove();
  });
  return h('div', { class: 'block' }, node, h('div', null, more));
}

const row = (text, side) => h('li', null, h('span', { class: 'grow' }, text), side && h('span', { class: 'side' }, side));
const block = (title, ...children) => h('section', { class: 'block' }, h('h3', null, title), children);

/** Splits fonts that neither Penpot nor Google Fonts has into those that are installed here and those that are not. */
async function sortMissingFonts(names) {
  let local = [];
  // The list is empty while the app still reads the fonts, which it does right after it has started.
  for (const pause of names.length > 0 ? [0, 200, 300, 500, 1000, 2000] : []) {
    await new Promise((resolve) => { setTimeout(resolve, pause); });
    local = await invoke('list_local_fonts').catch(() => []);
    if (local.length > 0) break;
  }
  const families = new Set(local.filter((font) => font.canvas_compatible).map((font) => font.family.toLowerCase()));
  const isInstalled = (name) => families.has(name.toLowerCase());
  return { installed: names.filter(isInstalled), absent: names.filter((name) => !isInstalled(name)) };
}

const fontTag = (font) => h('li', null, font);
const fontBlocks = ({ installed, absent }) => [
  absent.length > 0 && block(plural(absent.length, 'missing font'),
    h('p', null, 'Penpot and Google Fonts do not have these fonts, and this computer has no version of them that Penpot can draw. Text that uses them shows another font.'),
    longList(absent, fontTag, 'fonts'),
    h('p', null, 'Install them on this computer as TTF or OTF files, choose “Quit” in the tray menu, and start this app again. The text then shows the right font.'),
    h('p', null, 'For people who open the design in a browser, add the font to your team under Fonts in that workspace, and choose it again for the text.')),
  installed.length > 0 && block('Fonts of this computer',
    h('p', null, 'Penpot and Google Fonts do not have these fonts. This app takes them from this computer; people who open the design elsewhere see another font.'),
    longList(installed, fontTag, 'fonts')),
];

async function analyzeFile() {
  const current = job;
  showImport(`Reading ${job.name}`, [working('Looking at pages, components and libraries')], [skipButton()]);
  try {
    const analysis = await invoke('analyze_fig_libraries', { figPath: current.path });
    current.fonts = await sortMissingFonts(analysis.missing_fonts);
    current.analysis = analysis;
  } catch (error) {
    if (job === current) showImportError(`${current.name} could not be read`, error, analyzeFile);
    return;
  }
  if (job === current) showPreview();
}

function showImportError(title, error, retry) {
  const again = button('Try again', '', retry);
  nextButton = null;
  showImport(title, [errorNote('The import stopped', error)], [skipButton(), again], again);
}

function libraryBlock(library) {
  const restorable = library.components.filter((c) => c.recoverable).length;
  const instances = library.components.reduce((sum, c) => sum + c.instance_count, 0);
  return h('details', { class: 'fold' },
    h('summary', null, icon('chevron', 'chevron'), h('span', null, library.name ?? `Unnamed library ${library.library_key.slice(0, 8)}`),
      h('span', { class: 'aside' }, `${plural(library.components.length, 'component')}, ${plural(instances, 'instance')}, ${numbers.format(restorable)} restorable`)),
    h('div', null, longList(library.components, (c) => h('li', { class: 'stacked' },
      h('span', { class: 'grow' }, c.name || 'Unnamed component'), h('span', { class: 'side' }, plural(c.instance_count, 'instance')),
      h('span', { class: 'state', 'data-tone': c.recoverable ? 'ok' : 'warn' }, c.recoverable ? 'Restorable' : 'Needs library file')))));
}

function showPreview() {
  const a = job.analysis;
  const libraries = a.external_libraries;
  const folder = h('span', { class: 'path' });
  const setFolder = (path) => {
    job.outputDir = path;
    setText(folder, path ?? `${folderOf(job.path)} (next to the original)`);
  };
  setFolder(job.outputDir);
  const chooseFolder = async () => {
    try {
      const path = await tauri.dialog.open({ directory: true, multiple: false, defaultPath: job.outputDir ?? folderOf(job.path), title: 'Folder for the converted file' });
      if (typeof path === 'string') setFolder(path);
    } catch (error) {
      toastError('The folder dialog could not be opened', error);
    }
  };
  const target = h('div', { class: 'target start' }, h('div', null, h('span', null, 'Save to'), h('button', { type: 'button', class: 'link', onclick: chooseFolder }, 'Change folder')), folder);
  const convert = button('Import', 'primary', convertFile);
  nextButton = null;
  showImport(`Import ${a.file_name}`, [
    figures([['Pages', a.pages.length], ['Layers', a.node_count], ['Components', a.local_components], ['Variant sets', a.component_sets], ['Instances', a.instances], ['Variables', a.variables], ['Images', a.images]]),
    libraries.length > 0 && block(plural(libraries.length, 'external library', 'external libraries'),
      h('p', null, `${plural(a.orphaned_instances, 'instance uses', 'instances use')} components from libraries that are not in this file. If you have a library as .fig file, convert it first into the same folder, so that this design is linked to it.`),
      h('p', null, 'Otherwise, restorable components are rebuilt from a copy inside this file. The others become empty placeholders until you relink them.'),
      libraries.map(libraryBlock)),
    ...fontBlocks(job.fonts),
    a.warnings.length > 0 && block('Simplified or left out', longList(a.warnings, (text) => row(sentence(text)))),
    block('Pages', longList(a.pages, (page) => row(page.name || 'Unnamed page', plural(page.node_count, 'layer')))),
    a.fonts.length > 0 && block('Fonts of text layers', longList(a.fonts, fontTag, 'fonts')),
  ], [target, skipButton(), convert], convert);
}

async function convertFile() {
  job.busy = true;
  showImport(`Importing ${job.name}`, [working('Reading the file'), h('p', { class: 'muted' }, 'Large files can take several minutes. You can keep working in other windows.')], []);
  try {
    const report = await invoke('import_fig_file', { figPath: job.path, outputDir: job.outputDir ?? undefined });
    job.fonts = await sortMissingFonts(report.missing_fonts);
    job.report = report;
  } catch (error) {
    job.busy = false;
    return showImportError(`${job.name} could not be converted`, error, job.analysis ? showPreview : analyzeFile);
  }
  job.busy = false;
  job.finished = true;
  showReport();
}

function showReport(problem = null) {
  const r = job.report;
  const show = button('Show in folder', '', async () => {
    try {
      await tauri.opener.revealItemInDir(r.output_path);
    } catch (error) {
      toastError('The folder could not be opened', error);
    }
  });
  const open = button('Open the design', 'primary', () => addToOffline(r.output_path));
  nextButton = button('Done', '', nextFile);
  showImport(`${job.name} is ready`, [
    problem,
    figures([['Pages', r.pages], ['Layers', r.shapes], ['Components', r.components], ['Tokens', r.tokens], ['Images', r.images]]),
    h('div', { class: 'output' }, h('div', null, h('p', { class: 'hint' }, 'Saved as'), h('span', { class: 'path' }, r.output_path)), show),
    h('p', { class: 'hint' }, 'To put it on a Penpot server, open that workspace and choose Import next to New file.'),
    r.orphans.length > 0 && block(plural(r.orphans.length, 'orphaned instance'),
      h('p', null, 'Their components belong to a library that is not linked yet. Convert and import that library, then ask Claude to relink the instances, or swap them by hand in Penpot.'),
      longList(r.orphans, (o) => row(o.name || 'Unnamed layer', o.page_name))),
    ...fontBlocks(job.fonts),
    r.simplified.length > 0 && block('Simplified items', longList(r.simplified, (s) => row(sentence(s.detail || s.kind), `${numbers.format(s.count)}×`))),
    r.orphans.length === 0 && r.simplified.length === 0 && note('ok', 'Everything was converted', 'No layer had to be simplified, and no instance is orphaned.'),
  ], [h('span', { class: 'start' }, nextButton), open], open);
}

function showPenpotFile() {
  const add = button('Add and open', 'primary', () => addToOffline(job.path));
  nextButton = null;
  showImport(`Add ${job.name} to the offline studio?`, [h('div', { class: 'prose' },
    h('p', null, 'The design is copied into the offline studio on this computer and opens there. The original file is not changed.'),
    h('p', null, 'To put it on a Penpot server instead, open that workspace and choose Import next to New file.'))], [skipButton(), add], add);
}

async function addToOffline(path) {
  job.busy = true;
  showImport(`Opening ${baseName(path)}`, [working('Adding the design to the offline studio')], []);
  let step = 'The design could not be added to the offline studio';
  try {
    // Kept between attempts: a second try must not add the design twice.
    job.added ??= await invoke('import_penpot_offline', { path });
    step = 'The design was added, but the offline studio could not be opened';
    await invoke('open_offline_studio');
  } catch (error) {
    job.busy = false;
    loadWorkspaces();
    if (job.report) showReport(errorNote(step, error));
    else showImportError(step, error, () => addToOffline(path));
    return;
  }
  job.busy = false;
  job.finished = true;
  const names = job.added.map((file) => `“${file.name}”`).join(', ');
  nextFile();
  if (names) toast('ok', 'Added to the offline studio', { text: names });
  else toast('warn', 'The file contains no designs', { text: baseName(path) });
  loadWorkspaces();
}

async function pickFiles() {
  try {
    const picked = await tauri.dialog.open({ multiple: true, directory: false, title: 'Import designs', filters: [{ name: 'Figma and Penpot files', extensions: ['fig', 'penpot'] }] });
    if (picked) importFiles([picked].flat());
  } catch (error) {
    toastError('The file dialog could not be opened', error);
  }
}

async function takeOpenedFiles() {
  try {
    const paths = await invoke('take_opened_files');
    if (paths.length > 0) importFiles(paths);
  } catch (error) {
    toastError('The opened file could not be received', error);
  }
}

$('import-dialog').addEventListener('cancel', (event) => {
  event.preventDefault();
  closeImport();
});
blockEscape($('import-dialog'), () => Boolean(job?.busy));
$('import-close').addEventListener('click', closeImport);

// ---------- file drop ----------

let dropStage = null;

function showDrop({ paths = [] }) {
  const usable = paths.filter((path) => /\.(fig|penpot)$/i.test(path));
  const none = paths.length > 0 && usable.length === 0;
  setText($('drop-title'), none ? 'This file type cannot be imported' : 'Drop to import');
  setText($('drop-text'), none ? 'Use .fig files from Figma, or .penpot files.' : usable.length > 3 ? plural(usable.length, 'file') : usable.map(baseName).join(', ') || '.fig and .penpot files');
  if (!$('drop').matches(':popover-open')) $('drop').showPopover();
  dropStage ??= Stage.play($('drop-stage'), { scene: 'import', stage: 'ink', view: 34, x: 0.68, y: 0.5 });
}

function hideDrop() {
  if ($('drop').matches(':popover-open')) $('drop').hidePopover();
  dropStage?.stop();
  dropStage = null;
}

// ---------- MCP ----------

let mcp = null;

async function loadMcp() {
  try {
    mcp = await invoke('mcp_status');
  } catch (error) {
    mcp = { active: false, address: null, error: describeError(error).detail, connected_canvases: 0 };
  }
  const clients = mcp.clients ?? 0;
  $('mcp').dataset.tone = mcp.active ? (clients > 0 ? 'ok' : 'idle') : mcp.error ? 'bad' : 'idle';
  setText($('mcp-text'), !mcp.active ? (mcp.error ? 'Claude cannot connect' : 'Starting') : clients > 0 ? 'Claude is connected' : 'Ready for Claude');
  const port = mcp.address?.split(':').pop();
  setText($('mcp-canvases'), mcp.active ? `${mcp.connected_canvases ? `${plural(mcp.connected_canvases, 'canvas', 'canvases')} open` : 'No canvas open yet'}, on port ${port}` : mcp.error || 'The connection is being prepared.');
  if ($('mcp-panel').matches(':popover-open')) renderMcpStatus();
  if (mcp.first_client) claudeConnected();
}

const mcpStatusSlot = h('div', { class: 'block' });

function renderMcpStatus() {
  mcpStatusSlot.replaceChildren(mcp?.active
    ? h('p', null, mcp.connected_canvases ? `Claude can work in ${plural(mcp.connected_canvases, 'open design file', 'open design files')}.` : 'Open a design file in a workspace window, so that Claude can work in it.')
    : mcp?.error ? note('bad', 'The MCP server did not start', 'Claude cannot connect. Restart the app to try again.', mcp.error)
    : note('info', 'The MCP server is not running', 'Claude can connect as soon as it is active.'));
}

async function copyText(text) {
  try {
    await navigator.clipboard.writeText(text);
    return true;
  } catch {
    // The asynchronous clipboard is missing or blocked in some WebViews.
    const before = document.activeElement;
    const area = h('textarea', { class: 'sr', readonly: true, 'aria-hidden': 'true' });
    area.value = text;
    document.body.append(area);
    area.select();
    const copied = document.execCommand('copy');
    area.remove();
    before?.focus();
    return copied;
  }
}

function flashCopied(node) {
  const label = node.querySelector('span');
  const before = label.dataset.label ??= label.textContent;
  setText(label, 'Copied');
  node.querySelector('use').setAttribute('href', '#i-check');
  clearTimeout(Number(node.dataset.timer));
  node.dataset.timer = setTimeout(() => {
    setText(label, before);
    node.querySelector('use').setAttribute('href', '#i-copy');
  }, 2000);
}

async function copyConfig() {
  let config;
  try {
    config = await invoke('mcp_client_config');
  } catch (error) {
    return toastError('The configuration could not be created', error);
  }
  if (!await copyText(config.json)) {
    await openMcpPanel();
    return toast('warn', 'The clipboard is blocked', { text: 'Select the text in the panel and copy it with the keyboard.' });
  }
  flashCopied($('copy-config'));
  if (!config.bridge_found) toast('warn', 'Copied, but Claude cannot connect yet', { text: `The bridge program is missing at ${config.bridge_path}. Install the app again to restore it.` });
  else toast('ok', 'Configuration copied', { text: 'Add it to claude_desktop_config.json, or to .mcp.json in a project, then restart Claude.' });
}

function snippet(title, text, content) {
  const copy = h('button', {
    type: 'button', class: 'btn small',
    onclick: async () => {
      if (await copyText(content)) flashCopied(copy);
      else getSelection().selectAllChildren(code);
    },
  }, icon('copy'), h('span', null, 'Copy'), h('span', { class: 'sr' }, ` the text for ${title}`));
  const code = h('pre', { tabindex: '0', 'aria-label': `Text for ${title}` }, content);
  return h('section', { class: 'snippet' }, h('div', null, h('div', null, h('h3', null, title), h('p', null, text)), copy), code);
}

async function openMcpPanel() {
  const panel = $('mcp-panel');
  const title = h('h2', { id: 'mcp-panel-title', tabindex: '-1' }, 'Connect Claude');
  renderMcpStatus();
  let content;
  try {
    const config = await invoke('mcp_client_config');
    content = [
      !config.bridge_found && note('warn', 'The bridge program is missing', 'Claude starts this program to reach the app. Install the app again to restore it.', config.bridge_path),
      snippet('Claude Code', 'Run this once in a terminal.', config.claude_code_command),
      snippet('Claude Desktop', 'Add this to claude_desktop_config.json, then restart Claude.', config.json),
    ].filter(Boolean);
  } catch (error) {
    content = [errorNote('The configuration could not be created', error)];
  }
  panel.replaceChildren(title, mcpStatusSlot, ...content);
  placePopover(panel, $('mcp-more').getBoundingClientRect());
  title.focus();
}

$('mcp-panel').addEventListener('toggle', (event) => $('mcp-more').setAttribute('aria-expanded', String(event.newState === 'open')));
onToggle($('mcp-more'), openMcpPanel);
$('copy-config').addEventListener('click', copyConfig);

// ---------- two moments with motion ----------

let momentStage = null;
const fact = (symbol, text) => h('li', null, icon(symbol), h('span', null, text));

/** Answers false and shows nothing while another dialog or an import is open, so it never covers unfinished work. */
async function showMoment({ scene, stage, title, text, facts, buttons }) {
  if (openDialogs().length > 0 || job) return false;
  const dialog = $('moment-dialog');
  $('moment-side').className = `stage ${stage}`;
  setText($('moment-title'), title);
  setText($('moment-text'), text);
  $('moment-facts').replaceChildren(...facts);
  $('moment-footer').replaceChildren(...buttons);
  openDialog(dialog);
  momentStage?.stop();
  momentStage = Stage.play($('moment-stage'), { scene, stage, view: 32, pointer: dialog });
  $('moment-title').focus();
  return true;
}
// Open again already when an offer was waiting for this one to close.
$('moment-dialog').addEventListener('close', () => { if ($('moment-dialog').open) return; momentStage?.stop(); momentStage = null; });
const closeMoment = () => $('moment-dialog').close();

async function claudeConnected() {
  const shown = await showMoment({
    scene: 'connect', stage: 'ink', title: 'Claude is connected', text: 'Claude on this computer can now draw in your open files.',
    facts: [fact('eye', 'Sees only the files that are open in this app'), fact('undo', 'Every change can be undone with Ctrl+Z'), fact('lock', 'Works on this computer only, with a key of its own')],
    buttons: [button('Got it', 'primary', closeMoment)],
  });
  if (shown) invoke('claude_seen').catch(() => {});
}

// ---------- settings and updates ----------

const settings = { info: null, update: null };
const shortVersion = (version) => version.replace(/\.0$/, '');
const darkSystem = matchMedia('(prefers-color-scheme: dark)');

function applyTheme(theme = settings.info?.theme ?? 'system') {
  document.documentElement.dataset.theme = theme === 'system' ? (darkSystem.matches ? 'dark' : 'light') : theme;
}
darkSystem.addEventListener('change', () => applyTheme());

async function loadInfo() {
  settings.info = await invoke('app_info');
  applyTheme();
  renderUpdate();
}

const updateText = () => {
  const { info, update } = settings;
  const time = update?.checked_at ? timeAgo(update.checked_at).text : null;
  switch (update?.state) {
    case 'checking': return ['checking', 'Looking for a new version'];
    case 'downloading': return ['downloading', `Downloading ${update.version}, ${Math.round((update.fraction ?? 0) * 100)}%`];
    case 'ready': return [`version ${shortVersion(update.version)} is ready`, `Version ${update.version} is downloaded and checked`];
    case 'failed': return ['update check failed', update.error ?? 'The update server did not answer.'];
    case 'current': return ['up to date', time ? `This is the newest version. Checked ${time}` : 'This is the newest version'];
    default: return ['', info?.updates_available_here === false ? 'This copy cannot update itself' : 'Not checked yet'];
  }
};

function renderUpdate() {
  const { info, update } = settings;
  if (!info) return;
  const [short, long] = updateText();
  setText($('version'), `Version ${info.version}${short ? `, ${short}` : ''}`);
  $('version').classList.toggle('ready', update?.state === 'ready');
  setText($('s-version'), `Version ${info.version}`);
  setText($('s-update-text'), long);
  setText($('s-check'), installing ? 'Preparing…' : update?.state === 'ready' ? 'Restart now' : 'Check now');
  setBusy($('s-check'), installing || info.updates_available_here === false || update?.state === 'checking' || update?.state === 'downloading');
}

async function loadUpdate() {
  settings.update = await invoke('update_status').catch(() => null);
  renderUpdate();
  if (settings.update?.state === 'ready' && settings.update.announce) offerUpdate();
}

/** Not shown yet, because another dialog was open. It comes when that one closes. */
let offerWaiting = false;
/** Asked once for each version; after "Later" the footer keeps the offer. */
async function offerUpdate() {
  const { version, notes = [], windows = 0 } = settings.update;
  const symbols = ['sparkle', 'font', 'layers', 'check'], title = `Version ${shortVersion(version)} is ready`;
  if ($('moment-dialog').open && $('moment-title').textContent === title) return;
  offerWaiting = !(await showMoment({
    scene: 'update', stage: 'paper', title, text: 'It was downloaded while you worked. A restart takes a few seconds.',
    facts: [fact('refresh', windows > 0 ? `Nothing to install again. ${plural(windows, 'open workspace opens', 'open workspaces open')} again afterwards` : 'Nothing to install again'), ...notes.slice(0, 3).map((line, index) => fact(symbols[index], line))],
    buttons: [button('Later', 'quiet', () => { if (installing) return; closeMoment(); invoke('update_later').catch(() => {}); }), button('Restart now', 'primary', installUpdate)],
  }));
}

let installing = false;
blockEscape($('moment-dialog'), () => installing);
/** Until the app closes, the new version is checked and unpacked once more. That takes seconds on a slow disk. */
async function installUpdate() {
  if (installing) return;
  installing = true;
  const dialog = $('moment-dialog');
  if (dialog.open) {
    setText($('moment-text'), 'Preparing the new version. The app closes and opens again by itself.');
    for (const node of $('moment-footer').children) setBusy(node, true);
    setText($('moment-footer').lastElementChild, 'Preparing…');
  }
  renderUpdate();
  try {
    await invoke('install_update');
  } catch (error) {
    if (dialog.open) closeMoment();
    toastError('The update could not be started', error);
  }
  installing = false;
  renderUpdate();
}

async function checkForUpdate() {
  if (settings.update?.state === 'ready') return installUpdate();
  try {
    await invoke('check_for_update');
  } catch (error) {
    toastError('The update server could not be asked', error);
  }
}

function openSettings() {
  const { info } = settings;
  if (!info) return;
  $('settings-dialog').querySelector(`[name="theme"][value="${info.theme}"]`).checked = true;
  $('s-start').checked = info.autostart;
  $('s-start-row').hidden = !info.autostart_supported;
  $('s-updates').checked = info.check_updates;
  openDialog($('settings-dialog'));
}

async function saveSetting(change, revert) {
  try {
    settings.info = await invoke('change_settings', { change });
    applyTheme();
    renderUpdate();
  } catch (error) {
    revert();
    toastError('The setting could not be saved', error);
  }
}
$('s-theme').addEventListener('change', (event) => {
  const theme = event.target.value;
  applyTheme(theme);
  saveSetting({ theme }, () => { applyTheme(); $('settings-dialog').querySelector(`[name="theme"][value="${settings.info.theme}"]`).checked = true; });
});
$('s-start').addEventListener('change', (event) => saveSetting({ autostart: event.target.checked }, () => { event.target.checked = !event.target.checked; }));
$('s-updates').addEventListener('change', (event) => saveSetting({ check_updates: event.target.checked }, () => { event.target.checked = !event.target.checked; }));
$('s-check').addEventListener('click', () => isBusy($('s-check')) || checkForUpdate());
$('version').addEventListener('click', () => (settings.update?.state === 'ready' ? offerUpdate() : openSettings()));
$('open-settings').addEventListener('click', openSettings);

const SHORTCUTS = [
  ['Open workspace 1 to 9', isMac ? '⌘1 – ⌘9' : 'Ctrl+1 – 9'], ['Add a workspace', `${modifier}N`], ['Import .fig files', `${modifier}O`],
  ['Find a workspace', `${modifier}F`], ['Settings', `${modifier},`], ['Minimize this window', `${modifier}M`],
];
$('keys').append(...SHORTCUTS.map(([label, keys]) => h('li', null, h('span', null, label), h('kbd', null, keys))));
$('open-keys').addEventListener('click', () => openDialog($('keys-dialog')));
for (const close of document.querySelectorAll('dialog [data-close]')) close.addEventListener('click', () => close.closest('dialog').close());

// ---------- the window itself ----------

const appWindow = tauri?.window?.getCurrentWindow();
for (const [action, label, symbol] of [['minimize', 'Minimize', 'minimize'], ['toggleMaximize', 'Maximize or restore', 'maximize'], ['close', 'Close', 'x']]) {
  $('window-bar').querySelector('.winbtns').append(h('button', { type: 'button', tabindex: '-1', 'data-win': action, title: label, 'aria-label': label, onclick: () => appWindow?.[action]() }, icon(symbol)));
}

// ---------- start ----------

$('add').addEventListener('click', () => openForm());
$('import').addEventListener('click', pickFiles);
$('refresh').addEventListener('click', () => isBusy($('refresh')) || list.items.forEach(checkWorkspace));
$('search').addEventListener('input', renderList);
$('search').addEventListener('keydown', (event) => {
  if (event.key === 'Escape' && $('search').value) {
    event.preventDefault();
    $('search').value = '';
    renderList();
  }
});

// The browser menu offers "Refresh", which would drop a running import and a half-filled form.
document.addEventListener('contextmenu', (event) => {
  const editable = event.target instanceof Element && event.target.closest('input, textarea');
  if (!editable && getSelection().isCollapsed) event.preventDefault();
});

document.addEventListener('keydown', (event) => {
  if (!(event.ctrlKey || event.metaKey) || event.altKey || event.shiftKey || openDialogs().length > 0) return;
  const digit = /^(?:Digit|Numpad)([1-9])$/.exec(event.code)?.[1];
  const action = { n: () => openForm(), o: pickFiles, ',': openSettings, m: () => appWindow?.minimize() }[event.key.toLowerCase()];
  if (action) {
    event.preventDefault();
    action();
  } else if (digit) {
    event.preventDefault();
    const workspace = list.items[Number(digit) - 1];
    if (workspace) openWorkspace(workspace.id);
  } else if (event.key.toLowerCase() === 'f' && !$('search-box').hidden) {
    event.preventDefault();
    $('search').focus();
    $('search').select();
  }
});

window.addEventListener('focus', () => {
  for (const workspace of list.items) {
    const entry = health.get(workspace.id);
    if (entry && !entry.checking && Date.now() - entry.at > STALE_AFTER) checkWorkspace(workspace);
  }
});
setInterval(() => list.items.forEach((w) => updateCard(w.id)), 60_000);
window.addEventListener('unhandledrejection', (event) => toastError('Something went wrong', event.reason));

async function start() {
  if (!tauri?.core) {
    $('load-error').replaceChildren(note('bad', 'This page only works inside NXT-G Creative Studio', 'Start the app instead of opening the page in a browser.'));
    return;
  }
  placeOnTop($('window-bar'));
  $('toasts').showPopover();
  const events = [
    ['launcher://workspaces-changed', loadWorkspaces],
    ['launcher://mcp-changed', loadMcp],
    ['launcher://files-opened', takeOpenedFiles],
    ['launcher://import-progress', (event) => importProgress(event.payload)],
    ['launcher://update-changed', loadUpdate],
    ['tauri://drag-enter', (event) => showDrop(event.payload ?? {})],
    ['tauri://drag-leave', hideDrop],
    ['tauri://drag-drop', (event) => {
      hideDrop();
      importFiles(event.payload?.paths ?? []);
    }],
  ];
  // Listen first: a change between loading and listening would be missed.
  const results = await Promise.allSettled(events.map(([name, handler]) => tauri.event.listen(name, handler)));
  const failed = results.find((result) => result.status === 'rejected');
  if (failed) toastError('Live updates are not available', failed.reason);
  await Promise.all([loadInfo().catch((error) => { applyTheme('system'); toastError('The settings could not be read', error); }), loadWorkspaces()]);
  // The window appears now, with everything in place, and the splash screen goes away.
  await invoke('launcher_ready').catch(() => {});
  await takeOpenedFiles();
  await loadMcp();
  await loadUpdate();
}
start();
})();
