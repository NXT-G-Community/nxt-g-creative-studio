// The tools that a design assistant sees.
import { z } from 'zod';
import { apiInfo, guide } from './docs.mjs';
import { UserError } from './penpot.mjs';

const file = z.string().min(8).max(2000).describe('Id of the file, or its Penpot link');
const text = (t) => ({ content: [{ type: 'text', text: typeof t === 'string' ? t : JSON.stringify(t, null, 1) }] });
const q = JSON.stringify;

/** Finds a shape inside the sandbox: by id, by name, or the whole page. */
const PAGE_PICTURES = 6;
const FIND = `const studioFind = async (ref) => {
  if (ref === 'page') return penpot.root;
  const byId = penpotUtils.findShapeById(ref); if (byId) { const page = penpotUtils.getPageForShape(byId); if (page && page.id !== penpot.currentPage.id) { await penpot.openPage(page); return penpotUtils.findShapeById(ref); } return byId; }
  for (const page of [penpot.currentPage, ...penpot.currentFile.pages.filter((p) => p.id !== penpot.currentPage.id)]) { const hit = penpotUtils.findShape((s) => s.name === ref, page.root); if (hit) { if (page.id === penpot.currentPage.id) return hit; await penpot.openPage(page); return penpotUtils.findShapeById(hit.id); } }
  throw new Error('No shape with the id or name ' + JSON.stringify(ref));
};`;

export function registerTools(server, { penpot, pool, publicUrl }) {
  const add = (name, title, description, shape, hints, fn) => server.registerTool(name, { title, description, inputSchema: z.object(shape), annotations: { title, openWorldHint: false, ...hints } }, async (args) => {
    try { return await fn(args); }
    catch (e) { if (!(e instanceof UserError)) console.error(new Date().toISOString(), name, String(e?.stack ?? e).slice(0, 600)); return { isError: true, ...text(e instanceof UserError ? e.message : 'Something went wrong on the server.') }; }
  });
  const inFile = async (ref, code) => { const where = await penpot.locate(ref), r = await pool.run(penpot, where, code); return { where, r }; };
  const output = (r) => {
    if (r.error) throw new UserError([r.error + (r.line ? ` (line ${r.line} of the code)` : ''), r.log && `Log:\n${r.log}`].filter(Boolean).join('\n\n'));
    return [r.result, r.log && `Log:\n${r.log}`].filter(Boolean).join('\n\n') || 'Done and saved.';
  };
  const reads = { readOnlyHint: true, destructiveHint: false, idempotentHint: true };

  add('get_guide', 'Read the drawing guide', 'How to draw in Penpot with run_code: shapes, layouts, text, components, variants, tokens. Read this once before the first run_code.', {}, reads, async () => text(guide()));
  add('api_info', 'Look up the drawing API', 'Documentation of a type of the Penpot plugin API, or of one of its members.', { type: z.string().max(80).describe('For example Board, Text, FlexLayout, LibraryComponent'), member: z.string().max(80).optional() }, reads, async ({ type, member }) => text(apiInfo(type, member)));
  add('list_files', 'List files', 'Penpot files that this account can open, newest first, with their id, project and team.', { search: z.string().max(100).optional().describe('Part of the file name') }, reads, async (a) => text((await penpot.files(a)).slice(0, 60)));
  add('create_file', 'Create a file', 'Creates an empty Penpot file and returns its id and link.', { name: z.string().min(1).max(200), project: z.string().max(200).optional().describe('Name or id of the project. Without it: the personal Drafts') }, { destructiveHint: false }, async (a) => { const f = await penpot.createFile(a), where = await penpot.locate(f.id); return text({ ...f, link: penpot.link(where, publicUrl) }); });
  add('file_overview', 'Look at a file', 'Pages of a file, the boards on each page with their size, and the components, colours and typographies of its library.', { file }, reads, async (a) => {
    const { where, r } = await inFile(a.file, `const f = penpot.currentFile, lib = penpot.library.local;
      return { name: f.name, pages: f.pages.map((p) => ({ id: p.id, name: p.name, active: p.id === penpot.currentPage.id || undefined, boards: p.root.children.slice(0, 80).map((s) => [s.name, s.type, Math.round(s.x), Math.round(s.y), Math.round(s.width), Math.round(s.height), s.id].join(' | ')) })),
        components: [...new Set(lib.components.map((c) => [c.path, c.name].filter(Boolean).join(' / ')))].slice(0, 300), colors: lib.colors.map((c) => [c.path, c.name].filter(Boolean).join(' / ') + ' ' + (c.color ?? 'gradient')).slice(0, 200), typographies: lib.typographies.map((t) => t.name + ' ' + t.fontFamily + ' ' + t.fontSize).slice(0, 100) };`);
    return text(`${output(r)}\n\nLink: ${penpot.link(where, publicUrl)}`);
  });
  add('run_code', 'Draw with code', 'Runs JavaScript with the Penpot plugin API (`penpot`, `penpotUtils`, `storage`, `console`) in a file, and reports back after the changes are saved. The code is the body of an async function: use `return` for the result. Read get_guide first.', { file, code: z.string().min(1).max(200000), page: z.string().max(200).optional().describe('Name or id of the page to draw on') }, { destructiveHint: true }, async (a) => {
    const open = a.page ? `{ const p = penpot.currentFile.pages.find((x) => x.id === ${q(a.page)} || x.name === ${q(a.page)}); if (!p) throw new Error('No page ' + ${q(q(a.page))}); await penpot.openPage(p); } ` : '';
    return text(output((await inFile(a.file, open + a.code)).r));
  });
  add('screenshot', 'Take a picture', 'A picture of a board or another shape, or of the boards of a page, as they look now.', { file, shape: z.string().max(200).default('page').describe("Id or name of the shape, or 'page' for the first boards of the current page"), width: z.number().int().min(50).max(2400).default(1000).describe('Longest side of the picture in pixels'), format: z.enum(['png', 'jpeg', 'svg']).default('png') }, reads, async (a) => {
    const picture = async (shape, width) => {
      const { r } = await inFile(a.file, `${FIND}
      const s = await studioFind(${q(shape)});
      return await s.export({ type: ${q(a.format)}, scale: ${a.format === 'svg' ? 1 : `Math.min(4, ${width} / Math.max(s.width, s.height, 1))`} });`);
      if (!r.bytes) return text(output(r));
      if (a.format === 'svg') return text(Buffer.from(r.bytes).toString('utf8'));
      return { content: [{ type: 'image', mimeType: `image/${a.format}`, data: Buffer.from(r.bytes).toString('base64') }] };
    };
    if (a.shape !== 'page') return picture(a.shape, a.width);
    // Penpot has no picture of a whole page, so this gives its boards one by one, in reading order.
    const { r } = await inFile(a.file, 'return penpot.root.children.map((s) => ({ id: s.id, name: s.name, x: s.x, y: s.y })).sort((a, b) => a.y - b.y || a.x - b.x);');
    if (r.error || !r.result) return text(output(r));
    const boards = JSON.parse(r.result), content = []; if (!boards.length) return text('The page is empty.');
    for (const b of boards.slice(0, PAGE_PICTURES)) { const one = await picture(b.id, Math.min(a.width, 800)); content.push({ type: 'text', text: `${b.name} (${b.id})` }, ...one.content); }
    if (boards.length > PAGE_PICTURES) content.push({ type: 'text', text: `${boards.length - PAGE_PICTURES} more on this page: ${boards.slice(PAGE_PICTURES, 60).map((b) => `${b.name} (${b.id})`).join(', ')}` });
    return { content };
  });
  add('import_image', 'Place an image', 'Places a PNG, JPEG, WebP, GIF or SVG image on the current page and returns its id.', { file, name: z.string().min(1).max(200), data: z.string().max(11000000).describe('The image as base64'), mimeType: z.enum(['image/png', 'image/jpeg', 'image/webp', 'image/gif', 'image/svg+xml']), width: z.number().min(1).max(20000).optional() }, { destructiveHint: false }, async (a) => {
    if (!/^[A-Za-z0-9+/=\s]+$/.test(a.data)) throw new UserError('The image is not valid base64.');
    const { r } = await inFile(a.file, `const s = await penpotUtils.importImage(${q(a.data)}, ${q(a.mimeType)}, ${q(a.name)}, undefined, undefined, ${a.width ?? 'undefined'}, undefined); return { id: s.id, width: s.width, height: s.height };`);
    if (/http error/.test(r.error ?? '')) throw new UserError('Penpot did not accept this image. Check that the data is a complete, valid image of the given type.');
    return text(output(r));
  });
}
