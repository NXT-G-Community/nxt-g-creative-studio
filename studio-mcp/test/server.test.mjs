// The server against a stand-in for Penpot: who gets in, and what goes to the worker.
import assert from 'node:assert/strict';
import { createServer } from 'node:http';
import { after, before, test } from 'node:test';
import { start } from '../src/server.mjs';
import { Penpot } from '../src/penpot.mjs';

const TEAM = '11111111-1111-4111-8111-111111111111', DRAFTS = '22222222-2222-4222-8222-222222222222', FILE = '33333333-3333-4333-8333-333333333333', NOBODY = '00000000-0000-0000-0000-000000000000';
const seen = []; let fake, studio, calls = [];
const answers = { 'get-all-projects': () => [{ id: DRAFTS, teamId: TEAM, name: 'Drafts', isDefault: true, isDefaultTeam: true, teamName: 'Default' }], 'get-project-files': () => [{ id: FILE, name: 'Card' }], 'get-team-recent-files': () => [{ id: FILE, name: 'Card', projectId: DRAFTS, modifiedAt: '2026-01-01' }], 'create-file': (b) => ({ id: '44444444-4444-4444-8444-444444444444', name: b.name }) };

before(async () => {
  fake = createServer(async (req, res) => {
    let body = ''; for await (const c of req) body += c; const m = req.url.split('/').pop(); seen.push([m, req.headers.authorization]);
    const good = req.headers.authorization === 'Token good'; res.setHeader('content-type', 'application/json');
    if (m === 'get-profile') return res.end(JSON.stringify(good ? { id: '55555555-5555-4555-8555-555555555555', fullname: 'Test' } : { id: NOBODY }));
    if (!good) { res.statusCode = 401; return res.end('{}'); }
    res.end(JSON.stringify(answers[m]?.(JSON.parse(body || '{}')) ?? null));
  });
  await new Promise((r) => fake.listen(0, '127.0.0.1', r)); const penpotUrl = `http://127.0.0.1:${fake.address().port}`;
  studio = await start({ penpotUrl, publicUrl: 'https://penpot.example.com', host: '127.0.0.1', port: 0, allowedHosts: [], maxFiles: 1, idle: 60, timeout: 10, memory: 300 });
  studio.pool.run = async (penpot, where, code) => { calls.push({ where, code }); return code.includes('BOOM') ? { error: 'Error: BOOM', line: 1, log: '' } : code.includes('export') ? { bytes: new Uint8Array([1, 2, 3]), log: '' } : { result: '"ok"', log: '' }; };
});
after(async () => { await studio.close(); fake.close(); });

const post = async (method, params, { token = 'good', headers = {}, raw } = {}) => {
  const r = await fetch(`http://127.0.0.1:${studio.port}/mcp`, { method: 'POST', headers: { 'content-type': 'application/json', accept: 'application/json, text/event-stream', ...(token ? { authorization: `Bearer ${token}` } : {}), ...headers }, body: raw ?? JSON.stringify({ jsonrpc: '2.0', id: 1, method, params }) });
  const t = await r.text(); return { status: r.status, body: JSON.parse(/^data: (.*)$/m.exec(t)?.[1] ?? t) };
};
const call = async (name, args) => (await post('tools/call', { name, arguments: args })).body.result;

test('asks for a token that Penpot accepts', async () => {
  assert.equal((await post('tools/list', {}, { token: '' })).status, 401);
  assert.equal((await post('tools/list', {}, { token: 'bad' })).status, 401);
  assert.equal((await post('tools/list', {}, { token: '', headers: { authorization: 'Basic Z29vZA==' } })).status, 401);
  assert.equal((await post('tools/list', {})).status, 200);
});
test('many wrong tokens stop their own address, and nobody else', async () => {
  const from = (ip, token) => post('tools/list', {}, { token, headers: { 'x-real-ip': ip } });
  for (let i = 0; i < 20; i++) assert.equal((await from('192.0.2.1', `bad${i}`)).status, 401);
  assert.equal((await from('192.0.2.1', 'bad')).status, 429);
  assert.equal((await from('192.0.2.1', 'good')).status, 429);
  assert.equal((await from('192.0.2.2', 'good')).status, 200);
  for (let i = 0; i < 25; i++) assert.equal((await from('192.0.2.3', '')).status, 401);
  assert.equal((await from('192.0.2.3', 'good')).status, 200);
});
test('does not take a token from the address', async () => { assert.equal((await fetch(`http://127.0.0.1:${studio.port}/mcp?token=good&userToken=good`, { method: 'POST', body: '{}' })).status, 401); });
test('turns away other web sites', async () => { assert.equal((await post('tools/list', {}, { headers: { origin: 'https://evil.example' } })).status, 403); });
test('refuses requests that are too large or broken', async () => {
  assert.equal((await post('x', {}, { raw: '{' })).status, 400);
  const big = await post('x', {}, { raw: 'x'.repeat(13 * 1024 * 1024) }).catch(() => ({ status: 413 })); assert.equal(big.status, 413);
});
test('offers the tools', async () => { const { tools } = (await post('tools/list', {})).body.result; assert.deepEqual(tools.map((t) => t.name).sort(), ['api_info', 'create_file', 'file_overview', 'get_guide', 'import_image', 'list_files', 'run_code', 'screenshot']); });
test('lists files and creates one', async () => {
  assert.match((await call('list_files', {})).content[0].text, /Card/);
  assert.match((await call('create_file', { name: 'New' })).content[0].text, /penpot\.example\.com\/#\/workspace\?team-id=1111/);
  assert.match((await call('create_file', { name: 'New', project: 'Not there' })).content[0].text, /no project/);
});
test('runs code in the right file, and reports its errors', async () => {
  calls = []; assert.equal((await call('run_code', { file: `https://penpot.example.com/#/workspace?team-id=x&file-id=${FILE}&page-id=${TEAM}`, code: 'return 1' })).content[0].text, '"ok"');
  assert.deepEqual(calls[0].where, { fileId: FILE, teamId: TEAM, pageId: TEAM });
  const bad = await call('run_code', { file: FILE, code: 'BOOM' }); assert.equal(bad.isError, true); assert.match(bad.content[0].text, /BOOM \(line 1/);
});
test('names go into the code as text, never as code', async () => { calls = []; await call('screenshot', { file: FILE, shape: '"); penpot.root.remove(); ("' }); assert.ok(calls[0].code.includes(JSON.stringify('"); penpot.root.remove(); ("'))); assert.ok(!/^\s*penpot\.root\.remove/m.test(calls[0].code)); });
test('a file of somebody else is not found', async () => { const r = await call('run_code', { file: '99999999-9999-4999-8999-999999999999', code: 'return 1' }); assert.equal(r.isError, true); assert.match(r.content[0].text, /Not found/); });
test('images must be base64', async () => { const r = await call('import_image', { file: FILE, name: 'x', data: '`${1}`', mimeType: 'image/png' }); assert.equal(r.isError, true); });
test('two tokens never share a worker', () => { const p = (t) => new Penpot({ url: 'http://x', headers: { authorization: `Token ${t}` } }).key; assert.notEqual(p('a'), p('b')); assert.equal(p('a').includes('a b'), false); });
