// Login through the browser, so that Claude only needs the address of this server ("Add connector").
// OAuth 2.1 for public clients: code with PKCE, RFC 7591 (registration), 8414 and 9728 (metadata), 8707 (resource), 9207 (iss).
//
// This server stores nothing. Client ids and tokens carry their own content, sealed with STUDIO_MCP_SECRET. Behind them is a normal
// Penpot access token, made when the person clicks Allow. It never leaves this server unsealed, so what the client holds works here
// and nowhere else. Deleting the token in Penpot ends the connection.
import { createCipheriv, createDecipheriv, createHash, hkdfSync, randomBytes, randomUUID, timingSafeEqual } from 'node:crypto';
import { Penpot, UserError } from './penpot.mjs';
import { consentPage, loginPage, messagePage } from './oauth-pages.mjs';
import { Recent } from './visitors.mjs';

const MINUTE = 60000, FORM_FOR = 10 * MINUTE, CODE_FOR = 2 * MINUTE, ACCESS_FOR = 60 * MINUTE, DAYS = 180, PREFIX = 'nxg_', SCOPE = 'penpot';
const MAX_BODY = 16384, MAX_CODES = 200, PER_MINUTE = 60;
const LOOPBACK = new Set(['localhost', '127.0.0.1', '[::1]']);
const digest = (text) => createHash('sha256').update(text).digest('base64url');
const same = (a, b) => { const x = Buffer.from(String(a)), y = Buffer.from(String(b)); return x.length === y.length && timingSafeEqual(x, y); };

/** A failure with an OAuth error code. */
class OAuthError extends Error { constructor(code, text, status = 400) { super(text); this.code = code; this.status = status; } }

export function createOAuth({ resource, secret, redirects, penpotUrl, publicUrl, session = 'auth-token' }) {
  if (secret.length < 32) throw new Error('STUDIO_MCP_SECRET must have at least 32 characters. Make one with: openssl rand -hex 32');
  const { origin, pathname } = new URL(resource), endpoint = (name) => `${resource}/oauth/${name}`;
  const keys = new Map(), codes = new Map(), used = new Map(), visits = new Recent(PER_MINUTE);

  // ---------- sealed values ----------

  const key = (purpose) => { if (!keys.has(purpose)) keys.set(purpose, Buffer.from(hkdfSync('sha256', secret, 'nxt-g-creative-studio-mcp', purpose, 32))); return keys.get(purpose); };
  function seal(purpose, value) {
    const iv = randomBytes(12), c = createCipheriv('aes-256-gcm', key(purpose), iv), body = Buffer.concat([c.update(JSON.stringify(value), 'utf8'), c.final()]);
    return Buffer.concat([iv, c.getAuthTag(), body]).toString('base64url');
  }
  /** The content, or null when this server did not seal it for this purpose. */
  function open(purpose, text) {
    try {
      const b = Buffer.from(String(text), 'base64url'); if (b.length < 29) return null;
      const d = createDecipheriv('aes-256-gcm', key(purpose), b.subarray(0, 12), { authTagLength: 16 }); d.setAuthTag(b.subarray(12, 28));
      return JSON.parse(Buffer.concat([d.update(b.subarray(28)), d.final()]).toString('utf8'));
    } catch { return null; }
  }

  // ---------- where an answer may go ----------

  const loopback = (uri) => { try { const u = new URL(uri); return u.protocol === 'http:' && LOOPBACK.has(u.hostname) && !u.username && !u.password && !u.hash ? u : null; } catch { return null; } };
  /** Codes go to the known addresses of Claude or to a program on the person's own computer, never to any other web site. */
  const allowed = (uri) => typeof uri === 'string' && uri.length <= 300 && (redirects.includes(uri) || loopback(uri) !== null);
  /** Programs open a new port each time, so the port of a loopback address does not count. */
  const matches = (registered, uri) => registered === uri || (() => { const a = loopback(registered), b = loopback(uri); return a && b && a.hostname === b.hostname && a.pathname === b.pathname && a.search === b.search; })();
  const back = (uri, values) => { const u = new URL(uri); for (const [k, v] of Object.entries({ ...values, iss: origin })) if (v !== undefined) u.searchParams.set(k, v); return u.href; };

  // ---------- answers ----------

  const json = (res, status, body) => { res.writeHead(status, { 'content-type': 'application/json', 'cache-control': 'no-store', pragma: 'no-cache' }); res.end(JSON.stringify(body)); };
  const go = (res, location) => { res.writeHead(303, { location, 'cache-control': 'no-store', 'referrer-policy': 'no-referrer' }); res.end(); };
  function page(res, status, make) {
    const nonce = randomBytes(16).toString('base64');
    res.writeHead(status, {
      'content-type': 'text/html; charset=utf-8', 'cache-control': 'no-store', 'x-frame-options': 'DENY',
      // With "no-referrer" the browser would hide the origin of the form, which is checked below.
      'referrer-policy': 'same-origin',
      // No form-action: browsers apply it to every redirect after the form too, and that would stop the way back to the app.
      'content-security-policy': `default-src 'none'; style-src 'nonce-${nonce}'; script-src 'nonce-${nonce}'; img-src data:; frame-ancestors 'none'; base-uri 'none'`,
    });
    res.end(make(nonce));
  }

  async function body(req, type) {
    if (!(req.headers['content-type'] ?? '').toLowerCase().startsWith(type)) throw new OAuthError('invalid_request', `The request must be ${type}.`);
    const parts = []; let size = 0;
    for await (const c of req) { size += c.length; if (size > MAX_BODY) throw new OAuthError('invalid_request', 'The request is too large.', 413); parts.push(c); }
    return Buffer.concat(parts).toString('utf8');
  }
  /** Every name once, so that a check never looks at another value than the use. */
  function fields(text) {
    const out = Object.create(null);
    for (const [k, v] of new URLSearchParams(text)) { if (k in out) throw new OAuthError('invalid_request', `"${k.slice(0, 40)}" is given twice.`); out[k] = v; }
    return out;
  }

  // ---------- who is asking ----------

  const cookie = new RegExp(`(?:^|;\\s*)${session.replace(/[^\w-]/g, '')}=([^;]*)`, 'g');
  /** The person who is logged in to Penpot in this browser, or null. Only the login itself is passed on, no other cookie. */
  async function person(req) {
    // Two of them: somebody else may have placed one, and it is not clear whose login counts.
    const found = [...(req.headers.cookie ?? '').matchAll(cookie)]; if (found.length !== 1 || !/^[\w.~+/=-]{1,4000}$/.test(found[0][1])) return null;
    const penpot = new Penpot({ url: penpotUrl, headers: { cookie: `${session}=${found[0][1]}` } }), profile = await penpot.whoami();
    return profile && { penpot, profile };
  }
  const withToken = (token) => new Penpot({ url: penpotUrl, headers: { authorization: `Token ${token}` } });

  const drop = (entry) => withToken(entry.t).rpc('delete-access-token', { id: entry.id }).catch(() => {});

  // ---------- the steps ----------

  async function register(req, res) {
    let m; try { m = JSON.parse(await body(req, 'application/json')); } catch (e) { if (e instanceof OAuthError) throw e; throw new OAuthError('invalid_client_metadata', 'The request is not valid JSON.'); }
    const uris = m?.redirect_uris;
    if (!Array.isArray(uris) || !uris.length || uris.length > 5 || !uris.every(allowed)) throw new OAuthError('invalid_redirect_uri', 'This server only works with Claude and with programs on your own computer. See STUDIO_MCP_REDIRECTS.');
    const name = (typeof m.client_name === 'string' ? m.client_name : '').replace(/[^\p{L}\p{N} ._()+-]/gu, '').trim().slice(0, 40) || 'An app';
    json(res, 201, { client_id: seal('client', { n: name, r: uris }), client_id_issued_at: Math.floor(Date.now() / 1000), client_name: name, redirect_uris: uris, token_endpoint_auth_method: 'none', grant_types: ['authorization_code', 'refresh_token'], response_types: ['code'], scope: SCOPE });
  }

  async function authorize(req, res) {
    const at = req.url.indexOf('?'), q = fields(at < 0 ? '' : req.url.slice(at + 1)), client = q.client_id && open('client', q.client_id);
    // Before the client and its address are known to be good, nothing is sent there.
    if (!client) return page(res, 400, (n) => messagePage(n, 'This connection is not known', 'Remove the connector in your app and add it again.'));
    if (!allowed(q.redirect_uri) || !client.r.some((r) => matches(r, q.redirect_uri))) return page(res, 400, (n) => messagePage(n, 'This connection is not allowed', 'The app asked to return to an address that it did not register.'));
    const no = (error, error_description) => go(res, back(q.redirect_uri, { error, error_description, state: q.state }));
    if ((q.state ?? '').length > 4096) return page(res, 400, (n) => messagePage(n, 'This connection is not allowed', 'The app sent a request that is too long.'));
    if (q.response_type !== 'code') return no('unsupported_response_type');
    if (q.code_challenge_method !== 'S256' || !/^[\w-]{43}$/.test(q.code_challenge ?? '')) return no('invalid_request', 'PKCE with S256 is required.');
    if (q.resource !== undefined && !isResource(q.resource)) return no('invalid_target');

    const who = await person(req);
    if (!who) return page(res, 200, (n) => loginPage(n, { client: client.n, penpot: publicUrl }));
    const form = seal('form', { i: randomUUID(), p: who.profile.id, c: digest(q.client_id), n: client.n, r: q.redirect_uri, h: q.code_challenge, s: q.state, e: Date.now() + FORM_FOR });
    const target = loopback(q.redirect_uri);
    page(res, 200, (n) => consentPage(n, { client: client.n, person: who.profile.name, email: who.profile.email, form, returnsTo: target ? 'an app on this computer' : new URL(q.redirect_uri).host, days: DAYS }));
  }

  async function decide(req, res) {
    // The form counts only when this server's own page sent it, from the browser of the person it was made for.
    if (req.headers.origin !== origin || !['same-origin', undefined].includes(req.headers['sec-fetch-site'])) return page(res, 403, (n) => messagePage(n, 'This request was not accepted', 'It did not come from this page. Start again in your app.'));
    const f = fields(await body(req, 'application/x-www-form-urlencoded')), form = f.request && open('form', f.request);
    if (!form || form.e < Date.now() || used.has(form.i)) return page(res, 400, (n) => messagePage(n, 'This page is too old', 'Start again in your app.'));
    const who = await person(req);
    if (!who || who.profile.id !== form.p) return page(res, 403, (n) => messagePage(n, 'You are logged in as somebody else', 'Start again in your app.'));
    for (const [id, until] of used) if (until < Date.now()) used.delete(id);
    if (used.has(form.i)) return page(res, 400, (n) => messagePage(n, 'This page is too old', 'Start again in your app.'));
    used.set(form.i, form.e);
    if (f.decision !== 'allow') return go(res, back(form.r, { error: 'access_denied', state: form.s }));
    if (codes.size >= MAX_CODES) throw new OAuthError('temporarily_unavailable', 'Too many connections at the same time. Try again in a minute.', 503);
    const made = await who.penpot.rpc('create-access-token', { name: `${form.n} (NXT-G Studio MCP)`, expiration: `${DAYS * 24}h` });
    if (typeof made?.token !== 'string') throw new UserError('Penpot did not make a token.');
    const code = randomBytes(32).toString('base64url'), entry = { c: form.c, r: form.r, h: form.h, t: made.token, id: made.id };
    // A token that nobody fetched must not stay behind in Penpot.
    entry.timer = setTimeout(() => { codes.delete(digest(code)); drop(entry); }, CODE_FOR); entry.timer.unref();
    codes.set(digest(code), entry); go(res, back(form.r, { code, state: form.s }));
  }

  const pair = (token, client, until) => ({
    access_token: PREFIX + seal('access', { t: token, a: resource, e: Math.min(Date.now() + ACCESS_FOR, until) }), token_type: 'Bearer', expires_in: Math.max(1, Math.floor(Math.min(ACCESS_FOR, until - Date.now()) / 1000)),
    refresh_token: PREFIX + seal('refresh', { t: token, a: resource, c: client, e: until }), scope: SCOPE,
  });

  async function token(req, res) {
    const f = fields(await body(req, 'application/x-www-form-urlencoded')), client = f.client_id && open('client', f.client_id) ? digest(f.client_id) : null;
    if (!client) throw new OAuthError('invalid_client', 'This client is not known.', 401);
    if (f.resource !== undefined && !isResource(f.resource)) throw new OAuthError('invalid_target', 'This server is not the one that was asked for.');
    const bad = () => new OAuthError('invalid_grant', 'This login is not valid any more. Connect again.');
    if (f.grant_type === 'authorization_code') {
      const id = digest(f.code ?? ''), entry = codes.get(id); if (!entry) throw bad();
      // One try for each code, good or bad.
      codes.delete(id); clearTimeout(entry.timer);
      const good = entry.c === client && entry.r === f.redirect_uri && /^[\w.~-]{43,128}$/.test(f.code_verifier ?? '') && same(digest(f.code_verifier), entry.h);
      if (!good) { drop(entry); throw bad(); }
      return json(res, 200, pair(entry.t, client, Date.now() + DAYS * 24 * 60 * MINUTE));
    }
    if (f.grant_type === 'refresh_token') {
      const r = f.refresh_token?.startsWith(PREFIX) && open('refresh', f.refresh_token.slice(PREFIX.length));
      if (!r || r.c !== client || r.a !== resource || r.e < Date.now()) throw bad();
      if (!await withToken(r.t).whoami()) throw bad();
      return json(res, 200, pair(r.t, client, r.e));
    }
    throw new OAuthError('unsupported_grant_type', 'Use authorization_code or refresh_token.');
  }

  function isResource(uri) { return uri === resource || uri === `${resource}/`; }

  const documents = {
    '/.well-known/oauth-protected-resource': { resource, authorization_servers: [origin], scopes_supported: [SCOPE], bearer_methods_supported: ['header'], resource_name: 'NXT-G Creative Studio' },
    '/.well-known/oauth-authorization-server': {
      issuer: origin, authorization_endpoint: endpoint('authorize'), token_endpoint: endpoint('token'), registration_endpoint: endpoint('register'), response_types_supported: ['code'], response_modes_supported: ['query'],
      grant_types_supported: ['authorization_code', 'refresh_token'], code_challenge_methods_supported: ['S256'], token_endpoint_auth_methods_supported: ['none'], scopes_supported: [SCOPE], authorization_response_iss_parameter_supported: true,
    },
  };
  documents[`/.well-known/oauth-protected-resource${pathname}`] = documents['/.well-known/oauth-protected-resource'];
  documents[`/.well-known/oauth-authorization-server${pathname}`] = documents['/.well-known/oauth-authorization-server'];
  const routes = { 'GET /oauth/authorize': authorize, 'POST /oauth/authorize': decide, 'POST /oauth/token': token, 'POST /oauth/register': register };

  return {
    /** What a 401 says, so that the client finds the login. */
    challenge: `Bearer resource_metadata="${origin}/.well-known/oauth-protected-resource${pathname}", scope="${SCOPE}"`,
    /** undefined: not one of ours. null: ours, but too old. Otherwise the Penpot token inside. */
    unseal(text) {
      if (!text.startsWith(PREFIX)) return undefined;
      const a = open('access', text.slice(PREFIX.length)); if (!a || a.a !== resource) return undefined;
      return a.e < Date.now() ? null : a.t;
    },
    owns: (path) => path in documents || path.startsWith('/oauth/'),
    async handle(req, res, path, address) {
      const human = path === '/oauth/authorize';
      try {
        if (documents[path]) { if (req.method !== 'GET') throw new OAuthError('invalid_request', 'Use GET.', 405); return json(res, 200, documents[path]); }
        const route = routes[`${req.method} ${path}`]; if (!route) throw new OAuthError('invalid_request', 'Not found.', 404);
        // The other two come from the servers of Claude, which many people share, and they ask Penpot nothing without a sealed value.
        if (human && !visits.add(address)) throw new OAuthError('temporarily_unavailable', 'Too many requests. Try again in a minute.', 429);
        await route(req, res);
      } catch (e) {
        const known = e instanceof OAuthError, status = known ? e.status : e instanceof UserError ? 503 : 500, text = known || e instanceof UserError ? e.message : 'Something went wrong on the server.';
        if (!known && !(e instanceof UserError)) console.error(new Date().toISOString(), 'oauth', String(e?.stack ?? e).slice(0, 600));
        if (res.headersSent) return res.end();
        if (human) return page(res, status, (n) => messagePage(n, 'That did not work', text));
        json(res, status, { error: known ? e.code : 'temporarily_unavailable', error_description: text });
      }
    },
    async close() { const open = [...codes.values()]; codes.clear(); await Promise.all(open.map((entry) => { clearTimeout(entry.timer); return drop(entry); })); },
  };
}
