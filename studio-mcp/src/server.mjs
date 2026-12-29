// NXT-G Creative Studio MCP: draws in Penpot files on the server, without a browser.
import { createServer } from 'node:http';
import { McpServer, createMcpHandler, localhostAllowedHostnames, validateHostHeader, validateOriginHeader } from '@modelcontextprotocol/server';
import { toNodeHandler } from '@modelcontextprotocol/node';
import { config } from './config.mjs';
import { createOAuth } from './oauth.mjs';
import { Penpot } from './penpot.mjs';
import { Pool } from './pool.mjs';
import { registerTools } from './tools.mjs';
import { Recent, visitor } from './visitors.mjs';

const MAX_BODY = 12 * 1024 * 1024, TOKEN = /^Bearer +([A-Za-z0-9\-._~+/]+=*)$/i, KEEP = 60000, WRONG_PER_MINUTE = 20;

export function start(settings = config()) {
  const pool = new Pool({ ...settings, max: settings.maxFiles, baseUrl: settings.penpotUrl }), known = new Map();
  // Counted for each address, so that a stranger cannot lock out everybody else.
  const wrong = new Recent(WRONG_PER_MINUTE);
  const oauth = settings.oauth ? createOAuth(settings.oauth) : null;
  const hosts = settings.allowedHosts.length ? settings.allowedHosts : localhostAllowedHostnames();

  /** A name that a client sent, safe for one line of the log. */
  const plain = (name) => String(name ?? '-').replace(/[^\w/.-]/g, '?').slice(0, 60);

  /** The token of a request: a Penpot access token as it is, or one from the login through the browser, which has it inside. `ours`: made by this server. */
  function bearer(req) {
    const text = TOKEN.exec(req.headers.authorization ?? '')?.[1]; if (!text || text.length > 4000) return {};
    const inside = oauth?.unseal(text); return inside === undefined ? { token: text } : { token: inside, ours: true };
  }

  /** Every request needs a token that Penpot itself accepts. A good answer is remembered for a minute. */
  async function user(token) {
    if (!token) return null;
    const penpot = new Penpot({ url: settings.penpotUrl, headers: { authorization: `Token ${token}` } }), hit = known.get(penpot.key);
    if (hit && Date.now() - hit.at < KEEP) return hit;
    const profile = await penpot.whoami(); if (!profile) { known.delete(penpot.key); return null; }
    const entry = { penpot: hit?.penpot ?? penpot, profile, at: Date.now() }; known.set(penpot.key, entry);
    if (known.size > 500) known.delete(known.keys().next().value);
    return entry;
  }

  const handler = createMcpHandler((ctx) => {
    const server = new McpServer({ name: 'nxt-g-creative-studio-mcp', title: 'NXT-G Creative Studio MCP', version: '0.1.0' }, { instructions: 'Draws in Penpot files on the server, without a browser. Start with get_guide, then list_files.' });
    registerTools(server, { penpot: ctx.authInfo.extra.penpot, pool, publicUrl: settings.publicUrl }); return server;
  });
  const serve = toNodeHandler(handler), reply = (res, status, message, headers = {}) => { res.writeHead(status, { 'content-type': 'application/json', 'cache-control': 'no-store', ...headers }); res.end(JSON.stringify({ jsonrpc: '2.0', error: { code: -32000, message }, id: null })); };

  const http = createServer({ requestTimeout: 60000, headersTimeout: 15000, maxHeaderSize: 16384 }, async (req, res) => {
    res.setHeader('x-content-type-options', 'nosniff');
    try {
      const path = req.url.split('?')[0];
      if (path === '/healthz') { res.writeHead(200, { 'content-type': 'text/plain' }); return res.end('ok'); }
      const login = oauth?.owns(path); if (path !== '/mcp' && !login) return reply(res, 404, 'Not found');
      // Stops web pages from reaching this server through somebody's browser.
      if (!validateHostHeader(req.headers.host, hosts).ok || !login && !validateOriginHeader(req.headers.origin, hosts).ok) return reply(res, 403, 'This address is not allowed. See STUDIO_MCP_ALLOWED_HOSTS.');
      // The web server in front of this one names the visitor. Without one, all requests come from this computer.
      const address = visitor(req.headers['x-real-ip'] ?? req.socket.remoteAddress);
      if (login) return await oauth.handle(req, res, path, address);
      // Guesses from one address stop neither the tokens of this server, which need no question to Penpot, nor a first request, which must learn where to log in.
      const { token, ours } = bearer(req);
      if (token && !ours && wrong.isFull(address)) return reply(res, 429, 'Too many wrong tokens. Try again in a minute.', { 'retry-after': '60' });
      const who = await user(token);
      if (!who) { if (token && !ours) { wrong.add(address); console.log(new Date().toISOString(), 'a wrong token was refused'); } return reply(res, 401, 'A valid Penpot access token is required.', { 'www-authenticate': oauth?.challenge ?? 'Bearer' }); }
      let body;
      if (req.method === 'POST') {
        const parts = []; let size = 0;
        for await (const c of req) { size += c.length; if (size > MAX_BODY) { reply(res, 413, 'The request is too large.', { connection: 'close' }); return req.destroy(); } parts.push(c); }
        try { body = JSON.parse(Buffer.concat(parts).toString('utf8')); } catch { return reply(res, 400, 'The request is not valid JSON.'); }
      }
      const began = Date.now(); res.on('finish', () => body && console.log(new Date().toISOString(), who.profile.id.slice(-6), plain(body.method === 'tools/call' ? body.params?.name : body.method), res.statusCode, `${Date.now() - began} ms`));
      req.auth = { token: '', clientId: who.profile.id, scopes: [], extra: { penpot: who.penpot } };
      await serve(req, res, body);
    } catch (e) { console.error(new Date().toISOString(), String(e?.stack ?? e).slice(0, 600)); if (!res.headersSent) reply(res, 500, 'Something went wrong on the server.'); else res.end(); }
  });
  return new Promise((ok, no) => { http.once('error', no); http.listen(settings.port, settings.host, () => ok({ http, pool, port: http.address().port, async close() { await oauth?.close(); pool.close(); http.closeAllConnections(); http.close(); await handler.close(); } })); });
}

if (process.argv[1] && import.meta.url === new URL(`file://${process.argv[1]}`).href) {
  const s = await start(); console.log(`NXT-G Creative Studio MCP listens on port ${s.port}`);
  for (const sig of ['SIGTERM', 'SIGINT']) process.once(sig, () => s.close().finally(() => process.exit(0)));
}
