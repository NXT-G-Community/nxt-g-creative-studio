// Offers the fonts installed on this computer to Penpot as if they were custom fonts of the team.
// Nothing is uploaded: the font list is completed in the answers of the server, and the files are
// read through the desktop app. Runs in the main frame of a workspace window, before Penpot.
(() => {
  'use strict';
  const CONFIG = __STUDIO_CONFIG__;
  if (location.origin !== CONFIG.origin) return;

  // While the desktop app is still scanning, its list is empty.
  const SCAN_RETRY_MS = [200, 300, 500, 1000, 2000, 4000, 8000, 16000];
  // Penpot opens a file only after it has the font list, so local fonts must never hold it up for long.
  const MAX_WAIT_STEPS = 15;
  const FONT_LIST_PATH = /\/(get-font-variants|get-view-only-bundle)$/;
  const FONT_FILE_PATH = /\/assets\/by-id\/([0-9a-f-]{36})$/;
  const GOOGLE_FONT_PATH = /\/internal\/gfonts\//;
  const FONT_FACE_RULE = /@font-face\s*\{[^}]*\}/g;
  const FONT_FACE_FILE = /\/assets\/by-id\/([0-9a-f-]{36})/;

  const nativeFetch = window.fetch;
  const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
  // An async function, so that a missing bridge is a rejected promise and not an exception.
  const invoke = async (command, args) => window.__TAURI_INTERNALS__.invoke(command, args);
  /**
   * About 1.5 seconds in which the page was able to work. Starting Penpot blocks the page for longer
   * than that, and one long timer would then end before an answer that has been waiting all the time.
   */
  const patience = async () => { for (let step = 0; step < MAX_WAIT_STEPS; step++) await sleep(100); };

  // ---------- fonts of this computer ----------

  /** Every font Penpot can draw, by `font_id`. Filled once, on the first request for a font list. */
  const fonts = new Map();
  let scan = null;

  const loadFonts = () => {
    scan ??= (async () => {
      for (const delay of [...SCAN_RETRY_MS, null]) {
        const list = await invoke('list_local_fonts');
        for (const font of list) if (font.canvas_compatible) fonts.set(font.font_id, font);
        if (list.length || delay === null) return;
        await sleep(delay);
      }
    })().catch(() => { scan = null; });
    return scan;
  };

  // Penpot knows two styles only.
  const styleOf = (font) => (font.style === 'normal' ? 'normal' : 'italic');

  const reads = new Map();
  /** The canvas and the page often ask for the same file at the same time: read it once. */
  const readFont = (id) => {
    if (!reads.has(id)) {
      const read = invoke('read_local_font', { fontId: id }).then((data) => (data instanceof ArrayBuffer ? data : new Uint8Array(data).buffer));
      const done = () => reads.delete(id);
      read.then(done, done);
      reads.set(id, read);
    }
    return reads.get(id);
  };

  // ---------- font lists sent by the server ----------

  /**
   * Transit replaces repeated keys with codes ("^0") that count positions from the start of the
   * document. Writing the full keys back makes it safe to insert items; readers accept both forms.
   */
  const expandTransit = (root) => {
    let seen = [];
    const text = (value, isKey) => {
      if (value[0] === '^' && value !== '^ ') {
        const [high, low] = value.length > 2 ? [value.charCodeAt(1) - 48, value.charCodeAt(2) - 48] : [0, value.charCodeAt(1) - 48];
        return seen[high * 44 + low];
      }
      if (value.length > 3 && (isKey || /^~[:$#]/.test(value))) {
        if (seen.length === 44 * 44) seen = [];
        seen.push(value);
      }
      return value;
    };
    const walk = (node, isKey) => {
      if (typeof node === 'string') return text(node, isKey);
      if (Array.isArray(node)) {
        const isMap = node[0] === '^ ';
        return node.map((item, index) => walk(item, isMap && index % 2 === 1));
      }
      if (node === null || typeof node !== 'object') return node;
      return Object.fromEntries(Object.entries(node).map(([key, value]) => [walk(key, true), walk(value, false)]));
    };
    return walk(root, false);
  };

  // A list arrives as an array, or as an array behind a tag: ["~#list", [...]].
  const transitItems = (value) => {
    const items = typeof value?.[0] === 'string' && value[0].startsWith('~#') ? value[1] : value;
    if (!Array.isArray(items)) throw new TypeError('unexpected font list');
    return items;
  };
  const transitGet = (map, key) => {
    if (!Array.isArray(map)) return map?.[key];
    const index = map.findIndex((item, i) => i % 2 === 1 && item === key);
    return index < 0 ? undefined : map[index + 1];
  };
  const transitText = (value) => (/^[~^`]/.test(value) ? `~${value}` : value);

  const FORMATS = {
    transit: {
      parse: (text) => expandTransit(JSON.parse(text)),
      list: (body, isBundle) => transitItems(isBundle ? transitGet(body, '~:fonts') : body),
      family: (item) => transitGet(item, '~:font-family'),
      item: (font, teamId) => ['^ ',
        '~:id', `~u${font.font_id}`, ...(teamId ? ['~:team-id', `~u${teamId}`] : []),
        '~:font-id', `~u${font.family_id}`, '~:font-family', transitText(font.family),
        '~:font-weight', font.weight, '~:font-style', styleOf(font),
        '~:ttf-file-id', `~u${font.font_id}`, '~:woff1-file-id', `~u${font.font_id}`],
    },
    json: {
      parse: JSON.parse,
      list: (body, isBundle) => transitItems(isBundle ? body.fonts : body),
      family: (item) => item.fontFamily,
      item: (font, teamId) => ({
        id: font.font_id, ...(teamId && { teamId }), fontId: font.family_id, fontFamily: font.family,
        fontWeight: font.weight, fontStyle: styleOf(font), ttfFileId: font.font_id, woff1FileId: font.font_id,
      }),
    },
  };

  const addLocalFonts = (body, type, isBundle, teamId) => {
    const format = type.includes('transit') ? FORMATS.transit : FORMATS.json;
    const root = format.parse(body);
    const list = format.list(root, isBundle);
    // A font of the team wins: colleagues and the server have the same file.
    const taken = new Set(list.map((item) => String(format.family(item)).toLowerCase()));
    for (const font of fonts.values()) if (!taken.has(font.family.toLowerCase())) list.push(format.item(font, teamId));
    return JSON.stringify(root);
  };

  /** Any doubt about the answer of the server returns it as it came. */
  const completeFontList = async (request, url) => {
    const scanned = loadFonts();
    const response = await request;
    await Promise.race([scanned, patience()]);
    if (!response.ok || !fonts.size) return response;
    try {
      const type = response.headers.get('content-type') ?? '';
      const isBundle = url.pathname.endsWith('bundle');
      const body = addLocalFonts(await response.clone().text(), type, isBundle, url.searchParams.get('team-id'));
      const headers = new Headers(response.headers);
      headers.delete('content-length');
      headers.delete('content-encoding');
      const completed = new Response(body, { status: response.status, statusText: response.statusText, headers });
      Object.defineProperty(completed, 'url', { value: response.url });
      watchStyles();
      return completed;
    } catch {
      return response;
    }
  };

  // ---------- font files ----------

  const serveFont = async (id, signal) => {
    signal?.throwIfAborted();
    const aborted = new Promise((_, reject) => signal?.addEventListener('abort', () => reject(signal.reason), { once: true }));
    const bytes = await Promise.race([readFont(id), aborted]).catch((cause) => {
      // Penpot falls back to another font on a network error, but would accept the body of a 404 as a font.
      throw signal?.aborted ? cause : new TypeError('Failed to fetch', { cause });
    });
    const isOpenType = new Uint8Array(bytes, 0, 1)[0] === 0x4f;
    return new Response(bytes, { headers: { 'content-type': isOpenType ? 'font/otf' : 'font/ttf' } });
  };

  /** The canvas accepts the page of an error as a font and then waits for it. A failed request ends in another font. */
  const googleFont = async (request) => {
    const response = await request;
    if (!response.ok) throw new TypeError('Failed to fetch');
    return response;
  };

  // ---------- text outside the canvas (font menu, text editor, SVG renderer) ----------

  // CSS loads fonts without `fetch`, so the rules Penpot writes for local fonts would ask the server
  // for files it does not have. FontFace objects take their place.
  const faces = new Map();
  const familyKey = (name) => name.replace(/^["']|["']$/g, '').toLowerCase();

  const addFace = (font) => {
    if (faces.has(font.font_id)) return;
    const ready = readFont(font.font_id).then((bytes) => {
      const face = new FontFace(font.family, bytes, { weight: String(font.weight), style: styleOf(font), display: 'block' });
      document.fonts.add(face);
      return face.load();
    });
    faces.set(font.font_id, { family: familyKey(font.family), ready: ready.catch(() => faces.delete(font.font_id)) });
  };

  const replaceRules = (style) => {
    const css = style.textContent;
    if (!FONT_FACE_FILE.test(css)) return;
    const rest = css.replace(FONT_FACE_RULE, (rule) => {
      const font = fonts.get(FONT_FACE_FILE.exec(rule)?.[1]);
      if (font) addFace(font);
      return font ? '' : rule;
    });
    if (rest !== css) style.textContent = rest;
  };

  let watching = false;
  const watchStyles = () => {
    if (watching) return;
    watching = true;
    new MutationObserver((records) => {
      for (const { addedNodes } of records) for (const node of addedNodes) if (node.nodeName === 'STYLE') replaceRules(node);
    }).observe(document.head, { childList: true });

    // Rules written outside <head> belong to React and stay; their failed download brings us here.
    document.fonts.addEventListener('loadingerror', ({ fontfaces }) => {
      for (const { family, weight, style } of fontfaces) {
        for (const font of fonts.values()) {
          if (familyKey(font.family) === familyKey(family) && String(font.weight) === weight && styleOf(font) === style) addFace(font);
        }
      }
    });

    // Penpot measures a font right after `load` and remembers the result, so `load` waits for our files.
    const nativeLoad = document.fonts.load;
    document.fonts.load = async (...args) => {
      const wanted = String(args[0]).toLowerCase();
      await Promise.all([...faces.values()].filter(({ family }) => wanted.includes(family)).map(({ ready }) => ready));
      return nativeLoad.apply(document.fonts, args);
    };
  };

  // ---------- requests of the page ----------

  // The dashboard lists these fonts as uploaded to the team, with buttons to rename and delete them.
  // Penpot 2.20 writes `/?screen=dashboard-fonts`, older versions `#/dashboard/fonts`.
  const isDashboard = () => /[?&]screen=dashboard/.test(location.search) || location.hash.startsWith('#/dashboard');

  window.fetch = function fetch(input, init) {
    const request = () => nativeFetch.apply(window, arguments);
    let url;
    try {
      url = new URL(input instanceof Request ? input.url : input, document.baseURI);
    } catch {
      return request();
    }
    if (url.origin !== CONFIG.origin) return request();
    const fontId = FONT_FILE_PATH.exec(url.pathname)?.[1];
    if (fontId && fonts.has(fontId)) return serveFont(fontId, init?.signal ?? (input instanceof Request ? input.signal : null));
    if (GOOGLE_FONT_PATH.test(url.pathname)) return googleFont(request());
    if (FONT_LIST_PATH.test(url.pathname) && !isDashboard()) return completeFontList(request(), url);
    return request();
  };
})();
