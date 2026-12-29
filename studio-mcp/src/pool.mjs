// Starts, reuses and stops the worker processes.
import { fork } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import { UserError } from './penpot.mjs';

const ROOT = fileURLToPath(new URL('..', import.meta.url));

class Worker {
  busy = 0; last = Date.now(); #queue = Promise.resolve(); #waiting = new Map(); #next = 1; closed = false;

  constructor({ memory }) {
    this.child = fork(ROOT + 'src/worker.mjs', [], {
      env: process.env.STUDIO_DEBUG ? { STUDIO_DEBUG: '1' } : {}, serialization: 'advanced', stdio: ['ignore', 'ignore', process.env.STUDIO_DEBUG ? 'inherit' : 'ignore', 'ipc'],
      // The process may read the program itself, and nothing else on the disk. It may not write files or start programs.
      execArgv: ['--permission', `--allow-fs-read=${ROOT}`, '--no-warnings', `--max-old-space-size=${memory}`, '--max-semi-space-size=32'],
    });
    this.child.on('message', (m) => { const w = this.#waiting.get(m.id); if (!w) return; this.#waiting.delete(m.id); m.ok ? w.resolve(m.value) : w.reject(new UserError(m.error)); });
    this.child.on('exit', () => { this.closed = true; for (const w of this.#waiting.values()) w.reject(new UserError(this.reason ?? 'The file was closed because its process stopped. Try again.')); this.#waiting.clear(); });
  }

  /** One call at a time per file. */
  call(op, args, ms) {
    this.busy++;
    const job = this.#queue.then(() => this.#send(op, args, ms)).finally(() => { this.busy--; this.last = Date.now(); });
    this.#queue = job.catch(() => {}); return job;
  }

  #send(op, args, ms) {
    if (this.closed) throw new UserError(this.reason ?? 'The file was closed. Try again.');
    return new Promise((resolve, reject) => {
      const id = this.#next++, timer = setTimeout(() => { this.stop(`Stopped after ${Math.round(ms / 1000)} seconds. Do the work in smaller steps, and check what was already saved.`); }, ms);
      const end = (f) => (v) => { clearTimeout(timer); f(v); };
      this.#waiting.set(id, { resolve: end(resolve), reject: end(reject) }); this.child.send({ id, op, args });
    });
  }

  stop(reason) { this.reason = reason; this.child.kill('SIGKILL'); }
}

export class Pool {
  #workers = new Map(); #starting = new Map();

  constructor({ max = 1, idle = 600, timeout = 120, memory = 600, baseUrl, publicUrl }) {
    Object.assign(this, { max, timeout, memory, baseUrl, publicUrl });
    this.timer = setInterval(() => { for (const [k, w] of this.#workers) if (!w.busy && Date.now() - w.last > idle * 1000) this.#drop(k, w); }, 15000); this.timer.unref();
  }

  #drop(key, w) { if (this.#workers.get(key) === w) this.#workers.delete(key); if (!w.closed) w.stop(); }

  /** The worker for this user and file, started when needed. */
  async #worker(penpot, where) {
    const key = penpot.key + where.fileId, have = this.#workers.get(key);
    if (have && !have.closed) return have;
    if (this.#starting.has(key)) return this.#starting.get(key);
    const start = (async () => {
      for (let i = 0; this.#open() >= this.max; i++) {
        const idle = [...this.#workers].filter(([, w]) => !w.busy).sort((a, b) => a[1].last - b[1].last)[0];
        if (idle) this.#drop(...idle); else if (i > 60) throw new UserError('All places are in use right now. Try again in a minute.'); else await new Promise((r) => setTimeout(r, 1000));
      }
      const w = new Worker(this); this.#workers.set(key, w); w.child.on('exit', () => { if (this.#workers.get(key) === w) this.#workers.delete(key); });
      try { await w.call('open', { baseUrl: this.baseUrl, publicUrl: this.publicUrl, headers: penpot.credentials(), flags: await this.flags(), ...where }, 120000); return w; }
      catch (e) { this.#drop(key, w); throw e; }
    })().finally(() => this.#starting.delete(key));
    this.#starting.set(key, start); return start;
  }

  /** Feature switches of the Penpot server, read from the server itself. */
  async flags() {
    if (this.known && Date.now() - this.known.at < 300000) return this.known.flags;
    try { const r = await fetch(`${this.baseUrl}/js/config.js`, { signal: AbortSignal.timeout(10000) }); const flags = r.ok ? /^var penpotFlags = "([^"]*)"/m.exec(await r.text())?.[1] : undefined; this.known = { flags, at: Date.now() }; return flags; } catch { return undefined; }
  }

  #open() { return [...this.#workers.values()].filter((w) => !w.closed).length; }

  async run(penpot, where, code) {
    const w = await this.#worker(penpot, where);
    return w.call('run', { code, pageId: where.pageId }, this.timeout * 1000);
  }

  close() { clearInterval(this.timer); for (const [k, w] of this.#workers) this.#drop(k, w); }
}
