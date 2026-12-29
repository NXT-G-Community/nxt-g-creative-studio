// Runs Penpot's own editor code in Node: the same data layer, component rules and layout engine as in the browser.
import fs from 'node:fs';
import process from 'node:process';
import path from 'node:path';
import { enableCompileCache, flushCompileCache, registerHooks } from 'node:module';
import { pathToFileURL } from 'node:url';
import { installDom } from './dom.mjs';

const wait = (ms) => new Promise((r) => setTimeout(r, ms));

async function until(test, ms, what) {
  const end = Date.now() + ms;
  for (;;) { const v = await test(); if (v) return v; if (Date.now() > end) throw new Error(`timed out: ${what}`); await wait(20); }
}

/** Loads the app files. `baseUrl` is where requests go, `publicUrl` is the address people use. */
export async function boot({ appDir, wasmDir, baseUrl, publicUrl = baseUrl, headers = () => ({}), flags, log = () => {} }) {
  appDir = path.resolve(appDir); wasmDir = path.resolve(wasmDir);
  Object.defineProperty(globalThis, 'process', { get: () => process, set() {}, configurable: true }); // the bundle brings a stand-in for `process`
  enableCompileCache(path.join(path.dirname(appDir), '.compile-cache'));
  installDom({ origin: publicUrl });
  const nativeFetch = globalThis.fetch, pub = new URL(publicUrl).origin, base = new URL(baseUrl).origin;
  const requests = { assets: 0, last: 0 }, isAsset = (p) => /^\/(internal\/gfonts|assets|fonts|images)\//.test(p);
  globalThis.fetch = async (input, init = {}) => {
    const req = typeof input === 'string' || input instanceof URL ? { url: String(input) } : { url: input.url, init: { method: input.method, headers: input.headers, body: input.body, duplex: input.body ? 'half' : undefined } };
    const url = new URL(req.url, pub), own = url.origin === pub, o = { ...req.init, ...init };
    if (own) { o.headers = new Headers(o.headers ?? {}); for (const [k, v] of Object.entries(headers())) o.headers.set(k, v); }
    delete o.credentials; delete o.mode; delete o.cache; delete o.referrerPolicy;
    if (!own && !/^(blob|data):$/.test(url.protocol)) throw new TypeError('Only the Penpot server can be reached from here');
    const began = Date.now(), asset = own && isAsset(url.pathname); if (asset) requests.assets++;
    try { const r = await nativeFetch(own ? base + url.pathname + url.search : url, o); log('http', r.status, url.pathname, Date.now() - began + ' ms'); return r; }
    finally { if (asset) { requests.last = Date.now(); setTimeout(() => requests.assets--, 30); } }
  };
  globalThis.WebSocket = class extends EventTarget { constructor() { super(); this.readyState = 0; } send() {} close() {} };
  globalThis.penpotPublicURI = publicUrl;
  const html = fs.readFileSync(path.join(appDir, 'index.html'), 'utf8');
  for (const m of html.matchAll(/globalThis\.(penpot\w+) = "([^"]*)"/g)) globalThis[m[1]] = m[2];
  flags ??= /^var penpotFlags = "([^"]*)"/m.exec(fs.readFileSync(path.join(appDir, 'config.js'), 'utf8'))?.[1]; globalThis.penpotFlags = `${flags ?? ''} disable-mcp disable-onboarding`; // no second MCP client inside this one
  const file = (dir, f) => pathToFileURL(path.resolve(dir, f)).href;
  globalThis.dynamicImport = (uri) => import(uri);
  globalThis.studioWasm = { dir: wasmDir, log };
  const engine = new URL('./wasm-loader.mjs', import.meta.url).href;
  registerHooks({ resolve: (spec, ctx, next) => (/\/js\/render-wasm\.js/.test(spec) ? { url: engine, shortCircuit: true } : next(spec, ctx)) });
  const libs = file(appDir, 'libs.js'), shared = file(appDir, 'shared.js'), main = file(appDir, 'main.js'), en = file(appDir, 'translation.en.js');
  const t0 = performance.now(), step = (n) => log('step', n, Math.round(performance.now() - t0) + ' ms');
  await import(libs); step('libs');
  const { $APP } = await import(shared);
  step('shared');
  $APP.$rumext$v2$create_root$$ = () => ({ render() {}, unmount() {} }); // the interface is never drawn
  const { init, studioExports: fromMain } = await import(main);
  step('main');
  const { studioExports: fromEditor } = await import(file(appDir, 'main-workspace.js'));
  step('editor');
  const { default: defaultTranslations } = await import(en);
  flushCompileCache(); Error.stackTraceLimit = 12;

  // Small bridge to the ClojureScript data structures.
  const names = Object.keys($APP), cst = {};
  for (const n of names) { const m = /^\$cljs\$cst\$\d+\$(.+)\$\$$/.exec(n); if (m) cst[m[1]] ??= $APP[n]; }
  const kw = (n) => cst[n] ?? (() => { throw new Error('no keyword ' + n); })();
  const deref = (a) => $APP.$cljs$core$_deref$$(a);
  const get = (m, ...ks) => { for (const k of ks) { if (m == null) return null; m = $APP.$cljs$core$get$$.$cljs$core$IFn$_invoke$arity$2$(m, typeof k === 'string' ? kw(k) : k); } return m; };
  const uuid = (s) => $APP.$app$common$uuid$parse$$(s);
  const emit = (e) => $APP.$app$main$store$emit_BANG_$$.$cljs$core$IFn$_invoke$arity$1$(e);
  const state = () => deref($APP.$app$main$store$state$$);
  const wasm = { get module() { return $APP.$app$common$render_wasm$wasm$internal_module$$; } };

  // The plugin interface builds the same validation rules again for every shape it hands out, which takes longer than
  // everything else together. Equal rules are built once here.
  const build = $APP.$app$common$schema$coercer$$, sameRules = new Map(); let kept = 0;
  $APP.$app$common$schema$coercer$$ = (...a) => {
    if (a.length !== 1) return build(...a);
    const h = $APP.$cljs$core$hash$$(a[0]), list = sameRules.get(h) ?? [], hit = list.find((x) => $APP.$cljs$core$_EQ_$$.$cljs$core$IFn$_invoke$arity$2$(x.rules, a[0]));
    if (hit) return hit.check;
    const check = build(a[0]); if (kept < 2000) { kept++; list.push({ rules: a[0], check }); sameRules.set(h, list); }
    return check;
  };

  /** Starts the app for the signed-in user. */
  async function start() {
    init({ defaultTranslations });
    await until(() => get(state(), 'profile', 'id'), 60000, 'the profile');
    return String(get(state(), 'profile', 'id'));
  }

  /** Opens a file the way the editor does, without its interface. */
  async function open(teamId, fileId, pageId) {
    const team = uuid(teamId), id = uuid(fileId);
    emit(fromMain.initializeTeam(team));
    await until(() => get(state(), 'current_team', 'id') && get(state(), 'features'), 60000, 'the team');
    emit(fromEditor.initializePersistence());
    emit(fromEditor.initializeLayout(null));
    await until(() => wasm.module?._init_headless, 60000, 'the layout engine');
    if (!$APP.$app$common$render_wasm$wasm$context_initialized_QMARK_$$) { wasm.module._init_headless(1920, 1080); $APP.$app$common$render_wasm$wasm$context_initialized_QMARK_$$ = true; }
    emit($APP.$app$main$data$workspace$initialize_workspace$$(team, id));
    const file = await until(() => { const f = get(get(state(), 'files'), id); return f && get(f, 'data') ? f : null; }, 90000, 'the file');
    await until(() => globalThis.ɵcontext?.currentFile, 30000, 'the plugin interface');
    const pages = globalThis.ɵcontext.currentFile.pages;
    await openPage(pageId ?? pages[0].id);
    emit(fromEditor.initializeViewport(map({ width: 1920, height: 1080 })));
    return { name: get(file, 'name'), revn: get(file, 'revn'), pages: pages.map((p) => ({ id: p.id, name: p.name })) };
  }

  const map = (o) => Object.entries(o).reduce((m, [k, v]) => $APP.$cljs$core$assoc$$.$cljs$core$IFn$_invoke$arity$3$(m, kw(k), v), $APP.$cljs$core$PersistentArrayMap$EMPTY$$);
  const fileId = () => get(state(), 'current_file_id');
  const page = () => get(get(state(), 'files'), fileId(), 'data', 'pages_index', get(state(), 'current_page_id'));

  /** Makes a page active and gives its shapes to the layout engine. */
  async function openPage(id) {
    const pid = uuid(String(id));
    if (String(get(state(), 'current_page_id') ?? '') === String(pid)) return;
    emit($APP.$app$main$data$workspace$pages$initialize_page$$(fileId(), pid));
    await until(() => String(get(state(), 'current_page_id') ?? '') === String(pid), 20000, 'the page');
    const loaded = new Promise((r) => { const on = () => { document.removeEventListener('penpot:wasm:set-objects', on); r(); }; document.addEventListener('penpot:wasm:set-objects', on); globalThis.addEventListener('penpot:wasm:set-objects', on, { once: true }); setTimeout(on, 15000); });
    $APP.$app$render_wasm$api$initialize_viewport$cljs$0core$0IFn$0_invoke$0arity$0variadic$$(get(page(), 'objects'), 1, map({ x: 0, y: 0, width: 1920, height: 1080 }), null);
    await loaded; await settled();
  }

  /** Waits until the fonts and pictures that were asked for have arrived and are in the engine. */
  async function settled(ms = 20000) {
    const end = Date.now() + ms; await wait(30);
    while (Date.now() < end && (requests.assets > 0 || Date.now() - requests.last < 120)) await wait(30);
  }
  return { start, open, openPage, settled };
}
