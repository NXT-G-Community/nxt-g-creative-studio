// Development helper: signs in with a test profile and opens a file in this process.
import fs from 'node:fs';
import process from 'node:process';
import { boot } from '../src/engine.mjs';
import { createSandbox } from '../src/sandbox.mjs';
export const base = process.env.PENPOT_URL ?? 'http://127.0.0.1:9001', prof = JSON.parse(fs.readFileSync(process.env.TEST_PROFILE, 'utf8'));
let cookie = '';
export const rpc = async (m, body = {}) => { const r = await fetch(`${base}/api/main/methods/${m}`, { method: 'POST', headers: { 'content-type': 'application/json', accept: 'application/json', cookie }, body: JSON.stringify(body) }); const c = r.headers.getSetCookie(); if (c.length) cookie = c.map((x) => x.split(';')[0]).join('; '); const t = await r.text(); if (!r.ok) throw new Error(`${m} ${r.status} ${t.slice(0, 300)}`); return t ? JSON.parse(t) : null; };
export const mb = () => Math.round(process.memoryUsage.rss() / 1e6), wait = (ms) => new Promise((r) => setTimeout(r, ms));
export async function open(team, file) {
  process.on('unhandledRejection', (e) => console.log('UNHANDLED', String(e?.stack ?? e).slice(0, 700)));
  await rpc('login-with-password', { email: prof.email, password: prof.password });
  const root = new URL('../vendor/', import.meta.url).pathname;
  const e = await boot({ appDir: root + 'app', wasmDir: root + 'wasm', baseUrl: base, publicUrl: process.env.PENPOT_PUBLIC_URL, headers: () => ({ cookie }), log: (...a) => (a[0] !== 'http' || process.env.VERBOSE) && console.log('  ', ...a) });
  await e.start(); const t = Date.now(); console.log(JSON.stringify(await e.open(team, file)), Date.now() - t, 'ms', mb(), 'MB');
  return { e, run: await createSandbox(e) };
}
