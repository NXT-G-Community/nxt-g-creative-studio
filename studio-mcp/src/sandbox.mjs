// Runs drawing code in Penpot's own plugin sandbox (SES compartment): it sees the plugin API and nothing of this process.
import fs from 'node:fs';

const utils = fs.readFileSync(new URL('./penpot-utils.js', import.meta.url), 'utf8');

const INSIDE = `(() => {
  const connect = studioConnect, openPage = studioOpenPage, settled = studioSettled, storage = {}, own = { openPage: async (page) => { await openPage(typeof page === 'string' ? page : page.id); }, closePlugin: () => {} };
  // Changing pages normally goes through the browser's address bar.
  const app = penpot, api = new Proxy({}, { get: (_, k) => own[k] ?? app[k], set: (_, k, v) => { app[k] = v; return true; }, has: (_, k) => k in app });
  let lines = [], size = 0;
  const show = (x) => { if (x instanceof Error) return String(x); if (typeof x !== 'object') return String(x); try { return JSON.stringify(x, null, 2); } catch { return String(x); } };
  const say = (level) => (...a) => { const line = '[' + level + '] ' + a.map(show).join(' '); size += line.length; if (size < 200000) lines.push(line); else if (lines.at(-1) !== '[...]') lines.push('[...]'); };
  const console = { log: say('LOG'), info: say('INFO'), warn: say('WARN'), error: say('ERROR'), debug: say('DEBUG'), trace: say('TRACE') };
  const PenpotUtils = ((penpot) => { ${utils}; return PenpotUtils; })(api);
  const context = { penpot: api, storage, console, penpotUtils: PenpotUtils };
  let stuck = false; // a mark that was never taken away stays, so do not wait long for it again
  connect(async (code) => {
    lines = []; size = 0;
    penpot.flags.naturalChildOrdering = true; penpot.flags.throwValidationErrors = true;
    try { await penpot.waitForLayoutUpdate(stuck ? 300 : 5000); stuck = false; } catch { /* left over from an earlier call, see below */ } await settled();
    let result;
    try { result = await new Function(...Object.keys(context), 'return (async () => {' + code + '\\n})();')(...Object.values(context)); }
    catch (e) { return { error: e instanceof Error ? (e.name + ': ' + e.message) : show(e), line: /<anonymous>:(\\d+):\\d+\\)/.exec(String(e?.stack ?? ''))?.[1] - 2 || undefined, log: lines.join('\\n') }; }
    // The app sometimes never marks a text measurement as done, so a layout that does not settle is only a remark.
    // Saving is what counts; large files need more than one wait for it.
    try { await penpot.waitForLayoutUpdate(stuck ? 1500 : 20000); stuck = false; } catch { stuck = true; lines.push('[INFO] The layout did not report that it is done. Check the picture.'); }
    try { const end = Date.now() + 90000; for (;;) { try { await penpot.waitForSave(); break; } catch (e) { if (Date.now() > end) throw e; } } } catch (e) { return { error: 'The changes were not saved. ' + String(e?.message ?? e), log: lines.join('\\n') }; }
    if (result instanceof Uint8Array) return { bytes: result, log: lines.join('\\n') };
    let text; try { text = result === undefined ? undefined : JSON.stringify(result, null, 1); } catch (e) { text = JSON.stringify('The result cannot be written as JSON: ' + e.message); }
    return { result: text, log: lines.join('\\n') };
  });
})()`;

const PERMISSIONS = ['content:read', 'content:write', 'library:read', 'library:write', 'user:read', 'comment:read', 'comment:write'];

// Timers cross the border as plain numbers, as in a browser. Node's own timer objects are linked to each other, and the
// sandbox freezes whatever it hands out, which would freeze every running timer of the app as well.
function timers() {
  const running = new Map(); let next = 1;
  const begin = (once) => (fn, ms) => {
    if (typeof fn !== 'function' || running.size >= 1000) return 0;
    const id = next++, call = () => { if (once) running.delete(id); try { fn(); } catch { /* an error in a timer has nowhere to go */ } };
    running.set(id, once ? setTimeout(call, Number(ms) || 0) : setInterval(call, Math.max(10, Number(ms) || 0))); return id;
  };
  const end = (id) => { clearTimeout(running.get(id)); running.delete(id); };
  return { setTimeout: begin(true), setInterval: begin(false), clearTimeout: end, clearInterval: end };
}

/** Loads the sandbox for the file that is open, and returns run(code). */
export async function createSandbox({ openPage, settled }) {
  let run;
  const studioConnect = globalThis.harden((fn) => { run ??= fn; });
  await globalThis.ɵloadPlugin({ pluginId: '00000000-0000-0000-0000-000000000000', name: 'NXT-G Creative Studio MCP', host: '', code: INSIDE, permissions: PERMISSIONS }, undefined, { studioConnect, studioOpenPage: globalThis.harden((id) => openPage(String(id))), studioSettled: globalThis.harden(() => settled()), fetch: undefined, ...globalThis.harden(timers()) });
  if (!run) throw new Error('The sandbox did not start');
  return (code) => run(String(code));
}
