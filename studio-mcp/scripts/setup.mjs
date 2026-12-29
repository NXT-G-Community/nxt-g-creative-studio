// Collects the parts of Penpot that this program runs on. They are not part of this repository: they come from the official
// Penpot images of the version you use (see Dockerfile), and stay under Penpot's own licence (MPL-2.0).
// Usage: node scripts/setup.mjs <frontend js folder> <index.html> <exporter wasm folder> <mcp folder> <output folder>
import fs from 'node:fs';
import path from 'node:path';
import { createRequire } from 'node:module';

const [js, html, engine, mcp, out] = process.argv.slice(2);
if (!out) { console.error('Usage: node scripts/setup.mjs <frontend js> <index.html> <exporter wasm> <mcp> <output>'); process.exit(2); }
const put = (from, to) => { fs.mkdirSync(path.dirname(path.join(out, to)), { recursive: true }); fs.copyFileSync(from, path.join(out, to)); };

for (const f of ['libs.js', 'shared.js', 'main.js', 'main-workspace.js', 'config.js', 'translation.en.js']) put(path.join(js, f), `app/${f}`);
put(html, 'app/index.html'); for (const f of ['render-wasm.js', 'render-wasm.wasm']) put(path.join(engine, f), `wasm/${f}`);

// A few functions are private to their file. These lines make them available to src/engine.mjs.
const EXPORTS = {
  'main.js': { initializeTeam: '$app$main$data$team$initialize_team$$' },
  'main-workspace.js': { initializePersistence: '$app$main$data$persistence$initialize_persistence$$', initializeLayout: '$app$main$data$workspace$initialize_workspace_layout$$', initializeViewport: '$app$main$data$workspace$viewport$initialize_viewport$$' },
};
for (const [f, names] of Object.entries(EXPORTS)) {
  const file = path.join(out, 'app', f), text = fs.readFileSync(file, 'utf8');
  for (const n of Object.values(names)) if (!text.includes(`${n}=`)) { console.error(`This Penpot version is not supported: ${n} is missing in ${f}`); process.exit(1); }
  fs.appendFileSync(file, `\nexport const studioExports = { ${Object.entries(names).map(([k, n]) => `${k}: (...a) => ${n}(...a)`).join(', ')} };\n`);
}

const yaml = createRequire(path.join(path.resolve(mcp), 'package.json'))('js-yaml');
fs.mkdirSync(path.join(out, 'docs'), { recursive: true });
fs.writeFileSync(path.join(out, 'docs/api_types.json'), JSON.stringify(yaml.load(fs.readFileSync(path.join(mcp, 'data/api_types.yml'), 'utf8'))));
put(path.join(mcp, 'data/initial_instructions.md'), 'docs/initial_instructions.md');
console.log('Ready:', out);
