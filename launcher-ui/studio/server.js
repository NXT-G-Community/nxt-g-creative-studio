// The lists of Home, the sign-in and everything that is done to whole files is asked from the server directly, the way
// Penpot's own pages do it, so Home does not have to wait for Penpot to start.
const Server = (() => {
  const wait = (ms) => new Promise((r) => setTimeout(r, ms)), out = new Set();
  /** What the server said no with. `code` is its own word for it, 'offline' when it did not answer at all; `body` is all it said, for example `reason`, `hint`, `details`. */
  class Refused extends Error { constructor(name, status, body) { super(`${name}: ${status} ${body?.code ?? ''}`.trim()); this.status = status; this.code = body?.code ?? (status ? 'unknown' : 'offline'); this.type = body?.type ?? null; this.wait = body?.ttl ?? null; this.body = body ?? {}; } }
  /** Some answers arrive as a stream of events; only how it ended counts. */
  function last(name, text) {
    const events = text.split(/\r?\n\r?\n/).map((b) => ({ event: /^event: ?(.*)$/m.exec(b)?.[1], data: b.split(/\r?\n/).filter((l) => l.startsWith('data:')).map((l) => l.slice(5)).join('\n') })).filter((e) => e.event);
    const bad = events.find((e) => e.event === 'error'); if (bad || !events.some((e) => e.event === 'end')) throw new Refused(name, 500, { code: /code"?,"~?:?([a-z-]+)/.exec(bad?.data ?? '')?.[1] }); return null;
  }
  /**
   * One question to the server. Lists are asked again when it is busy or away for a moment; what changes something is sent once only.
   * `form` sends the values as a form, for files.
   */
  async function call(name, params = {}, { form, signal } = {}) {
    const safe = /^(get|search)-/.test(name), url = new URL('api/main/methods/' + name, location.origin + location.pathname); let body;
    if (form) { body = new FormData(); for (const [k, v] of Object.entries(params)) v instanceof Blob ? body.append(k, v, v.name ?? k) : body.append(k, String(v)); } else body = JSON.stringify(params);
    for (let n = 0; ; n++) {
      let answer = null, text = '';
      try { answer = await fetch(url, { method: 'POST', credentials: 'same-origin', headers: form ? { accept: 'application/json' } : { 'content-type': 'application/json', accept: 'application/json' }, body, signal }); text = await answer.text(); } catch (e) { if (signal?.aborted) throw e; answer = null; }
      if (safe && n < 3 && (!answer || [429, 502, 503, 504].includes(answer.status))) { await wait(Math.min(8000, (+answer?.headers.get('retry-after') || 0.8 * (n + 1) ** 2) * 1000)); continue; }
      if (!answer) throw new Refused(name, 0);
      if (answer.ok) return /event-stream/.test(answer.headers.get('content-type') ?? '') ? last(name, text) : text ? JSON.parse(text) : null;
      let said = null; try { said = JSON.parse(text); } catch { /* an error page of something in between */ }
      const no = new Refused(name, answer.status, said); if (no.type === 'authentication' || answer.status === 401) for (const fn of out) fn(); throw no;
    }
  }
  const NOBODY = '00000000-0000-0000-0000-000000000000';
  /** The person who is signed in, or null. */
  const me = async () => { const p = await call('get-profile'); return p && p.id !== NOBODY ? p : null; };
  /** True when the same question can be answered in a moment. */
  const passing = (e) => e.code === 'offline' || [429, 502, 503, 504].includes(e.status);
  /**
   * Waits for work the server does on its own time (export, import). `onturn` hears after every look how far it is, 0 to 1 or null;
   * when it throws, the waiting ends. The server goes on without us, so a lost connection is waited out for ten minutes.
   */
  async function job(made, onturn) {
    for (let ms = 400, heard = Date.now(); ; ms = Math.min(2000, ms * 1.3)) {
      await wait(ms); let j; try { j = await call('get-job', { id: made.id }); heard = Date.now(); } catch (e) { if (!passing(e)) throw e; if (Date.now() - heard > 6e5) throw new Refused('job', 0, { code: 'late' }); onturn?.(null); continue; }
      if (j.status === 'completed') return j.result ?? {}; if (j.status === 'failed' || j.status === 'cancelled') throw new Refused('job', 500, { code: j.error?.code ?? j.status });
      const p = j.progress, all = Object.values(p?.counters ?? {}).filter((c) => c?.total); onturn?.(all.length ? all.reduce((s, c) => s + c.current / c.total, 0) / all.length : null);
    }
  }
  const PART = 25 * 1024 * 1024; // as Penpot does it; the server takes 20 parts at most
  /** A part that got lost is sent again. When only the answer was lost, the server says that it has it. */
  async function part(params) { for (let n = 1; ; n++) try { return await call('upload-chunk', params, { form: true }); } catch (e) { if (e.code === 'chunk-already-exists') return; if (n > 5 || !passing(e)) throw e; await wait(1500 * n); } }
  /** Sends a large file in parts. `read(from, size)` gives one part as a Blob. Resolves with what the import needs. */
  async function upload(size, read, onshare) {
    const parts = Math.max(1, Math.ceil(size / PART)), s = await call('create-upload-session', { 'total-chunks': parts });
    for (let i = 0; i < parts; i++) { const content = await read(i * PART, Math.min(PART, size - i * PART)); await part({ 'session-id': s.sessionId, index: i, content: new File([content], 'chunk-' + i, { type: 'application/octet-stream' }) }); onshare?.((i + 1) / parts); }
    return s.sessionId;
  }
  /** Flags of this server that change what the sign-in page offers. Everything not listed is as Penpot has it by default. */
  const flag = (name, usual) => { const f = String(globalThis.penpotFlags ?? '').split(/\s+/); return f.lastIndexOf('enable-' + name) > f.lastIndexOf('disable-' + name) ? true : f.includes('disable-' + name) ? false : !!usual; };
  return { call, me, job, upload, passing, flag, Refused, onout: (fn) => { out.add(fn); }, picture: (id) => new URL('assets/by-id/' + encodeURIComponent(id), location.origin + location.pathname).href };
})();
