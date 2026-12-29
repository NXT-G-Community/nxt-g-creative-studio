// One process for one user and one file. It opens the file with Penpot's own app and runs the drawing code in its sandbox.
import process from 'node:process';
import { fileURLToPath } from 'node:url';
import { boot } from './engine.mjs';
import { createSandbox } from './sandbox.mjs';

const vendor = fileURLToPath(new URL('../vendor/', import.meta.url)), send = process.send.bind(process);
const debug = process.env.STUDIO_DEBUG ? (what, e) => console.error(what, String(e?.stack ?? e).slice(0, 800)) : () => {};
for (const k of Object.keys(process.env)) delete process.env[k];
// The app reports these on the screen, and a browser goes on after them. What matters comes back through waitForSave.
process.on('unhandledRejection', (e) => debug('rejection', e)); process.on('uncaughtException', (e) => debug('exception', e));
process.on('disconnect', () => process.exit(0));

let app, run;
const ops = {
  async open({ baseUrl, publicUrl, headers, teamId, fileId, pageId, flags }) {
    app = await boot({ appDir: vendor + 'app', wasmDir: vendor + 'wasm', baseUrl, publicUrl, headers: () => headers, flags, log: () => {} });
    await app.start(); await app.open(teamId, fileId, pageId); run = await createSandbox(app);
  },
  /** A link can name another page than the one that is open since the last call. */
  async run({ code, pageId }) { if (pageId) await app.openPage(pageId); return run(code); },
};
process.on('message', async ({ id, op, args }) => {
  try { send({ id, ok: true, value: await ops[op](args) }); }
  catch (e) { send({ id, ok: false, error: String(e?.message ?? e).slice(0, 500) }); }
});
