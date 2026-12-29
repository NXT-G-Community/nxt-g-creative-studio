// Canvas bridge: runs in every frame of a workspace window, before Penpot's own scripts.
//
// Penpot's official MCP plugin lives in a hidden iframe and talks to an MCP server over a WebSocket.
// Here that socket never leaves the window. The plugin gets a virtual socket, and the main frame
// plays the server: it receives `mcp://command` from Rust, lets the plugin run the operation, and
// answers with `mcp_command_response`. Rust learns about the open file through `mcp_canvas_status`.
(() => {
  'use strict';
  const CFG = __STUDIO_CONFIG__;
  // Sign-in pages of other sites and plugins from other origins get nothing.
  if (location.origin !== CFG.origin) return;

  // `.invalid` never resolves, so a socket that escapes the bridge reaches nobody.
  const SENTINEL = 'wss://studio-bridge.invalid/ws';
  const wrap = (frame) => ({ __studio: CFG.nonce, frame });
  const isOurs = (event) => event.origin === CFG.origin && event.data?.__studio === CFG.nonce;

  if (window === window.top) mainFrame();
  else if (window.parent === window.top && location.pathname.includes('/plugins/mcp/')) pluginFrame();

  // ---------------------------------------------------------------- iframe of the MCP plugin

  function pluginFrame() {
    const Native = window.WebSocket;
    const sockets = new Map();
    const toTop = (frame) => window.top.postMessage(wrap(frame), CFG.origin);

    class BridgeSocket extends EventTarget {
      constructor() {
        super();
        this.sid = randomId();
        // The plugin appends its access token to the URL. It is not needed here, so it is dropped.
        this.url = SENTINEL;
        this.readyState = Native.CONNECTING;
        this.onopen = this.onmessage = this.onclose = this.onerror = null;
        sockets.set(this.sid, this);
        toTop({ kind: 'open', sid: this.sid });
      }
      send(data) {
        if (this.readyState !== Native.OPEN) throw new DOMException('The socket is not open', 'InvalidStateError');
        toTop({ kind: 'data', sid: this.sid, data: String(data) });
      }
      close(code = 1000, reason = '') {
        if (this.readyState >= Native.CLOSING) return;
        toTop({ kind: 'close', sid: this.sid });
        this.receive({ kind: 'close', code, reason });
      }
      receive(frame) {
        if (frame.kind === 'open') {
          this.readyState = Native.OPEN;
          this.fire(new Event('open'));
        } else if (frame.kind === 'data') {
          this.fire(new MessageEvent('message', { data: frame.data }));
        } else if (frame.kind === 'close') {
          this.readyState = Native.CLOSED;
          sockets.delete(this.sid);
          this.fire(new CloseEvent('close', { code: frame.code, reason: frame.reason, wasClean: true }));
        }
      }
      fire(event) {
        this[`on${event.type}`]?.(event);
        this.dispatchEvent(event);
      }
    }

    window.WebSocket = new Proxy(Native, {
      construct: (target, args, newTarget) =>
        String(args[0]).startsWith(SENTINEL) ? new BridgeSocket() : Reflect.construct(target, args, newTarget),
    });

    // The plugin accepts messages from any window. Only its host page may give it orders.
    window.addEventListener('message', (event) => {
      if (event.source !== window.top) {
        event.stopImmediatePropagation();
      } else if (isOurs(event)) {
        event.stopImmediatePropagation();
        sockets.get(event.data.frame.sid)?.receive(event.data.frame);
      }
    }, true);

    // Pages on plain http (a server in the local network) lack these two, and the plugin needs both.
    if (!crypto.randomUUID) Object.defineProperty(crypto, 'randomUUID', { value: randomId, configurable: true });
    if (!crypto.subtle) Object.defineProperty(crypto, 'subtle', { value: { digest: sha256 }, configurable: true });
  }

  /** UUID v4. `crypto.randomUUID` exists only on https and localhost. */
  function randomId() {
    const bytes = crypto.getRandomValues(new Uint8Array(16));
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    const hex = Array.from(bytes, (byte) => byte.toString(16).padStart(2, '0')).join('');
    return hex.replace(/^(.{8})(.{4})(.{4})(.{4})(.{12})$/, '$1-$2-$3-$4-$5');
  }

  /** `crypto.subtle.digest('SHA-256', data)`, the only algorithm the plugin uses. */
  async function sha256(algorithm, data) {
    if ((algorithm?.name ?? algorithm) !== 'SHA-256') throw new DOMException('Only SHA-256 is available', 'NotSupportedError');
    const input = ArrayBuffer.isView(data) ? new Uint8Array(data.buffer, data.byteOffset, data.byteLength) : new Uint8Array(data);
    // The constants are the fractional bits of the roots of the first 64 primes.
    const fraction = (x) => ((x - Math.floor(x)) * 2 ** 32) | 0;
    const primes = [];
    for (let n = 2; primes.length < 64; n++) if (primes.every((p) => n % p)) primes.push(n);
    const k = primes.map((p) => fraction(Math.cbrt(p)));
    const hash = primes.slice(0, 8).map((p) => fraction(Math.sqrt(p)));
    const padded = new Uint8Array(((input.length + 72) >> 6) << 6);
    padded.set(input);
    padded[input.length] = 0x80;
    const view = new DataView(padded.buffer);
    view.setUint32(padded.length - 8, Math.floor(input.length / 2 ** 29));
    view.setUint32(padded.length - 4, input.length << 3);
    const rotate = (x, n) => (x >>> n) | (x << (32 - n));
    for (let start = 0; start < padded.length; start += 64) {
      const w = Array.from({ length: 16 }, (_, i) => view.getInt32(start + i * 4));
      for (let i = 16; i < 64; i++) {
        const s0 = rotate(w[i - 15], 7) ^ rotate(w[i - 15], 18) ^ (w[i - 15] >>> 3);
        const s1 = rotate(w[i - 2], 17) ^ rotate(w[i - 2], 19) ^ (w[i - 2] >>> 10);
        w[i] = (w[i - 16] + s0 + w[i - 7] + s1) | 0;
      }
      let [a, b, c, d, e, f, g, h] = hash;
      for (let i = 0; i < 64; i++) {
        const t1 = (h + (rotate(e, 6) ^ rotate(e, 11) ^ rotate(e, 25)) + ((e & f) ^ (~e & g)) + k[i] + w[i]) | 0;
        const t2 = ((rotate(a, 2) ^ rotate(a, 13) ^ rotate(a, 22)) + ((a & b) ^ (a & c) ^ (b & c))) | 0;
        [h, g, f, e, d, c, b, a] = [g, f, e, (d + t1) | 0, c, b, a, (t1 + t2) | 0];
      }
      [a, b, c, d, e, f, g, h].forEach((value, i) => { hash[i] = (hash[i] + value) | 0; });
    }
    const out = new DataView(new ArrayBuffer(32));
    hash.forEach((value, i) => out.setInt32(i * 4, value));
    return out.buffer;
  }

  // ---------------------------------------------------------------- main frame

  function mainFrame() {
    const tauri = window.__TAURI_INTERNALS__;
    // Without Tauri nobody would answer, so Penpot keeps its own MCP settings.
    if (!tauri?.invoke || !tauri.transformCallback) return;

    /** Operations Rust may ask for, with the time in ms after which Rust stops waiting. */
    const OPERATIONS = new Map([
      ...['get_tree', 'get_selection', 'get_tokens', 'inspect', 'scan_orphans', 'list_libraries', 'create_frame', 'create_shape',
        'add_text_layer', 'update_node_properties', 'apply_design_token', 'delete_nodes', 'list_pages', 'create_page',
        'open_page'].map((op) => [op, 15_000]),
      ...['export_node', 'batch', 'relink', 'connect_library', 'create_file'].map((op) => [op, 60_000]),
    ]);
    /** Tasks whose answers do not reach the client, or only with the fields that Rust knows. */
    const NO_WARNINGS = new Set(['page', 'export_node', 'scan_orphans', 'list_libraries', 'relink', 'connect_library']);
    /** Tasks that change nothing, so there is no undo step to keep apart. */
    const READS = new Set(['page', 'get_tree', 'get_selection', 'get_tokens', 'inspect', 'scan_orphans', 'list_libraries', 'list_pages', 'open_page', 'export_node', 'connect_library']);
    const MAX_ROLLBACKS = 100;
    const MAX_WARNING_IDS = 50;
    /** After this time a task counts as lost, and the next one may start. */
    const TASK_LOST = 75_000;
    const CHANNEL_GAP = 5_000;
    const HEARTBEAT_EVERY = 15_000;
    const HEARTBEAT_LOST = 20_000;
    /** Penpot shows its toolbar some time after the file is opened. */
    const TOOLBAR_GRACE = 12_000;
    const SAVE_WAIT = 20_000;
    /** How long Claude waits for the user to finish a drag or to stop typing, and when the user counts as done. */
    const DRAG_WAIT = 6_000;
    const KEY_WAIT = 3_000;
    /** Penpot and our panels write the last value up to 660 ms after the last key. */
    const CALM = 700;
    const SERVER_WAIT = 25_000;

    // Penpot reads the address of its MCP server from this global. /js/config.js cannot overwrite it.
    Object.defineProperty(window, 'penpotMcpServerURI', { get: () => SENTINEL, set() {}, configurable: false });

    /** The connected plugin: { sid, source, ready, context, seen, asked, tasks }. */
    let session = null;
    /** Rollbacks of rejected changes that no client has heard of: [{ pageIds, shapeIds }]. */
    let undone = [];

    window.addEventListener('message', (event) => {
      if (!isOurs(event) || !event.source || event.source === window) return;
      event.stopImmediatePropagation();
      const { kind, sid, data } = event.data.frame;
      if (kind === 'open') {
        if (session) dropSession('Another connection replaced this one');
        session = { sid, source: event.source, ready: false, context: {}, seen: Date.now(), asked: 0, tasks: new Map() };
        post({ kind: 'open', sid });
      } else if (session?.sid === sid && session.source === event.source) {
        if (kind === 'close') dropSession();
        if (kind === 'data') fromPlugin(JSON.parse(data));
      }
      reportStatus();
    }, true);

    function post(frame) {
      session.source.postMessage(wrap(frame), CFG.origin);
    }
    function toPlugin(message) {
      post({ kind: 'data', sid: session.sid, data: JSON.stringify(message) });
    }

    function fromPlugin(message) {
      session.seen = Date.now();
      if (message.type === 'initialize') {
        session.ready = true;
        session.context = message.session ?? {};
        toPlugin({ type: 'initialized' });
      } else if (message.type === 'context-update') {
        session.context = message.context ?? {};
      } else if (message.type === 'freeze') {
        // The browser suspends the whole page, so an unanswered heartbeat means nothing.
        session.asked = 0;
      } else if (message.id === 'written') {
        claudeWrote();
      } else {
        // The plugin adds all rollbacks since its last answer, whatever this task did, and then forgets them.
        if (Array.isArray(message.rollbacks)) undone = [...undone, ...message.rollbacks].slice(-MAX_ROLLBACKS);
        session.tasks.get(message.id)?.(message);
      }
    }

    /** With a reason the plugin is told, and reconnects by itself if it is still alive. */
    function dropSession(reason) {
      const { sid, source, tasks } = session;
      if (reason && !source.closed) source.postMessage(wrap({ kind: 'close', sid, code: 1001, reason }), CFG.origin);
      session = null;
      for (const settle of tasks.values()) settle(null);
    }

    // ---- status

    /**
     * The design file in the address bar: { id, page }. Penpot 2.20 writes `/?screen=workspace&file-id=…`.
     * Older versions, and links made by them, use `#/workspace?file-id=…` or `#/workspace/<project>/<file>`.
     */
    function openFile() {
      const old = /^#\/workspace(?:\/[^/?]+\/([^/?]+))?\/?(?:\?.*)?$/.exec(location.hash);
      const query = address();
      if (!old && query.get('screen') !== 'workspace') return null;
      const id = query.get('file-id') ?? old?.[1];
      return id ? { id, page: query.get('page-id') } : null;
    }

    /** The query of the address, or in older versions the one behind the hash. */
    function address() {
      return new URLSearchParams(location.hash.startsWith('#/') ? location.hash.split('?')[1] ?? '' : location.search);
    }

    /** What is known about the open file. `title` belongs to the page that was shown before it. */
    let shown = { id: null };
    function track(file) {
      if ((file?.id ?? null) !== shown.id) {
        shown = { id: file?.id ?? null, page: file?.page, since: Date.now(), pageName: null, fileName: null, title: document.title };
      } else if (file && file.page !== shown.page) Object.assign(shown, { page: file.page, pageName: null });
    }

    function currentStatus() {
      const file = openFile();
      track(file);
      if (!file) return null;
      const attached = session?.ready && session.context.fileId === file.id;
      const connected = Boolean(attached && session.context.workspaceState === 'ready');
      const title = document.title !== shown.title && document.title.endsWith(' - Penpot') ? document.title.slice(0, -' - Penpot'.length) : '';
      return {
        file_id: file.id,
        file_name: shown.fileName || (attached && session.context.fileName) || title,
        page_name: shown.pageName || null,
        connected,
        hint: connected ? null : hint(),
      };
    }

    function hint() {
      if (session) return 'Penpot is still loading this file. Try again in a few seconds.';
      const waiting = Date.now() - shown.since < TOOLBAR_GRACE;
      if (document.readyState === 'loading' || (window.penpotFlags === undefined && waiting)) {
        return 'Penpot is still loading this file. Try again in a few seconds.';
      }
      const enabled = String(window.penpotFlags ?? '').split(/[\s,]+/)
        .reduce((on, flag) => (flag === 'enable-mcp' ? true : flag === 'disable-mcp' ? false : on), false);
      if (!enabled) {
        return 'This Penpot server does not offer MCP. Its administrator can turn it on by adding enable-mcp to PENPOT_FLAGS (needs a recent Penpot version).';
      }
      const publicOrigin = originOf(window.penpotPublicURI);
      if (publicOrigin && publicOrigin !== CFG.origin) {
        return `This server calls itself ${publicOrigin}, but this workspace uses ${CFG.origin}. Change the server URL of the workspace to ${publicOrigin}.`;
      }
      // The app's own editor says in `data-claude` what its Claude button knows.
      const claude = document.getElementById('nx-studio')?.dataset.claude;
      if (claude === 'disconnected') return 'Click Claude in the toolbar at the bottom of the window, then Connect.';
      if (claude === 'view') return 'This file can only be viewed, so Claude cannot work in it. Open a file that you may edit.';
      if (claude === 'off' && !waiting) return 'Claude is switched off for this account. Switch it on in Settings, under Access, then click Claude in the toolbar at the bottom of the window, then Connect.';
      if (claude === 'no-key') return 'Claude needs a key first. Make one in Settings, under Access, then click Claude in the toolbar at the bottom of the window, then Connect.';
      if (document.querySelector('[data-testid="mcp-btn"]')) return "Choose MCP > Connect in Penpot's toolbar.";
      if (waiting) return 'Penpot is still loading this file. Try again in a few seconds.';
      return "Penpot shows no MCP button. Turn on MCP and create an MCP key in Penpot under Your account > Integrations, reload this window, then choose MCP > Connect in the toolbar. If MCP is already on, check that the key has not expired and that Penpot's toolbar is visible.";
    }

    function originOf(url) {
      try { return new URL(url).origin; } catch { return null; }
    }

    let reported;
    let retryAt = 0;
    function send(status) {
      const text = JSON.stringify(status);
      if (text === reported || Date.now() < retryAt) return;
      reported = text;
      tauri.invoke('mcp_canvas_status', { status }).catch((error) => {
        console.warn('[studio] canvas status was not accepted', error);
        reported = undefined;
        retryAt = Date.now() + 5_000;
      });
    }
    function reportStatus() {
      const status = currentStatus();
      send(status);
      // The plugin does not report page names. Every answer carries one, so ask for an empty answer.
      if (status?.connected && shown.pageName === null) {
        shown.pageName = '';
        enqueue(() => runTask('page', {}, Date.now() + TASK_LOST));
      }
    }

    function watchPlugin() {
      const now = Date.now();
      if (!session) return;
      if (session.source.closed) dropSession();
      else if (session.asked > session.seen && now - session.asked > HEARTBEAT_LOST) dropSession('No heartbeat');
      else if (session.ready && now - Math.max(session.asked, session.seen) > HEARTBEAT_EVERY) {
        session.asked = now;
        toPlugin({ type: 'heartbeat-request' });
      }
    }

    // Penpot changes the address with pushState, which fires no event.
    setInterval(() => { watchPlugin(); reportStatus(); }, 1_000);
    window.addEventListener('pagehide', () => send(null));
    window.addEventListener('pageshow', (event) => {
      // A page from the history kept its state, but Rust now serves the page that came after it.
      if (event.persisted) subscribe();
      reported = undefined;
      reportStatus();
    });
    reportStatus();

    // ---- commands

    // The plugin switches global flags while it runs a task, so tasks run one after another.
    let queue = Promise.resolve();
    function enqueue(job) {
      queue = queue.then(job).catch((error) => console.warn('[studio] canvas bridge', error));
    }

    /**
     * Opens a private channel for commands. The event system would also work, but a page that may
     * listen to events can listen to those of other windows. Rust keeps one channel per window, so
     * the channel of a page that was reloaded ends here.
     */
    function subscribe() {
      // Tauri numbers the messages. It hands over large ones with a detour, so they can arrive late.
      const early = new Map();
      let next = 0;
      let gap;
      const deliver = () => {
        for (; early.has(next); next++) {
          const message = early.get(next);
          early.delete(next);
          if (message?.event === 'mcp://command') onCommand(message.payload);
        }
        clearTimeout(gap);
        // A message that got lost on the detour must not hold up the others for ever.
        if (early.size) gap = setTimeout(() => { next = Math.min(...early.keys()); deliver(); }, CHANNEL_GAP);
      };
      const id = tauri.transformCallback(({ message, index, end }) => {
        if (end) tauri.unregisterCallback?.(id);
        else if (index >= next) {
          early.set(index, message);
          deliver();
        }
      });
      tauri.invoke('mcp_canvas_subscribe', { channel: `__CHANNEL__:${id}` })
        .catch((error) => console.warn('[studio] cannot receive canvas commands', error));
    }
    subscribe();

    function onCommand(command) {
      const { request_id: requestId, op, args } = command ?? {};
      if (typeof requestId !== 'string') return;
      const received = Date.now();
      enqueue(async () => {
        const result = await execute(op, args, received).catch((error) => failure(`CANVAS_ERROR: ${error?.message ?? error}`));
        // Rust refuses answers it no longer waits for.
        await tauri.invoke('mcp_command_response', { requestId, result }).catch(() => {});
        reportStatus();
      });
    }

    async function execute(op, args, received) {
      const patience = OPERATIONS.get(op);
      if (!patience) return failure(`CANVAS_ERROR: unknown operation ${JSON.stringify(op)}`);
      if (op === 'create_file') {
        // It has to be done before Rust stops waiting, or the client would create the file again.
        if (Date.now() > received + patience - SAVE_WAIT - SERVER_WAIT) return failure('CANVAS_ERROR: the window was busy for too long; no file was created');
        return createFile(args ?? {});
      }
      const status = currentStatus();
      if (!status) return failure('CANVAS_OFFLINE: no design file is open in this window.');
      if (!status.connected) return failure(`CANVAS_OFFLINE: ${status.hint}`);
      return runTask(op, args ?? {}, received + patience);
    }

    const failure = (error) => ({ ok: false, error });

    /** Creates a file as the person who is signed in to this window, and opens it here. */
    async function createFile({ name, project }) {
      const projects = await server('get-all-projects');
      const shownTeam = address().get('team-id');
      const team = (projects.find((p) => p.teamId === shownTeam) ?? projects.find((p) => p.isDefaultTeam) ?? projects[0])?.teamId;
      const inTeam = projects.filter((p) => p.teamId === team);
      const wanted = project?.trim().toLowerCase();
      const target = inTeam.find((p) => (project == null ? p.isDefault : p.id === wanted || p.name.trim().toLowerCase() === wanted));
      if (!target) {
        const names = inTeam.slice(0, 30).map((p) => JSON.stringify(p.name)).join(', ');
        return failure(`PROJECT_NOT_FOUND: the team that is open has no project ${JSON.stringify(project ?? 'Drafts')}. Its projects: ${names || 'none'}`);
      }
      if (!(await saved())) return failure('UNSAVED_CHANGES: Penpot has not saved the last changes of the file that is open, so no other file was created');
      const file = await server('create-file', { name, 'project-id': target.id });
      showFile(team, file.id);
      return { ok: true, data: { file_id: file.id, file_name: file.name, project: target.name } };
    }

    /** Calls the Penpot server like the page itself does. Throws what `failure` should say. */
    async function server(method, params = {}) {
      const response = await fetch(new URL(`api/main/methods/${method}`, location.origin + location.pathname), {
        method: 'POST',
        headers: { 'Content-Type': 'application/json', Accept: 'application/json' },
        body: JSON.stringify(params),
        signal: AbortSignal.timeout(SERVER_WAIT / 2),
      }).catch(() => { throw new Error('the Penpot server did not answer'); });
      const answer = await response.json().catch(() => null);
      if (response.ok && answer) return answer;
      if (response.status === 401) throw new Error('nobody is signed in to Penpot in this window. Ask the user to sign in there');
      throw new Error(`the Penpot server refused ${method} (${[response.status, answer?.code].filter(Boolean).join(', ')})`);
    }

    /** Leaving the file while changes still wait could lose them. Older versions only show it in their header. */
    async function saved() {
      const header = ['pending', 'saving', 'retrying', 'error'].map((state) => `[class*="left_header__${state}-status"]`).join();
      const waiting = () => (typeof window.debug?.persistenceState === 'function' ? window.debug.persistenceState().clean !== true : document.querySelector(header));
      for (const end = Date.now() + SAVE_WAIT; waiting(); await pause(200)) if (Date.now() > end) return false;
      return true;
    }
    const pause = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

    /** Moves inside of the page: loading it again would disconnect MCP. */
    function showFile(team, file) {
      const place = new URLSearchParams({ 'team-id': team, 'file-id': file });
      if (new URLSearchParams(location.search).has('screen')) {
        history.pushState(null, '', `${location.pathname}?screen=workspace&${place}`);
        window.dispatchEvent(new PopStateEvent('popstate'));
      } else location.hash = `#/workspace?${place}`;
    }

    // ---- undo. The user and Claude share one history, and a step must never hold work of both.

    /** When the user last did something here, and whether a button is down. */
    let touched = 0;
    let pressed = false;
    let closeStep = () => {};
    /** Claude's step, while it is open, and whether everything in it is written. */
    let block;
    let written = true;
    // The bridge runs before Penpot's own scripts, so the step is closed before Penpot hears of the same event.
    // A field of our panels writes its value when it loses the focus, also to another window.
    for (const type of ['pointerdown', 'pointerup', 'pointercancel', 'keydown', 'keyup', 'beforeinput', 'drop', 'change', 'blur', 'studio-user-writes']) {
      window.addEventListener(type, (event) => {
        touched = Date.now();
        if (type.startsWith('pointer')) pressed = type === 'pointerdown';
        // A button that is released in another window is never reported here.
        if (type === 'blur' && event.target === window) pressed = false;
        closeStep();
      }, true);
    }

    /**
     * Penpot applies some changes, such as tokens, a moment after the operation that asked for them. They stay
     * in its undo step until the user does something.
     */
    async function openStep() {
      const place = openFile(), asked = Date.now();
      let released = asked;
      while (pressed ? Date.now() - asked < DRAG_WAIT : Date.now() - touched < CALM && Date.now() - released < KEY_WAIT) {
        if (pressed) released = Date.now();
        await pause(50);
      }
      // A drag is one step of the user's own, and a change that Claude makes meanwhile would become part of it.
      if (pressed) throw new Error('the user is dragging something in this window; nothing was changed. Try again in a moment.');
      // What names no layer goes onto the page that is open.
      const now = openFile();
      if (now?.id !== place?.id || (place?.page && now?.page !== place.page)) throw new Error('the user opened another page or file meanwhile; nothing was changed. Read the canvas again.');
      // engine.js ends the user's own open steps, and goes on with a text that is being typed when Claude is done.
      window.dispatchEvent(new Event('studio-claude-starts'));
      written = false;
      const history = window.ɵcontext?.history;
      if (!history || Date.now() - touched < CALM) return;
      block = history.undoBlockBegin();
      closeStep = () => {
        closeStep = () => {};
        history.undoBlockFinish(block);
        block = undefined;
        if (written) claudeWrote();
      };
    }
    /** The plugin says so at once. Its answer comes only when Penpot has saved, which a user who types on puts off. */
    function claudeWrote() {
      written = true;
      if (!block) window.dispatchEvent(new Event('studio-claude-ends'));
    }

    async function runTask(op, args, deadline) {
      if (READS.has(op)) return askPlugin(op, args, deadline);
      await openStep();
      try {
        return await askPlugin(op, args, deadline);
      } finally {
        closeStep();
        claudeWrote();
      }
    }

    async function askPlugin(op, args, deadline) {
      if (!session?.ready) return failure('CANVAS_OFFLINE: Penpot disconnected its MCP plugin.');
      const { tasks } = session;
      const id = randomId();
      let timer;
      const response = await new Promise((settle) => {
        tasks.set(id, settle);
        timer = setTimeout(settle, TASK_LOST, { success: false, error: 'the operation did not finish' });
        toPlugin({ id, task: 'executeCode', params: { code: program(op, args, deadline) } });
      });
      clearTimeout(timer);
      tasks.delete(id);

      if (!response) return failure('CANVAS_OFFLINE: Penpot disconnected its MCP plugin while the operation was running; changes may have been applied.');
      const result = response.data?.result;
      if (!response.success || typeof result?.ok !== 'boolean') {
        const text = String(response.error ?? 'the plugin gave no result').replace(/^Error handling task: /, '');
        return failure(/^Serialised response size/.test(text)
          ? 'RESPONSE_TOO_LARGE: the answer is larger than 15 MB; ask for less, or export with a lower scale'
          : `CANVAS_ERROR: ${text}`);
      }
      const { page, ...answer } = result;
      if (answer.data?.parts) answer.data = await joinImages(answer.data);
      if (page && page.fileId === shown.id) Object.assign(shown, { pageName: page.name, fileName: page.fileName });
      if (answer.ok && undone.length && !NO_WARNINGS.has(op)) {
        answer.data.warning = rollbackWarning();
        undone = [];
      }
      return answer;
    }

    function rollbackWarning() {
      const ids = (key) => [...new Set(undone.flatMap((rollback) => rollback?.[key] ?? []))];
      const nodes = ids('shapeIds');
      const more = nodes.length > MAX_WARNING_IDS ? ` and ${nodes.length - MAX_WARNING_IDS} others` : '';
      return {
        message: `The Penpot server rejected earlier changes to these nodes${more}, by you or by the user, and Penpot undid them. Read the canvas again.`,
        page_ids: ids('pageIds').slice(0, MAX_WARNING_IDS),
        node_ids: nodes.slice(0, MAX_WARNING_IDS),
      };
    }

    /** Draws exported nodes at their places on the page, on Penpot's default canvas colour. */
    async function joinImages({ mime, parts }) {
      const canvas = document.createElement('canvas');
      Object.assign(canvas, { width: parts.width, height: parts.height });
      const context = canvas.getContext('2d');
      context.fillStyle = '#E8E9EA';
      context.fillRect(0, 0, parts.width, parts.height);
      for (const { data, x, y } of parts.images) {
        const bitmap = await createImageBitmap(new Blob([Uint8Array.from(atob(data), (c) => c.charCodeAt(0))], { type: 'image/png' }));
        context.drawImage(bitmap, Math.round(x - bitmap.width / 2), Math.round(y - bitmap.height / 2));
        bitmap.close();
      }
      return { mime, data_base64: canvas.toDataURL(mime, 0.92).split(',')[1], width: parts.width, height: parts.height };
    }

    /**
     * Code for the plugin. The library is a constant, `op` comes from a fixed list, and arguments
     * travel as a JSON string in which every character except letters, digits, underscores and
     * spaces is escaped. So arguments can neither end the string nor contain text that the
     * plugin's sandbox refuses to compile.
     */
    function program(op, args, deadline) {
      const literal = JSON.stringify(args)
        .replace(/[^\w ]/g, (char) => `\\u${char.charCodeAt(0).toString(16).padStart(4, '0')}`);
      return `return (${canvasLibrary})(penpot, "${op}", JSON.parse("${literal}"), ${deadline});\n`;
    }
  }

  // ---------------------------------------------------------------- canvas operations

  /**
   * Runs inside the plugin's sandbox. Its source text is sent there, so it can use nothing from
   * the scopes above.
   */
  async function canvasLibrary(penpot, op, args, deadline) {
    const MAX_BASE64 = 14_900_000;
    /** Penpot renders on the main thread, so a huge image would freeze the window. */
    const MAX_PIXELS = 40e6;
    const MAX_PAGE_SIDE = 4_096;
    const MAX_PAGE_NODES = 40;
    const TEXT_PREVIEW = 300;
    const UUID = /^[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}$/i;

    const fail = (code, text) => { throw new Error(`${code}: ${text}`); };
    const show = (value) => JSON.stringify(String(value).slice(0, 80));
    const plain = (value) => (value === undefined ? undefined : JSON.parse(JSON.stringify(value)));
    const round = (n) => Math.round(n * 100) / 100;
    const given = (...values) => values.some((value) => value !== undefined);
    const isText = (shape) => shape.type === 'text';

    /** Arguments arrive in snake_case; the plugin API uses camelCase. Only keys change. */
    const camel = (value) => {
      if (Array.isArray(value)) return value.map(camel);
      if (value === null || typeof value !== 'object') return value;
      return Object.fromEntries(Object.entries(value).map(([key, v]) => [key.replace(/_([a-z])/g, (_, c) => c.toUpperCase()), camel(v)]));
    };

    const page = () => penpot.currentPage ?? fail('CANVAS_ERROR', 'no page is open');
    const find = (id) => (typeof id === 'string' && UUID.test(id) ? page().getShapeById(id) : null);
    const need = (id) => find(id) ?? fail('NODE_NOT_FOUND', `${show(id)} is not on the current page`);
    const list = (value, name) => (Array.isArray(value) && value.length ? value : fail('CANVAS_ERROR', `${name} must be a list with at least one item`));
    const isRoot = (shape) => shape.id === page().root.id;
    const changeable = (id) => {
      const shape = need(id);
      return isRoot(shape) ? fail('CANVAS_ERROR', 'the page itself cannot be changed') : shape;
    };

    /** x and y are positions on the page, also for nested nodes. */
    const brief = (s) => ({
      id: s.id, name: s.name, type: s.type, x: round(s.x), y: round(s.y), width: round(s.width), height: round(s.height),
    });
    const isOrphan = (s) => s.isComponentCopyInstance() && s.isComponentHead() && !s.component();
    const clip = (text) => (text.length > TEXT_PREVIEW ? `${text.slice(0, TEXT_PREVIEW)}…` : text);

    // ---- styles

    const COMMON = ['name', 'x', 'y', 'width', 'height', 'rotation', 'opacity', 'hidden', 'blocked', 'borderRadius', 'fillColor',
      'fillOpacity', 'fills', 'strokeColor', 'strokeWidth', 'strokes', 'shadows', 'blendMode', 'layout', 'layoutChild'];
    const TEXT = ['characters', 'fontFamily', 'fontSize', 'fontWeight', 'fontStyle', 'lineHeight', 'letterSpacing', 'align',
      'verticalAlign', 'growType', 'color'];
    const LAYOUT = ['type', 'direction', 'wrap', 'rowGap', 'columnGap', 'padding', 'alignItems', 'justifyContent',
      'horizontalSizing', 'verticalSizing'];
    const LAYOUT_CHILD = ['horizontalSizing', 'verticalSizing', 'absolute', 'alignSelf'];

    const only = (object, allowed, what) => {
      const unknown = Object.keys(object).filter((key) => !allowed.includes(key));
      if (unknown.length) fail('CANVAS_ERROR', `${what} does not support ${unknown.map(show).join(', ')}`);
    };

    const gradient = (g) => ({ width: 1, ...g, stops: g.stops.map((stop) => ({ opacity: 1, ...stop })) });
    const fill = (f) => (f.fillColorGradient
      ? { fillOpacity: 1, ...f, fillColorGradient: gradient(f.fillColorGradient) }
      : { fillOpacity: 1, ...f });
    const stroke = (s) => ({ strokeStyle: 'solid', strokeAlignment: 'center', strokeOpacity: 1, strokeWidth: 1, ...s });
    const shadow = ({ color, opacity, ...s }) => ({
      style: 'drop-shadow', offsetX: 0, offsetY: 4, blur: 8, spread: 0, hidden: false, ...s,
      color: { color: color ?? '#000000', opacity: opacity ?? 0.2 },
    });

    /** Weight and style exist only as variants of a font. */
    function setFont(text, { fontFamily, fontWeight, fontStyle }) {
      let font;
      if (fontFamily !== undefined) {
        const wanted = String(fontFamily).trim().toLowerCase();
        font = penpot.fonts.findAllByName(String(fontFamily).trim())
          .find((f) => [f.name, f.fontFamily].some((name) => name?.toLowerCase() === wanted));
        if (!font) fail('FONT_NOT_AVAILABLE', `Penpot has no font named ${show(fontFamily)}`);
      } else {
        font = penpot.fonts.findById(text.fontId) ?? fail('FONT_NOT_AVAILABLE', 'this text mixes fonts; give font_family as well');
      }
      const variants = [...font.variants];
      const weight = fontWeight === undefined ? null : String(fontWeight);
      const pick = (w, style) => variants.find((v) => v.fontWeight === w && v.fontStyle === style);
      let variant;
      if (weight === null && fontStyle === undefined) {
        // Keep the current look if the new font has it.
        variant = pick(text.fontWeight, text.fontStyle) ?? pick('400', 'normal') ?? variants[0];
      } else {
        const style = fontStyle ?? (text.fontStyle === 'italic' && pick(weight, 'italic') ? 'italic' : 'normal');
        variant = pick(weight ?? text.fontWeight, style) ?? (weight === null ? pick('400', style) : undefined);
        if (!variant) {
          const available = [...new Set(variants.map((v) => `${v.fontWeight}${v.fontStyle === 'italic' ? ' italic' : ''}`))].join(', ');
          fail('FONT_NOT_AVAILABLE', `${show(font.name)} has no variant ${weight ?? ''} ${style}; available: ${available}`);
        }
      }
      font.applyToText(text, variant);
    }

    function setLayout(shape, options) {
      only(options, LAYOUT, 'layout');
      if (shape.type !== 'board') fail('CANVAS_ERROR', 'layout applies to frames only');
      if ((options.type ?? 'flex') !== 'flex') fail('CANVAS_ERROR', 'the only supported layout type is "flex"');
      if (shape.grid) fail('CANVAS_ERROR', 'this frame already has a grid layout');
      const flex = shape.flex ?? shape.addFlexLayout();
      const { direction, wrap, padding, rowGap, columnGap, alignItems, justifyContent, horizontalSizing, verticalSizing } = options;
      if (direction !== undefined) flex.dir = direction;
      if (wrap !== undefined) flex.wrap = typeof wrap === 'boolean' ? (wrap ? 'wrap' : 'nowrap') : wrap;
      if (padding !== undefined) {
        const sides = Array.isArray(padding) ? padding : [padding, padding, padding, padding];
        if (sides.length !== 4) fail('CANVAS_ERROR', 'padding must be a number or [top, right, bottom, left]');
        [flex.topPadding, flex.rightPadding, flex.bottomPadding, flex.leftPadding] = sides;
      }
      for (const [key, value] of Object.entries({ rowGap, columnGap, alignItems, justifyContent })) {
        if (value !== undefined) flex[key] = value;
      }
      for (const [key, value] of Object.entries({ horizontalSizing, verticalSizing })) {
        if (value === undefined) continue;
        // "fill" describes the place of this frame inside its own parent.
        if (value !== 'fill') flex[key] = value;
        else (shape.layoutChild ?? fail('CANVAS_ERROR', 'sizing "fill" needs a parent with a layout'))[key] = value;
      }
    }

    function setProperties(shape, p) {
      only(p, [...COMMON, ...TEXT], 'this operation');
      const text = isText(shape);
      const misplaced = text ? [] : TEXT.filter((key) => p[key] !== undefined);
      if (misplaced.length) fail('CANVAS_ERROR', `${misplaced.join(', ')} can be set on text only`);

      for (const key of ['name', 'opacity', 'blendMode', 'hidden', 'blocked']) if (p[key] !== undefined) shape[key] = p[key];

      if (text) {
        if (p.characters !== undefined) {
          shape.characters = p.characters || fail('CANVAS_ERROR', 'characters must not be empty; delete the node instead');
        }
        if (given(p.fontFamily, p.fontWeight, p.fontStyle)) setFont(shape, p);
        for (const key of ['fontSize', 'lineHeight', 'letterSpacing']) if (p[key] !== undefined) shape[key] = String(p[key]);
        for (const key of ['align', 'verticalAlign']) if (p[key] !== undefined) shape[key] = p[key];
      }

      if (p.borderRadius !== undefined) {
        if (Array.isArray(p.borderRadius)) {
          [shape.borderRadiusTopLeft, shape.borderRadiusTopRight, shape.borderRadiusBottomRight, shape.borderRadiusBottomLeft] = p.borderRadius;
        } else shape.borderRadius = p.borderRadius;
      }

      const color = p.fillColor ?? p.color;
      if (p.fills !== undefined) shape.fills = p.fills.map(fill);
      if (color !== undefined) shape.fills = [fill({ fillColor: color, fillOpacity: p.fillOpacity ?? 1 })];
      else if (p.fillOpacity !== undefined) {
        const [first, ...rest] = Array.isArray(shape.fills) ? plain(shape.fills) : [];
        if (!first) fail('CANVAS_ERROR', 'fill_opacity needs a fill; give fill_color as well');
        shape.fills = [{ ...first, fillOpacity: p.fillOpacity }, ...rest];
      }
      if (p.strokes !== undefined) shape.strokes = p.strokes.map(stroke);
      if (given(p.strokeColor, p.strokeWidth)) {
        const [first, ...rest] = Array.isArray(shape.strokes) ? plain(shape.strokes) : [];
        const changed = { ...(first ?? { strokeColor: '#000000' }) };
        if (p.strokeColor !== undefined) {
          delete changed.strokeColorGradient;
          changed.strokeColor = p.strokeColor;
        }
        if (p.strokeWidth !== undefined) changed.strokeWidth = p.strokeWidth;
        shape.strokes = [stroke(changed), ...rest];
      }
      if (p.shadows !== undefined) shape.shadows = p.shadows.map(shadow);

      if (given(p.width, p.height)) {
        const fixed = shape.growType === 'fixed';
        shape.resize(p.width ?? shape.width, p.height ?? shape.height);
        // A box that grows with its text keeps the width it was given and follows the text downwards.
        // Always name the mode: when `resize` changes it, Penpot 2.20 waits for a layout that never comes.
        if (text && !fixed && p.growType === undefined) shape.growType = p.height === undefined ? 'auto-height' : 'fixed';
      }
      // Resizing turns automatic sizes into fixed ones, so these come later.
      if (text && p.growType !== undefined) shape.growType = p.growType;
      if (p.layout !== undefined) setLayout(shape, p.layout);
      if (p.layoutChild !== undefined) {
        only(p.layoutChild, LAYOUT_CHILD, 'layout_child');
        const child = shape.layoutChild ?? fail('CANVAS_ERROR', 'layout_child needs a parent with a layout');
        for (const [key, value] of Object.entries(p.layoutChild)) child[key] = value;
        // Text that fills the width of its parent should wrap there.
        if (text && p.layoutChild.horizontalSizing === 'fill' && p.growType === undefined && shape.growType === 'auto-width') shape.growType = 'auto-height';
      }
      // A layout decides where its children go.
      if (!shape.layoutChild || shape.layoutChild.absolute) {
        if (p.x !== undefined) shape.parentX = p.x;
        if (p.y !== undefined) shape.parentY = p.y;
      }
      if (p.rotation !== undefined) shape.rotation = p.rotation;
    }

    // ---- writing. Each step returns { id?, finish }; `finish` runs once the layout is up to date.

    function create(make, { parentId, ...style }) {
      const parent = parentId === undefined ? page().root : need(parentId);
      if (!['board', 'group', 'boolean'].includes(parent.type)) fail('CANVAS_ERROR', `${show(parent.name)} is a ${parent.type} and cannot contain other nodes`);
      const shape = make();
      try {
        // Penpot places new nodes at the origin of the page; positions count from the parent.
        const start = { x: shape.type === 'path' ? shape.x : 0, y: shape.type === 'path' ? shape.y : 0 };
        if (!isRoot(parent)) parent.appendChild(shape);
        setProperties(shape, { ...start, ...style });
      } catch (error) {
        shape.remove();
        throw error;
      }
      return changed(shape.id);
    }
    const changed = (id) => ({ id, finish: () => { const shape = find(id); return shape ? brief(shape) : { id, deleted: true }; } });

    const tokenSets = () => [...(penpot.library.local.tokens?.sets ?? [])];
    function findToken(name) {
      const matches = tokenSets().flatMap((set) => [...set.tokens].filter((t) => t.name === name).map((token) => ({ set, token })));
      // Later sets win, as in Penpot.
      const active = matches.filter(({ set }) => set.active).at(-1);
      if (active) return active.token;
      return fail('TOKEN_NOT_FOUND', matches.length
        ? `${show(name)} exists only in the inactive set ${show(matches[0].set.name)}`
        : `this file has no token named ${show(name)}`);
    }

    /**
     * What Penpot sets when no property is named. Naming them keeps Penpot from removing a token that
     * a node has on another property. Spacing is left to Penpot, which looks at the layout of each node.
     */
    const USUAL_PROPERTIES = {
      color: ['fill'],
      borderRadius: ['borderRadiusTopLeft', 'borderRadiusTopRight', 'borderRadiusBottomRight', 'borderRadiusBottomLeft'],
      sizing: ['width', 'height'],
      dimension: ['width', 'height'],
      number: ['rotation'],
      borderWidth: ['strokeWidth'],
    };
    const TOKEN_WAIT = 3_000;
    let tokensUntil;

    const STEPS = {
      create_frame: (a) => create(() => penpot.createBoard(), a),
      create_shape({ shape, pathData, ...style }) {
        const makers = {
          rectangle: () => penpot.createRectangle(),
          ellipse: () => penpot.createEllipse(),
          path() {
            const path = penpot.createPath();
            path.d = pathData;
            // Penpot gives new paths a black outline.
            path.strokes = [];
            return path;
          },
        };
        if (!Object.hasOwn(makers, shape)) fail('CANVAS_ERROR', 'shape must be rectangle, ellipse or path');
        if ((shape === 'path') !== (typeof pathData === 'string' && pathData !== '')) fail('CANVAS_ERROR', 'path_data belongs to shape "path", which requires it');
        return create(makers[shape], style);
      },
      add_text_layer({ characters, ...style }) {
        if (typeof characters !== 'string' || !characters) fail('CANVAS_ERROR', 'characters must not be empty');
        // Penpot derives the layer name from the text; keep it to one short line.
        const name = characters.replace(/\s+/g, ' ').trim().slice(0, 60) || 'Text';
        return create(() => penpot.createText(characters), { name, ...style });
      },
      update_node_properties({ nodeId, properties }) {
        const shape = changeable(nodeId);
        setProperties(shape, properties ?? {});
        return changed(shape.id);
      },
      apply_design_token({ token: name, nodeIds, properties }) {
        const token = findToken(name);
        const shapes = list(nodeIds, 'node_ids').map(changeable);
        const wanted = properties?.length ? properties : USUAL_PROPERTIES[token.type];
        const has = (shape) => {
          const applied = shape.tokens;
          return wanted ? wanted.every((p) => applied[p] === name) : Object.values(applied).includes(name);
        };
        // Penpot removes a token that is applied a second time.
        const missing = shapes.filter((shape) => !has(shape));
        if (missing.length) token.applyToShapes(missing, wanted);
        return {
          async finish() {
            // Penpot ignores tokens that do not fit a node without an error. All of them share one wait.
            tokensUntil ??= Date.now() + TOKEN_WAIT;
            while (Date.now() < tokensUntil && !shapes.every(has)) await new Promise((resolve) => setTimeout(resolve, 100));
            const applied = shapes.filter(has).map((s) => s.id);
            const refused = shapes.filter((s) => !has(s)).map((s) => s.id);
            return { token: token.name, type: token.type, applied, ...(refused.length ? { not_applied: refused } : {}) };
          },
        };
      },
      delete_nodes({ nodeIds }) {
        const ids = [...new Set(list(nodeIds, 'node_ids'))];
        ids.map(changeable);
        // Deleting a parent also deletes its children, which may be in the list too.
        for (const id of ids) find(id)?.remove();
        return { finish: () => ({ deleted: ids }) };
      },
    };

    /** The nodes that an operation created, changed or deleted, from its answer. */
    const nodesIn = (data) => [data.id, data.applied, data.deleted, data.results?.map(nodesIn)].flat(3);

    /** Nodes whose changes the server rejected while this command ran. */
    const rejected = new Set();
    function watchRollbacks() {
      try {
        return penpot.on('contentrollback', ({ shapeIds }) => { for (const id of shapeIds) rejected.add(id); });
      } catch {
        return undefined; // This version of Penpot does not report rollbacks.
      }
    }

    let block;
    const closeBlock = () => {
      if (!block) return;
      penpot.history.undoBlockFinish(block);
      block = undefined;
      try {
        penpot.ui.sendMessage({ type: 'task-response', response: { id: 'written' } });
      } catch { /* The page learns it from the answer. */ }
    };
    /** Everything is written by now, and what the user does while this waits is not part of it. */
    const settle = () => { closeBlock(); return penpot.waitForLayoutUpdate(2_000).catch(() => {}); };

    async function batch({ operations }) {
      list(operations, 'operations').forEach((step, i) => {
        if (!Object.hasOwn(STEPS, step?.op)) fail('BATCH_FAILED', `operation ${i}: ${show(step?.op)} cannot be used in a batch. Nothing was applied.`);
      });
      const done = [];
      const at = async (i, work) => {
        try {
          return await work();
        } catch (error) {
          const applied = done.length === 0 ? 'Nothing was applied before it.'
            : `Operations 0 to ${done.length - 1} were applied and stay on the canvas.`;
          return fail('BATCH_FAILED', `operation ${i} (${operations[i].op}): ${error.message} ${applied}`);
        }
      };
      const reference = (value) => {
        const index = typeof value === 'string' ? /^\$(\d+)(\.id)?$/.exec(value)?.[1] : undefined;
        if (index === undefined) return value;
        return done[Number(index)]?.id ?? fail('NODE_NOT_FOUND', `${show(value)} does not refer to an earlier operation that creates or updates a node.`);
      };
      for (const [i, step] of operations.entries()) {
        done.push(await at(i, () => {
          const input = { ...step.args };
          for (const key of ['parentId', 'nodeId']) if (input[key] !== undefined) input[key] = reference(input[key]);
          if (Array.isArray(input.nodeIds)) input.nodeIds = input.nodeIds.map(reference);
          return STEPS[step.op](input);
        }));
      }
      await settle();
      const results = [];
      for (const [i, step] of done.entries()) results.push(await at(i, () => step.finish()));
      return { results };
    }

    // ---- libraries

    const connectedLibrary = (id) => penpot.library.connected.find((library) => library.id === id);

    async function relink({ libraryId, pairs }) {
      const library = connectedLibrary(libraryId)
        ?? fail('LIBRARY_NOT_FOUND', `${show(libraryId)} is not connected to this file; connect it first`);
      const components = new Map(library.components.map((component) => [component.id, component]));
      const selected = penpot.selection.map((shape) => shape.id);
      const replaced = new Map();
      const results = list(pairs, 'pairs').map(({ nodeId, componentId }) => {
        const answer = (status, more) => ({ node_id: nodeId, status, ...more });
        const node = find(nodeId);
        const component = components.get(componentId);
        if (!node) return answer('node_not_found');
        if (!component) return answer('component_not_found');
        try {
          if (!node.isComponentHead()) return answer('failed', { detail: 'this node is not a component instance' });
          const parent = node.parent;
          const before = new Set(parent.children.map((child) => child.id));
          node.swapComponent(component);
          // Penpot replaces the node, so it gets a new id.
          const id = find(parent.id).children.map((child) => child.id).find((child) => !before.has(child)) ?? nodeId;
          if (find(id)?.component()?.id !== componentId) return answer('failed', { detail: 'Penpot did not swap the component' });
          replaced.set(nodeId, id);
          return answer('relinked', { new_node_id: id });
        } catch (error) {
          return answer('failed', { detail: String(error.message) });
        }
      });
      // Swapping selects the new nodes; give the user the old selection back.
      if (replaced.size) penpot.selection = selected.map((id) => find(replaced.get(id) ?? id)).filter(Boolean);
      return { results };
    }

    // ---- reading

    function getTree({ rootId, depth = 4, maxNodes = 500 }) {
      const describe = (s) => {
        const node = brief(s);
        if (s.hidden) node.hidden = true;
        if (isText(s)) node.characters = clip(s.characters);
        if (s.isComponentHead()) {
          const component = s.component();
          node.component = component ? { id: component.id, name: component.name, libraryId: component.libraryId } : { orphaned: true };
        }
        if (s.flex) node.layout = 'flex';
        else if (s.grid) node.layout = 'grid';
        return node;
      };
      const start = rootId === undefined ? page().root : need(rootId);
      const root = describe(start);
      const queue = [[start, root, depth]];
      let count = 1;
      let truncated = false;
      // Level by level, so that a large page is cut off at the bottom and not at the side.
      for (let i = 0; i < queue.length; i++) {
        const [shape, node, left] = queue[i];
        const children = shape.children ?? [];
        if (!children.length) continue;
        const room = left > 0 ? Math.min(children.length, maxNodes - count) : 0;
        if (room < children.length) node.childCount = children.length;
        if (left > 0 && room < children.length) truncated = true;
        if (room > 0) {
          node.children = children.slice(0, room).map((child) => {
            const described = describe(child);
            queue.push([child, described, left - 1]);
            return described;
          });
          count += room;
        }
      }
      return {
        file_id: penpot.currentFile.id, file_name: penpot.currentFile.name, page_id: page().id, page_name: page().name,
        root, node_count: count, truncated,
      };
    }

    function describeFully(s, includeCss) {
      const node = {
        ...brief(s), parentId: s.parent?.id, parentX: round(s.parentX), parentY: round(s.parentY),
        opacity: s.opacity, rotation: s.rotation, blendMode: s.blendMode, hidden: s.hidden, blocked: s.blocked,
        fills: s.fills, strokes: s.strokes, shadows: s.shadows,
        borderRadius: [s.borderRadiusTopLeft, s.borderRadiusTopRight, s.borderRadiusBottomRight, s.borderRadiusBottomLeft],
        tokens: s.tokens,
      };
      if (s.flex) {
        const f = s.flex;
        node.layout = {
          type: 'flex', direction: f.dir, wrap: f.wrap, rowGap: f.rowGap, columnGap: f.columnGap,
          padding: [f.topPadding, f.rightPadding, f.bottomPadding, f.leftPadding], alignItems: f.alignItems, justifyContent: f.justifyContent,
          horizontalSizing: f.horizontalSizing, verticalSizing: f.verticalSizing,
        };
      } else if (s.grid) node.layout = { type: 'grid' };
      if (s.layoutChild) {
        const { horizontalSizing, verticalSizing, absolute, alignSelf } = s.layoutChild;
        node.layoutChild = { horizontalSizing, verticalSizing, absolute, alignSelf };
      }
      if (isText(s)) {
        node.text = Object.fromEntries(['characters', 'fontFamily', 'fontSize', 'fontWeight', 'fontStyle', 'lineHeight', 'letterSpacing',
          'align', 'verticalAlign', 'growType', 'textTransform', 'textDecoration'].map((key) => [key, s[key]]));
      }
      if (s.isComponentInstance()) {
        const component = s.component();
        node.component = component ? { id: component.id, name: component.name, libraryId: component.libraryId } : { orphaned: true };
      }
      if (includeCss) node.css = penpot.generateStyle([s], { type: 'css', includeChildren: false });
      return plain(node);
    }

    function base64(bytes) {
      let binary = '';
      for (let i = 0; i < bytes.length; i += 0x8000) binary += String.fromCharCode(...bytes.subarray(i, i + 0x8000));
      return btoa(binary);
    }

    async function render(shape, type, scale) {
      const pixels = shape.width * shape.height * scale * scale;
      if (pixels > MAX_PIXELS) fail('RESPONSE_TOO_LARGE', `the image would have ${Math.round(pixels / 1e6)} megapixels; use a lower scale or a smaller node`);
      const bytes = await shape.export({ type, scale });
      return bytes?.length ? bytes : fail('CANVAS_ERROR', `Penpot returned an empty image of ${show(shape.name)}`);
    }

    async function exportNode({ nodeId, format = 'png', scale = 1 }) {
      const types = { png: 'image/png', jpeg: 'image/jpeg', webp: 'image/webp', svg: 'image/svg+xml', pdf: 'application/pdf' };
      if (!Object.hasOwn(types, format)) fail('CANVAS_ERROR', `format must be one of ${Object.keys(types).join(', ')}`);
      if (!(scale > 0)) fail('CANVAS_ERROR', 'scale must be a positive number');
      const mime = types[format];
      const wanted = nodeId !== undefined ? [need(nodeId)] : penpot.selection.length ? [...penpot.selection] : [page().root];
      const nodes = wanted.flatMap((s) => (isRoot(s) ? s.children.filter((child) => !child.hidden) : [s]));
      if (nodes.length === 0) fail('CANVAS_ERROR', 'there is nothing visible to export on this page');
      if (nodes.length > 1) return { mime, parts: await exportTogether(nodes, format, scale) };

      const bytes = await render(nodes[0], format, scale);
      if (bytes.length * 4 / 3 > MAX_BASE64) {
        fail('RESPONSE_TOO_LARGE', `the image has ${round(bytes.length / 1e6)} MB; use a lower scale, the format jpeg, or a smaller node`);
      }
      const answer = { mime, data_base64: base64(bytes) };
      if (format === 'png') {
        // The size is in the first chunk of every PNG file.
        const number = (at) => bytes[at] * 2 ** 24 + bytes[at + 1] * 2 ** 16 + bytes[at + 2] * 2 ** 8 + bytes[at + 3];
        Object.assign(answer, { width: number(16), height: number(20) });
      }
      return answer;
    }

    /** Penpot exports one node at a time and nothing for the page itself. The main frame joins the parts. */
    async function exportTogether(nodes, format, scale) {
      if (!['png', 'jpeg', 'webp'].includes(format)) fail('CANVAS_ERROR', `${format} needs a single node; give node_id`);
      if (nodes.length > MAX_PAGE_NODES) fail('CANVAS_ERROR', `this would export ${nodes.length} nodes; give the node_id of one frame`);
      const left = Math.min(...nodes.map((s) => s.x));
      const top = Math.min(...nodes.map((s) => s.y));
      const width = Math.max(...nodes.map((s) => s.x + s.width)) - left;
      const height = Math.max(...nodes.map((s) => s.y + s.height)) - top;
      const zoom = Math.min(scale, MAX_PAGE_SIDE / Math.max(width, height));
      const images = [];
      for (const s of nodes) {
        images.push({
          data: base64(await render(s, 'png', zoom)),
          // Strokes and shadows make the image larger than the node, so parts are placed by their centre.
          x: (s.x - left + s.width / 2) * zoom, y: (s.y - top + s.height / 2) * zoom,
        });
      }
      return { images, width: Math.ceil(width * zoom), height: Math.ceil(height * zoom) };
    }

    const PAGE_WAIT = 8_000;
    const aboutPage = ({ id, name }) => ({ id, name, open: id === penpot.currentPage?.id });
    async function showPage(target) {
      if (penpot.currentPage?.id !== target.id) await penpot.openPage(target, false);
      for (const end = Date.now() + PAGE_WAIT; penpot.currentPage?.id !== target.id;) {
        if (Date.now() > end) fail('CANVAS_ERROR', `the page ${show(target.name)} exists, but Penpot did not open it; look with list_pages`);
        await new Promise((resolve) => setTimeout(resolve, 100));
      }
      return aboutPage(target);
    }

    /** Operations that add nothing to the undo history of the page. */
    const READERS = {
      /** For the bridge itself: every answer names the page. */
      page: () => null,
      list_pages: () => ({ file_name: penpot.currentFile.name, pages: penpot.currentFile.pages.map(aboutPage) }),
      open_page: ({ pageId }) => showPage(penpot.currentFile.pages.find(({ id }) => id === pageId)
        ?? fail('PAGE_NOT_FOUND', `this file has no page with the id ${show(pageId)}`)),
      create_page({ name }) {
        const created = penpot.createPage();
        created.name = name;
        return showPage(created);
      },
      get_tree: getTree,
      get_selection: () => ({ page_id: page().id, nodes: penpot.selection.map(brief) }),
      get_tokens: () => ({
        sets: tokenSets().map((set) => ({
          id: set.id, name: set.name, active: set.active,
          tokens: [...set.tokens].map((t) => ({ name: t.name, type: t.type, value: plain(t.value), resolved: t.resolvedValueString })),
        })),
        themes: [...(penpot.library.local.tokens?.themes ?? [])].map((t) => ({ group: t.group, name: t.name, active: t.active })),
      }),
      inspect: ({ nodeIds, includeCss = false }) => ({ nodes: list(nodeIds, 'node_ids').map(need).map((s) => describeFully(s, includeCss)) }),
      export_node: exportNode,
      scan_orphans() {
        const instances = page().findShapes().filter((s) => s.isComponentCopyInstance() && s.isComponentHead());
        return {
          page_id: page().id, scanned: instances.length,
          orphans: instances.filter(isOrphan).map((s) => { const { type, ...node } = brief(s); return node; }),
        };
      },
      async list_libraries() {
        const linked = penpot.library.connected.filter((library) => library.id !== penpot.currentFile.id);
        const known = new Set([penpot.currentFile.id, ...linked.map((library) => library.id)]);
        const others = (await penpot.library.availableLibraries()).filter((library) => !known.has(library.id));
        const entry = (connected) => ({ id, name }) => ({ id, name, connected });
        return { libraries: [...linked.map(entry(true)), ...others.map(entry(false))] };
      },
      async connect_library({ libraryId }) {
        let library = connectedLibrary(libraryId);
        if (!library) {
          const available = await penpot.library.availableLibraries();
          if (!available.some(({ id }) => id === libraryId)) fail('LIBRARY_NOT_FOUND', `no shared library with the id ${show(libraryId)} in this team`);
          library = await penpot.library.connectLibrary(libraryId);
        }
        return { id: library.id, name: library.name, components: library.components.map(({ id, name, path }) => ({ id, name, path: path ?? '' })) };
      },
    };

    // Penpot waits for its layout first, for up to 30 seconds. The caller may have been told by now
    // that the command timed out, and after that nothing may change.
    if (Date.now() > deadline) return { ok: false, error: 'CANVAS_ERROR: Penpot was busy for too long; nothing was changed' };
    const input = camel(args);
    if (op === 'batch' && Array.isArray(input.operations)) input.operations = input.operations.map((step) => ({ ...step, args: step?.args ?? {} }));
    const where = () => ({ fileId: penpot.currentFile?.id, fileName: penpot.currentFile?.name, name: penpot.currentPage?.name });
    try {
      // Commands that belong together must all reach the file that the first one saw.
      if (input.fileId !== undefined && input.fileId !== penpot.currentFile?.id) {
        fail('FILE_CHANGED', `${show(penpot.currentFile?.name ?? 'another file')} is open now, not the design file this started with, and was not changed`);
      }
      if (Object.hasOwn(READERS, op)) return { ok: true, data: await READERS[op](input), page: where() };
      // Penpot saves by itself during long operations, and undoes what the server rejects.
      const rollbacks = watchRollbacks();
      // Everything between begin and finish is one undo step for the user.
      block = penpot.history.undoBlockBegin();
      try {
        let data;
        if (op === 'batch') data = await batch(input);
        else if (op === 'relink') data = await relink(input);
        else {
          const step = STEPS[op](input);
          await settle();
          data = await step.finish();
        }
        if (nodesIn(data).some((id) => rejected.has(id))) fail('CANVAS_ERROR', 'the operation could not be saved.');
        return { ok: true, data, page: where() };
      } finally {
        closeBlock();
        if (rollbacks) penpot.off(rollbacks);
      }
    } catch (error) {
      const text = String(error?.message ?? error).replace(/^\[PENPOT PLUGIN\]\s*/, '');
      const note = rejected.size ? ' The Penpot server rejected changes while this ran, and Penpot undid them; read the canvas again.' : '';
      return { ok: false, error: `${/^[A-Z]+(_[A-Z]+)+: /.test(text) ? '' : 'CANVAS_ERROR: '}${text}${note}` };
    }
  }
})();
