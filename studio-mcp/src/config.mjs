// Settings come from the environment, so no address or name of a particular server is written in the code.
const num = (name, fallback, min, max) => { const v = Number(process.env[name] ?? fallback); if (!Number.isFinite(v) || v < min || v > max) throw new Error(`${name} must be a number from ${min} to ${max}`); return v; };
const url = (name, fallback) => { const u = new URL(process.env[name] ?? fallback); if (!/^https?:$/.test(u.protocol) || u.username || u.password) throw new Error(`${name} must be an http(s) address without a password`); return u.href.replace(/\/$/, ''); };

export const config = () => {
  const penpotUrl = url('PENPOT_URL', 'http://127.0.0.1:9001'), publicUrl = url('PENPOT_PUBLIC_URL', penpotUrl);
  // Both together switch on the login through the browser.
  const resource = process.env.STUDIO_MCP_PUBLIC_URL ? url('STUDIO_MCP_PUBLIC_URL') : null, secret = process.env.STUDIO_MCP_SECRET ?? '';
  if (resource && !secret) throw new Error('STUDIO_MCP_PUBLIC_URL needs STUDIO_MCP_SECRET. Make one with: openssl rand -hex 32');
  const redirects = ['https://claude.ai/api/mcp/auth_callback', 'https://claude.com/api/mcp/auth_callback', ...(process.env.STUDIO_MCP_REDIRECTS ?? '').split(',').map((r) => r.trim()).filter(Boolean)];
  return {
    oauth: resource && { resource, secret, redirects, penpotUrl, publicUrl, session: process.env.PENPOT_SESSION_COOKIE || 'auth-token' },
    penpotUrl, publicUrl, host: process.env.STUDIO_MCP_HOST ?? '127.0.0.1', port: num('STUDIO_MCP_PORT', 4410, 1, 65535),
    allowedHosts: (process.env.STUDIO_MCP_ALLOWED_HOSTS ?? '').split(',').map((h) => h.trim().toLowerCase()).filter(Boolean),
    maxFiles: num('STUDIO_MCP_MAX_FILES', 1, 1, 50), idle: num('STUDIO_MCP_IDLE_SECONDS', 600, 30, 86400), timeout: num('STUDIO_MCP_TIMEOUT_SECONDS', 120, 10, 900), memory: num('STUDIO_MCP_MEMORY_MB', 600, 300, 8000),
  };
};
