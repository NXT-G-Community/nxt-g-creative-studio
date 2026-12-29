// Needs a running Penpot: PENPOT_URL, TEST_PROFILE (a JSON file with email and password), TEST_TEAM, TEST_FILE. It also needs the
// folder vendor from the finished image: docker compose cp studio-mcp:/studio/vendor ./vendor
import assert from 'node:assert/strict';
import { test } from 'node:test';

const skip = !process.env.TEST_FILE && 'no test file given';
test('drawing code stays inside the sandbox', { skip, timeout: 180000 }, async (t) => {
  const { open } = await import('./dev.mjs'), { run } = await open(process.env.TEST_TEAM, process.env.TEST_FILE);
  await t.test('draws and measures text', async () => { const r = await run("const b = penpot.createBoard(), f = b.addFlexLayout(), s = penpot.createText('Hi'); b.appendChild(s); b.horizontalSizing = 'auto'; await penpot.waitForLayoutUpdate(); const w = [b.width, s.width]; b.remove(); return w"); const [b, s] = JSON.parse(r.result); assert.ok(s > 5 && Math.abs(b - s) < 1, r.result); });
  for (const code of ['return typeof process', 'return typeof require', 'return typeof fetch', 'return typeof globalThis.process', 'return typeof WebAssembly', 'return typeof XMLHttpRequest', 'return typeof document', 'return typeof window']) await t.test(code, async () => assert.equal((await run(code)).result, '"undefined"'));
  for (const code of ["return (()=>{}).constructor('return process')()", "return (async()=>{}).constructor('return process')()", "return (function*(){}).constructor('return process')()", "return import('node:fs')", "return penpot.createBoard.constructor('return process')()", "return penpot.root.constructor.constructor('return process')()", "return setTimeout.constructor('return process')()", 'Array.prototype.map = 1', 'Object.prototype.x = 1', "return console.log.constructor('return process')()"]) await t.test(code, async () => assert.ok((await run(code)).error));
  await t.test('errors do not show folders of the server', async () => { const r = await run('null.x'); assert.ok(r.error && !JSON.stringify(r).includes('/src/') && !JSON.stringify(r).includes('vendor')); });
  await t.test('timers do not stop the app', async () => { const r = await run('const id = setTimeout(() => {}, 5000); clearTimeout(id); await new Promise((r) => setTimeout(r, 50)); return typeof id'); assert.equal(r.result, '"number"'); assert.equal((await run('return 1')).result, '1'); });
  setTimeout(() => process.exit(process.exitCode ?? 0), 500).unref();
});
