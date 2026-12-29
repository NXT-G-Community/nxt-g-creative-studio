// Loads the app once while the image is built, so that Node can keep the compiled code and later starts are quicker.
import process from 'node:process';
import { fileURLToPath } from 'node:url';
import { boot } from '../src/engine.mjs';
const vendor = fileURLToPath(new URL('../vendor/', import.meta.url)), t = Date.now();
await boot({ appDir: vendor + 'app', wasmDir: vendor + 'wasm', baseUrl: 'http://localhost', log: () => {} });
console.log(`Loaded in ${Date.now() - t} ms, ${Math.round(process.memoryUsage.rss() / 1e6)} MB`); process.exit(0);
