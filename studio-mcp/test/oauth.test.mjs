// The login through the browser, against a stand-in for Penpot.
import assert from 'node:assert/strict';
import { createHash, randomBytes } from 'node:crypto';
import { createServer } from 'node:http';
import { after, before, test } from 'node:test';
import { start } from '../src/server.mjs';
import { Recent, visitor } from '../src/visitors.mjs';

const ORIGIN = 'https://mcp.example.com', RESOURCE = `${ORIGIN}/studio-mcp`, CLAUDE = 'https://claude.ai/api/mcp/auth_callback';
const ANN = '55555555-5555-4555-8555-555555555555', BOB = '66666666-6666-4666-8666-666666666666';
let fake, studio, live = new Map(), made = 0, seen = [];
before(async () => {
  fake = createServer(async (req, res) => {
    let body = ''; for await (const c of req) body += c; const m = req.url.split('/').pop(), p = JSON.parse(body || '{}'); seen.push([m, req.headers.cookie, req.headers.authorization]);
    const session = { 'auth-token=ann': ANN, 'auth-token=bob': BOB }[req.headers.cookie], token = live.get(req.headers.authorization?.slice(6)), id = session ?? token?.owner; res.setHeader('content-type', 'application/json');
    if (m === 'get-profile') return res.end(JSON.stringify(id ? { id, fullname: id === ANN ? 'Ann <b>' : 'Bob' } : { id: '00000000-0000-0000-0000-000000000000' }));
    if (!id) { res.statusCode = 401; return res.end('{}'); }
    if (m === 'create-access-token') { const t = `penpot-secret-${++made}`; live.set(t, { owner: id, id: String(made), ...p }); return res.end(JSON.stringify({ id: String(made), token: t })); }
    if (m === 'delete-access-token') { for (const [t, v] of live) if (v.id === p.id && v.owner === id) live.delete(t); res.statusCode = 204; return res.end(); }
    res.end('[]');
  });
  await new Promise((r) => fake.listen(0, '127.0.0.1', r)); const penpotUrl = `http://127.0.0.1:${fake.address().port}`, publicUrl = 'https://penpot.example.com';
  studio = await start({ penpotUrl, publicUrl, host: '127.0.0.1', port: 0, allowedHosts: [], maxFiles: 1, idle: 60, timeout: 10, memory: 300, oauth: { resource: RESOURCE, secret: 'x'.repeat(40), redirects: [CLAUDE], penpotUrl, publicUrl } });
});
after(async () => { await studio.close(); fake.close(); });

let turn = 0;
const ask = async (path, { method = 'GET', headers = {}, body, ip = `192.0.2.${++turn % 250}` } = {}) => { const r = await fetch(`http://127.0.0.1:${studio.port}${path}`, { method, headers: { 'x-real-ip': ip, ...headers }, body, redirect: 'manual' }); const text = await r.text(); let json; try { json = JSON.parse(text); } catch { /* a page */ } return { status: r.status, headers: r.headers, text, json }; };
const post = (path, values, headers = {}) => ask(path, { method: 'POST', headers: { 'content-type': 'application/x-www-form-urlencoded', ...headers }, body: new URLSearchParams(values).toString() });
const register = (redirect_uris = [CLAUDE], more = {}) => ask('/oauth/register', { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ client_name: 'Claude', redirect_uris, ...more }) });
const verifier = () => randomBytes(32).toString('base64url'), challenge = (v) => createHash('sha256').update(v).digest('base64url');
const query = (client_id, v, more = {}) => new URLSearchParams(Object.entries({ response_type: 'code', client_id, redirect_uri: CLAUDE, code_challenge: challenge(v), code_challenge_method: 'S256', state: 'st&1', resource: RESOURCE, ...more }).filter(([, x]) => x !== undefined)).toString();
const formOf = (text) => /name="request" value="([^"]+)"/.exec(text)?.[1];
const decide = (request, { decision = 'allow', cookie = 'other=1; auth-token=ann', origin = ORIGIN } = {}) => post('/oauth/authorize', { request, decision }, { cookie, ...(origin ? { origin } : {}) });
async function connect(redirect_uri = CLAUDE, registered = redirect_uri) {
  const { client_id } = (await register([registered])).json, v = verifier(), shown = await ask(`/oauth/authorize?${query(client_id, v, { redirect_uri })}`, { headers: { cookie: 'auth-token=ann' } });
  const sent = await decide(formOf(shown.text)), to = new URL(sent.headers.get('location')); return { client_id, v, redirect_uri, shown, to, code: to.searchParams.get('code') };
}
const redeem = (c, more = {}) => post('/oauth/token', { grant_type: 'authorization_code', code: c.code, redirect_uri: c.redirect_uri, client_id: c.client_id, code_verifier: c.v, resource: RESOURCE, ...more });
const tools = (token, more = {}) => ask('/mcp', { method: 'POST', headers: { 'content-type': 'application/json', accept: 'application/json, text/event-stream', ...(token ? { authorization: `Bearer ${token}` } : {}) }, body: JSON.stringify({ jsonrpc: '2.0', id: 1, method: 'tools/list', params: {} }), ...more });

test('a request without a token learns where to log in', async () => {
  const r = await tools(); assert.equal(r.status, 401); const at = /resource_metadata="([^"]+)"/.exec(r.headers.get('www-authenticate'))[1]; assert.equal(at, `${ORIGIN}/.well-known/oauth-protected-resource/studio-mcp`);
  const about = (await ask(new URL(at).pathname)).json; assert.equal(about.resource, RESOURCE); assert.deepEqual(about.authorization_servers, [ORIGIN]);
  const server = (await ask('/.well-known/oauth-authorization-server')).json; assert.equal(server.issuer, ORIGIN); assert.deepEqual(server.code_challenge_methods_supported, ['S256']); assert.deepEqual(server.token_endpoint_auth_methods_supported, ['none']);
  assert.equal(server.token_endpoint, `${RESOURCE}/oauth/token`);
});
test('connects, works, and keeps the Penpot token to itself', async () => {
  const c = await connect(); assert.equal(c.to.origin + c.to.pathname, CLAUDE); assert.equal(c.to.searchParams.get('state'), 'st&1'); assert.equal(c.to.searchParams.get('iss'), ORIGIN);
  assert.ok(c.shown.text.includes('Ann &#60;b&#62;')); assert.ok(!c.shown.text.includes('Ann <b>'));
  const t = await redeem(c); assert.equal(t.status, 200); assert.equal(t.json.token_type, 'Bearer'); assert.ok(!Buffer.from(t.json.access_token.slice(4), 'base64url').includes('penpot-secret'));
  assert.equal((await tools(t.json.access_token)).status, 200); assert.deepEqual([...live.values()].at(-1), { owner: ANN, id: String(made), name: 'Claude (NXT-G Studio MCP)', expiration: '4320h' });
  assert.equal(t.headers.get('cache-control'), 'no-store');
  // Only the login goes to Penpot, no other cookie of this address.
  assert.ok(seen.every(([, cookie]) => cookie === undefined || /^auth-token=\w+$/.test(cookie)));
});
test('a code works once, for its own client, address and secret', async () => {
  const a = await connect(); assert.equal((await redeem(a)).status, 200); assert.equal((await redeem(a)).json.error, 'invalid_grant');
  const other = (await register()).json.client_id;
  for (const wrong of [{ code_verifier: verifier() }, { redirect_uri: 'http://localhost:1/callback' }, { client_id: other }, { code_verifier: '' }]) {
    const c = await connect(), before = live.size; assert.equal((await redeem(c, wrong)).json.error, 'invalid_grant'); assert.equal((await redeem(c)).json.error, 'invalid_grant', 'one try');
    for (let i = 0; i < 20 && live.size === before; i++) await new Promise((r) => setTimeout(r, 10)); assert.equal(live.size, before - 1, 'its Penpot token is gone');
  }
  assert.equal((await redeem(await connect(), { resource: 'https://other.example/mcp' })).json.error, 'invalid_target');
  assert.equal((await redeem(a, { client_id: 'made-up' })).status, 401);
});
test('renews, only for the same client, and ends when the token is deleted in Penpot', async () => {
  const c = await connect(), t = (await redeem(c)).json, renew = (more = {}) => post('/oauth/token', { grant_type: 'refresh_token', refresh_token: t.refresh_token, client_id: c.client_id, ...more });
  const next = await renew(); assert.equal(next.status, 200); assert.equal((await tools(next.json.access_token)).status, 200);
  assert.equal((await renew({ client_id: (await register()).json.client_id })).json.error, 'invalid_grant'); assert.equal((await renew({ refresh_token: t.access_token })).json.error, 'invalid_grant');
  assert.equal((await tools(t.refresh_token)).status, 401, 'a refresh token is no access token');
  live.delete([...live.keys()].at(-1)); assert.equal((await renew()).json.error, 'invalid_grant');
});
test('codes go only to Claude and to this computer', async () => {
  for (const uri of ['https://evil.example/cb', 'https://claude.ai.evil.example/api/mcp/auth_callback', `${CLAUDE}?x=1`, `${CLAUDE}/`, 'http://claude.ai/api/mcp/auth_callback', 'javascript:alert(1)', 'http://localhost.evil.example/callback', 'http://localhost@evil.example/', 'http://127.0.0.1#@evil.example/', 'myapp://callback', 7, null]) assert.equal((await register([uri])).json.error, 'invalid_redirect_uri', String(uri));
  assert.equal((await register([CLAUDE, 'https://evil.example/cb'])).json.error, 'invalid_redirect_uri'); assert.equal((await register([])).json.error, 'invalid_redirect_uri');
  const { client_id } = (await register()).json;
  for (const redirect_uri of ['https://evil.example/cb', 'http://localhost:5/callback', undefined]) { const r = await ask(`/oauth/authorize?${query(client_id, verifier(), { redirect_uri })}`, { headers: { cookie: 'auth-token=ann' } }); assert.equal(r.status, 400); assert.equal(r.headers.get('location'), null); }
  const c = await connect('http://localhost:53211/callback', 'http://localhost/callback'); assert.equal(c.to.host, 'localhost:53211'); assert.equal((await redeem(c)).status, 200, 'any port on this computer');
});
test('nothing happens without the click of the person who is logged in', async () => {
  const { client_id } = (await register()).json, url = `/oauth/authorize?${query(client_id, verifier())}`, before = made;
  const stranger = await ask(url); assert.match(stranger.text, /Log in to Penpot first/); assert.equal(formOf(stranger.text), undefined);
  const page = await ask(url, { headers: { cookie: 'auth-token=ann' } }), request = formOf(page.text);
  assert.equal((await decide(request, { origin: 'https://evil.example' })).status, 403); assert.equal((await decide(request, { origin: null })).status, 403); assert.equal((await decide(request, { origin: 'null' })).status, 403);
  assert.equal((await decide(request, { cookie: 'auth-token=bob' })).status, 403, 'a page made for somebody else'); assert.equal((await decide(request, { cookie: '' })).status, 403); assert.equal((await decide(request, { cookie: 'auth-token=bob; auth-token=ann' })).status, 403, 'two logins');
  assert.equal((await decide('made-up')).status, 400); assert.equal((await decide(client_id)).status, 400, 'another sealed value'); assert.equal(made, before);
  const refused = await decide(request, { decision: 'deny' }); assert.equal(new URL(refused.headers.get('location')).searchParams.get('error'), 'access_denied'); assert.equal((await decide(request)).status, 400, 'one answer'); assert.equal(made, before);
});
test('the page cannot be framed and allows no foreign script', async () => {
  const { client_id, client_name } = (await register([CLAUDE], { client_name: '<img src=x onerror=alert(1)>"' })).json; assert.ok(!/[<>"]/.test(client_name));
  const r = await ask(`/oauth/authorize?${query(client_id, verifier())}`, { headers: { cookie: 'auth-token=ann' } }), csp = r.headers.get('content-security-policy');
  assert.equal(r.headers.get('x-frame-options'), 'DENY'); assert.match(csp, /default-src 'none'/); assert.match(csp, /frame-ancestors 'none'/); assert.ok(!csp.includes('unsafe')); assert.ok(!r.text.includes('<img'));
});
test('asks for PKCE, and refuses doubled and foreign values', async () => {
  const { client_id } = (await register()).json, at = async (more) => { const r = await ask(`/oauth/authorize?${query(client_id, verifier(), more)}`, { headers: { cookie: 'auth-token=ann' } }); return new URL(r.headers.get('location')).searchParams.get('error'); };
  assert.equal(await at({ code_challenge: undefined }), 'invalid_request'); assert.equal(await at({ code_challenge_method: 'plain' }), 'invalid_request'); assert.equal(await at({ response_type: 'token' }), 'unsupported_response_type'); assert.equal(await at({ resource: 'https://other.example/' }), 'invalid_target');
  assert.equal((await ask(`/oauth/authorize?${query(client_id, verifier())}&redirect_uri=https://evil.example`)).status, 400);
  assert.equal((await post('/oauth/token', { grant_type: 'password', client_id })).json.error, 'unsupported_grant_type');
  assert.equal((await ask('/oauth/authorize?client_id=x')).status, 400); assert.equal((await ask('/oauth/none')).status, 404); assert.equal((await ask('/oauth/token')).status, 404);
});
test('slows down a visitor who asks too often, and nobody else', async () => {
  let last; for (let i = 0; i < 61; i++) last = await ask('/oauth/authorize?client_id=x', { ip: '198.51.100.1' }); assert.equal(last.status, 429); assert.equal((await ask('/oauth/authorize?client_id=x', { ip: '198.51.100.2' })).status, 400);
});
test('guesses from one address do not stop people who logged in', async () => {
  const t = (await redeem(await connect())).json.access_token, ip = '198.51.100.9';
  for (let i = 0; i < 20; i++) await tools(`guess${i}`, { ip }); assert.equal((await tools('guess', { ip })).status, 429); assert.equal((await tools('nxg_guess', { ip })).status, 429); assert.equal((await tools(t, { ip })).status, 200);
  const first = await tools('', { ip }); assert.equal(first.status, 401); assert.match(first.headers.get('www-authenticate'), /resource_metadata/);
});
test('connecting does not depend on what others behind the same address do', async () => {
  for (let i = 0; i < 70; i++) await ask('/oauth/token', { method: 'POST', headers: { 'content-type': 'application/x-www-form-urlencoded' }, body: 'client_id=x', ip: '198.51.100.20' });
  assert.equal((await ask('/oauth/register', { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ redirect_uris: [CLAUDE] }), ip: '198.51.100.20' })).status, 201);
});
test('one visitor is one address, or one IPv6 network', () => {
  assert.equal(visitor('192.0.2.7'), '192.0.2.7'); assert.equal(visitor('::ffff:192.0.2.7'), '192.0.2.7');
  assert.equal(visitor('2001:db8:1:2:3:4:5:6'), visitor('2001:db8:1:2::9')); assert.equal(visitor('2001:DB8:0001:2::9'), '2001:db8:1:2'); assert.equal(visitor('2001:db8::1'), '2001:db8:0:0'); assert.notEqual(visitor('2001:db8:1:3::9'), visitor('2001:db8:1:2::9')); assert.equal(visitor('::1'), '0:0:0:0');
  const r = new Recent(2); assert.ok(r.add('a')); assert.ok(r.add('a')); assert.equal(r.add('a'), false); assert.ok(r.isFull('a')); assert.ok(r.add('b'));
});
