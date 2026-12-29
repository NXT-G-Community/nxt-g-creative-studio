// Counts what each visitor did in the last minute.
const MINUTE = 60000;

/** One name for one visitor. An IPv6 customer has a whole /64, so only that part counts. */
export function visitor(address) {
  const a = String(address).slice(0, 64), v4 = /^::ffff:(\d+\.\d+\.\d+\.\d+)$/i.exec(a); if (v4) return v4[1];
  if (!a.includes(':')) return a;
  const [head, tail] = a.split('::'), h = head ? head.split(':') : [], t = tail ? tail.split(':') : [];
  return [...h, ...(tail === undefined ? [] : Array(Math.max(0, 8 - h.length - t.length)).fill('0')), ...t].slice(0, 4).map((x) => x.toLowerCase().replace(/^0+(?=.)/, '')).join(':');
}

export class Recent {
  #times = new Map(); #swept = 0;
  constructor(max) { this.max = max; }

  #of(who, now) { const times = (this.#times.get(who) ?? []).filter((t) => now - t < MINUTE); if (times.length) this.#times.set(who, times); else this.#times.delete(who); return times; }

  isFull(who) { return this.#of(who, Date.now()).length >= this.max; }

  /** Notes one more. A visitor who is over the limit costs no more memory or time. */
  add(who) {
    const now = Date.now(), times = this.#of(who, now); if (times.length >= this.max) return false;
    if (this.#times.size > 2000 && now - this.#swept > 5000) { this.#swept = now; for (const [a, all] of this.#times) if (now - all.at(-1) >= MINUTE) this.#times.delete(a); }
    times.push(now); this.#times.set(who, times); return true;
  }
}
