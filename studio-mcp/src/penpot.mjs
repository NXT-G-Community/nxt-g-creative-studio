// Talks to the Penpot server on behalf of one user.
import { createHash } from 'node:crypto';

const NOBODY = '00000000-0000-0000-0000-000000000000';
const UUID = /^[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}$/i;

/** An error whose text may be shown to the caller. */
export class UserError extends Error {}

export class Penpot {
  #headers; #teams = new Map();

  constructor({ url, headers }) { this.url = url.replace(/\/$/, ''); this.#headers = headers; this.key = createHash('sha256').update(JSON.stringify(headers)).digest('hex'); }

  /** Only the worker that opens a file for this user receives these. */
  credentials() { return { ...this.#headers }; }

  async rpc(method, params = {}) {
    let r;
    try { r = await fetch(`${this.url}/api/main/methods/${method}`, { method: 'POST', headers: { 'content-type': 'application/json', accept: 'application/json', ...this.#headers }, body: JSON.stringify(params), signal: AbortSignal.timeout(30000) }); }
    catch { throw new UserError('Penpot did not answer. Try again in a moment.'); }
    const text = await r.text(); let data = null; try { data = text ? JSON.parse(text) : null; } catch { /* not JSON */ }
    if (r.ok) return data;
    if (r.status === 404) throw new UserError('Not found, or this account may not open it.');
    if (r.status === 401 || r.status === 403) throw new UserError('This account may not do that.');
    if (r.status === 429) throw new UserError('Penpot asks to slow down. Try again in a moment.');
    throw new UserError(`Penpot refused the request (${r.status}${data?.code ? ', ' + String(data.code).slice(0, 60) : ''}).`);
  }

  /** The profile behind the token, or null when the token is not valid. */
  async whoami() { const p = await this.rpc('get-profile'); return p?.id && p.id !== NOBODY ? { id: p.id, name: p.fullname, email: p.email } : null; }

  async projects() { const all = await this.rpc('get-all-projects'); for (const p of all) this.#teams.set(p.id, p.teamId); return all; }

  async files({ search } = {}) {
    const projects = await this.projects(), teams = new Map(projects.map((p) => [p.teamId, p.isDefaultTeam ? 'Personal' : p.teamName])), out = [];
    for (const [teamId, team] of teams) {
      const list = search ? await this.rpc('search-files', { 'team-id': teamId, 'search-term': search }) : await this.rpc('get-team-recent-files', { 'team-id': teamId });
      for (const f of list) { this.#teams.set(f.id, teamId); out.push({ id: f.id, name: f.name, project: projects.find((p) => p.id === f.projectId)?.name, team, modified: f.modifiedAt, shared: f.isShared || undefined }); }
    }
    return out.sort((a, b) => (a.modified < b.modified ? 1 : -1));
  }

  /** Accepts a file id or a link to the file, and returns { fileId, teamId, pageId }. */
  async locate(ref) {
    let fileId = String(ref).trim(), pageId;
    if (!UUID.test(fileId)) {
      const q = /[?&#]/.test(fileId) ? new URLSearchParams(fileId.slice(fileId.search(/\?/) + 1)) : new URLSearchParams();
      fileId = q.get('file-id') ?? ''; pageId = q.get('page-id') ?? undefined;
      if (!UUID.test(fileId)) throw new UserError('Give the id of the file or its Penpot link. Use list_files to find it.');
      if (pageId && !UUID.test(pageId)) pageId = undefined;
    }
    if (!this.#teams.has(fileId)) {
      for (const p of await this.projects()) { for (const f of await this.rpc('get-project-files', { 'project-id': p.id })) this.#teams.set(f.id, p.teamId); if (this.#teams.has(fileId)) break; }
    }
    if (!this.#teams.has(fileId)) throw new UserError('Not found, or this account may not open it.');
    return { fileId, teamId: this.#teams.get(fileId), pageId };
  }

  async createFile({ name, project }) {
    const projects = await this.projects();
    const target = project ? projects.find((p) => p.id === project || p.name.toLowerCase() === project.toLowerCase()) : projects.find((p) => p.isDefaultTeam && p.isDefault);
    if (!target) throw new UserError(`There is no project "${project}". Available: ${projects.map((p) => p.name).join(', ')}`);
    const f = await this.rpc('create-file', { name, 'project-id': target.id }); this.#teams.set(f.id, target.teamId);
    return { id: f.id, name: f.name, project: target.name };
  }

  link({ fileId, teamId, pageId }, publicUrl) { return `${publicUrl}/#/workspace?team-id=${teamId}&file-id=${fileId}${pageId ? `&page-id=${pageId}` : ''}`; }
}
